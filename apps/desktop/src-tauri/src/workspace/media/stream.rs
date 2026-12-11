//! Video capabilities are scoped to one completed asset and served on loopback.

use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

use serde_json::{json, Value};

use super::Store;

static SERVER: OnceLock<Result<Server, String>> = OnceLock::new();
type Grants = Arc<Mutex<HashMap<String, (PathBuf, Instant)>>>;
const MAX_CONNECTIONS: usize = 16;

struct Server {
    port: u16,
    grants: Grants,
}

pub(super) fn url(store: &Store, job: &str) -> Result<Value, String> {
    let (path, mime) = store.media_asset(job)?;
    if mime != "video/mp4" {
        return Err("Select a completed video.".into());
    }
    let server = SERVER.get_or_init(start).as_ref().map_err(Clone::clone)?;
    let token = uuid::Uuid::new_v4().simple().to_string();
    let now = Instant::now();
    let mut grants = server.grants.lock().map_err(|error| error.to_string())?;
    grants.retain(|_, (_, expires)| *expires > now);
    if grants.len() >= 256 {
        if let Some(oldest) = grants
            .iter()
            .min_by_key(|(_, (_, expires))| *expires)
            .map(|(id, _)| id.clone())
        {
            grants.remove(&oldest);
        }
    }
    grants.insert(token.clone(), (path, now + Duration::from_secs(8 * 3600)));
    Ok(json!({"url":format!("http://127.0.0.1:{}/video/{token}",server.port)}))
}

fn start() -> Result<Server, String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|error| error.to_string())?;
    let port = listener.local_addr().map_err(|error| error.to_string())?.port();
    let grants = Grants::default();
    let shared = Arc::clone(&grants);
    std::thread::Builder::new()
        .name("workspace-media-stream".into())
        .spawn(move || {
            let active = Arc::new(AtomicUsize::new(0));
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
                if active.fetch_add(1, Ordering::AcqRel) >= MAX_CONNECTIONS {
                    active.fetch_sub(1, Ordering::AcqRel);
                    continue;
                }
                let grants = Arc::clone(&shared);
                let active = Arc::clone(&active);
                let fallback = Arc::clone(&active);
                if std::thread::Builder::new()
                    .spawn(move || {
                        let _ = serve(stream, &grants, port);
                        active.fetch_sub(1, Ordering::AcqRel);
                    })
                    .is_err()
                {
                    fallback.fetch_sub(1, Ordering::AcqRel);
                }
            }
        })
        .map_err(|error| error.to_string())?;
    Ok(Server { port, grants })
}

fn serve(mut stream: TcpStream, grants: &Grants, port: u16) -> io::Result<()> {
    let mut header = Vec::new();
    let mut buffer = [0; 1024];
    let deadline = Instant::now() + Duration::from_secs(4);
    while header.len() < 8192 && Instant::now() < deadline {
        let count = stream.read(&mut buffer)?;
        if count == 0 {
            return Ok(());
        }
        header.extend_from_slice(&buffer[..count]);
        if header.windows(4).any(|part| part == b"\r\n\r\n") {
            break;
        }
    }
    let Some((header, _)) = std::str::from_utf8(&header)
        .ok()
        .and_then(|text| text.split_once("\r\n\r\n"))
    else {
        return status(&mut stream, "400 Bad Request", "");
    };
    let mut lines = header.split("\r\n");
    let request: Vec<_> = lines.next().unwrap_or("").split_whitespace().collect();
    let mut host = None;
    let mut range = None;
    for line in lines {
        let Some((key, value)) = line.split_once(':') else {
            return status(&mut stream, "400 Bad Request", "");
        };
        if key.eq_ignore_ascii_case("host") && host.replace(value.trim()).is_some() {
            return status(&mut stream, "400 Bad Request", "");
        }
        if key.eq_ignore_ascii_case("range") && range.replace(value.trim()).is_some() {
            return status(&mut stream, "400 Bad Request", "");
        }
    }
    let [method, target, version] = request.as_slice() else {
        return status(&mut stream, "400 Bad Request", "");
    };
    if *version != "HTTP/1.1" || host != Some(&format!("127.0.0.1:{port}")) {
        return status(&mut stream, "400 Bad Request", "");
    }
    if !matches!(*method, "GET" | "HEAD") {
        return status(&mut stream, "405 Method Not Allowed", "Allow: GET, HEAD\r\n");
    }
    let path = target.strip_prefix("/video/").and_then(|token| {
        let map = grants.lock().ok()?;
        let (path, expires) = map.get(token)?;
        (*expires > Instant::now()).then(|| path.clone())
    });
    let Some(path) = path else {
        return status(&mut stream, "404 Not Found", "");
    };
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(_) => return status(&mut stream, "404 Not Found", ""),
    };
    let length = file.metadata()?.len();
    if length == 0 {
        return status(&mut stream, "404 Not Found", "");
    }
    let (start, end) = match range {
        Some(range) => match parse_range(range, length) {
            Some(value) => value,
            None => {
                return status(
                    &mut stream,
                    "416 Range Not Satisfiable",
                    &format!("Content-Range: bytes */{length}\r\n"),
                )
            }
        },
        None => (0, length - 1),
    };
    let count = end - start + 1;
    let (code, content_range) = if range.is_some() {
        (
            "206 Partial Content",
            format!("Content-Range: bytes {start}-{end}/{length}\r\n"),
        )
    } else {
        ("200 OK", String::new())
    };
    write!(stream,"HTTP/1.1 {code}\r\nContent-Type: video/mp4\r\nContent-Length: {count}\r\nAccept-Ranges: bytes\r\n{content_range}Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n")?;
    if *method == "GET" {
        file.seek(SeekFrom::Start(start))?;
        io::copy(&mut file.take(count), &mut stream)?;
    }
    Ok(())
}

fn status(stream: &mut TcpStream, code: &str, extra: &str) -> io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {code}\r\n{extra}Content-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
    )
}

fn parse_range(value: &str, length: u64) -> Option<(u64, u64)> {
    let (first, last) = value.strip_prefix("bytes=")?.split_once('-')?;
    if first.is_empty() {
        let suffix: u64 = last.parse().ok()?;
        return (suffix > 0).then(|| (length.saturating_sub(suffix), length - 1));
    }
    let start: u64 = first.parse().ok()?;
    let end = if last.is_empty() {
        length - 1
    } else {
        last.parse::<u64>().ok()?.min(length - 1)
    };
    (start <= end).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_only_authorized_ranges() {
        let dir = crate::test_support::TempDir::new().unwrap();
        let path = dir.path().join("clip.mp4");
        std::fs::write(&path, b"0123456789").unwrap();
        let server = start().unwrap();
        server
            .grants
            .lock()
            .unwrap()
            .insert("valid".into(), (path, Instant::now() + Duration::from_secs(30)));
        let request = |token, range| {
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, server.port)).unwrap();
            write!(
                stream,
                "GET /video/{token} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nRange: {range}\r\n\r\n",
                server.port
            )
            .unwrap();
            let mut reply = String::new();
            stream.read_to_string(&mut reply).unwrap();
            reply
        };
        let partial = request("valid", "bytes=3-5");
        assert!(partial.starts_with("HTTP/1.1 206"));
        assert!(partial.contains("Content-Range: bytes 3-5/10"));
        assert!(partial.ends_with("\r\n\r\n345"));
        assert!(request("bad", "bytes=0-").starts_with("HTTP/1.1 404"));
        assert!(request("valid", "bytes=30-").starts_with("HTTP/1.1 416"));
        assert!(request("valid", "bytes=-2").ends_with("\r\n\r\n89"));
    }
}
