use crate::agents::types::{FileCursor, TrackerState};
use crate::protocol::AgentKind;
use crate::state::derive_title;
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::net::IpAddr;
use std::path::Path;
use std::time::{Duration, SystemTime};
use uuid::Uuid;

/// Reads newly appended complete JSONL lines from `path`, updating `tracker.cursors`.
/// Returns `(1-based line_no, trimmed_line_text)`. Handles file truncation/rotation
/// and avoids advancing past a partially written trailing line.
pub fn read_jsonl_incremental(path: &Path, tracker: &mut TrackerState) -> Vec<(u64, String)> {
    read_jsonl_incremental_with_offsets(path, tracker)
        .into_iter()
        .map(|(line_no, _, text)| (line_no, text))
        .collect()
}

/// Same as `read_jsonl_incremental`, also returning each line's starting byte offset.
pub fn read_jsonl_incremental_with_offsets(
    path: &Path,
    tracker: &mut TrackerState,
) -> Vec<(u64, u64, String)> {
    let Ok(meta) = fs::metadata(path) else {
        return Vec::new();
    };
    let file_size = meta.len();
    let modified_ms = file_mtime_ms(path);

    let cursor = tracker.cursors.entry(path.to_path_buf()).or_default();
    if file_size < cursor.byte_offset {
        // File truncated or rotated in-place: restart from byte 0.
        cursor.byte_offset = 0;
        cursor.line_no = 0;
    }
    if file_size == cursor.byte_offset {
        cursor.file_size = file_size;
        cursor.modified_ms = modified_ms;
        return Vec::new();
    }

    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    if file.seek(SeekFrom::Start(cursor.byte_offset)).is_err() {
        return Vec::new();
    }

    let mut reader = BufReader::new(file);
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut pos = cursor.byte_offset;
    let mut line_no = cursor.line_no;

    while let Ok(n) = reader.read_line(&mut buf) {
        if n == 0 {
            break;
        }
        let ended_with_nl = buf.ends_with('\n');
        let trimmed = buf.trim();
        if !ended_with_nl && !trimmed.is_empty() && serde_json::from_str::<Value>(trimmed).is_err()
        {
            // Partial write still in flight; leave cursor before this line for next tick.
            break;
        }
        let start_offset = pos;
        pos += n as u64;
        line_no += 1;
        if !trimmed.is_empty() {
            out.push((line_no, start_offset, trimmed.to_string()));
        }
        buf.clear();
    }

    *cursor = FileCursor {
        byte_offset: pos,
        line_no,
        file_size,
        modified_ms,
        file_id: cursor.file_id.clone(),
    };
    out
}

/// Decodes a `.zst` / `.zstd` compressed JSONL file (bounded to 128 MiB window)
/// and returns `(1-based line_no, trimmed_line_text)`.
pub fn read_zstd_lines(path: &Path) -> io::Result<Vec<(u64, String)>> {
    let file = File::open(path)?;
    let mut decoder = zstd::stream::read::Decoder::new(file)?;
    decoder.window_log_max(27)?;
    let reader = BufReader::with_capacity(64 * 1024, decoder);
    let mut out = Vec::new();
    for (idx, line) in reader.lines().enumerate() {
        let line = line?;
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            out.push(((idx + 1) as u64, trimmed.to_string()));
        }
    }
    Ok(out)
}

/// Decodes a `.zst` / `.zstd` file into a UTF-8 string up to `max_bytes`.
pub fn read_zstd_to_string(path: &Path, max_bytes: usize) -> io::Result<String> {
    let file = File::open(path)?;
    let mut decoder = zstd::stream::read::Decoder::new(file)?;
    decoder.window_log_max(27)?;
    let mut buf = Vec::new();
    decoder.take(max_bytes as u64).read_to_end(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Produces a deterministic, restart-safe usage deduplication key.
/// Never incorporates file mtime or batch-relative indices.
pub fn make_event_key(
    agent: AgentKind,
    session_id: &str,
    stable_id: Option<&str>,
    file_stem: &str,
    line_no: u64,
) -> String {
    if let Some(id) = stable_id.map(str::trim).filter(|s| !s.is_empty()) {
        format!("{}:{session_id}:{id}", agent.cli_arg())
    } else {
        format!("{}:{file_stem}:L{line_no}", agent.cli_arg())
    }
}

/// Returns `true` when `url_or_provider` points to a local/self-hosted model server
/// (Ollama, LM Studio, vLLM, llama.cpp, localhost, loopback, RFC1918 LAN, `.local`).
pub fn is_local_provider_url(url_or_provider: &str) -> bool {
    let trimmed = url_or_provider.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return false;
    }
    const LOCAL_PROVIDERS: &[&str] = &[
        "ollama",
        "lmstudio",
        "lm-studio",
        "lm_studio",
        "vllm",
        "llama.cpp",
        "llamacpp",
        "localai",
        "koboldcpp",
        "mlx",
        "sglang",
        "jan",
        "local",
    ];
    if LOCAL_PROVIDERS.contains(&trimmed.as_str()) {
        return true;
    }
    let host = if let Ok(parsed) = url::Url::parse(&trimmed) {
        match parsed.host_str() {
            Some(h) => h.to_ascii_lowercase(),
            None => return false,
        }
    } else {
        strip_port(&trimmed)
    };
    is_local_host(&host)
}

fn strip_port(host: &str) -> String {
    let h = host.trim().trim_end_matches('.');
    if let Some(rest) = h.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(rest).to_string();
    }
    match h.rsplit_once(':') {
        Some((name, port)) if !name.contains(':') && port.parse::<u16>().is_ok() => {
            name.to_string()
        }
        _ => h.to_string(),
    }
}

fn is_local_host(name: &str) -> bool {
    let clean = name.trim_matches(['[', ']']).trim_end_matches('.');
    if clean == "localhost" || clean.ends_with(".localhost") || clean.ends_with(".local") {
        return true;
    }
    match clean.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified()
        }
        Ok(IpAddr::V6(ip)) => {
            ip.is_loopback() || ip.is_unspecified() || (ip.segments()[0] & 0xfe00) == 0xfc00
        }
        Err(_) => false,
    }
}

/// Opens a SQLite database read-only; if locked/unopenable directly (common on Windows
/// when an Electron IDE holds an exclusive handle), copies the DB (+ `-wal`/`-shm`)
/// into a temporary directory and runs `f` against the snapshot copy.
pub fn with_readonly_sqlite<T, F>(db_path: &Path, f: F) -> Result<T, String>
where
    F: Fn(&Connection) -> Result<T, String>,
{
    if !db_path.is_file() {
        return Err(format!("SQLite file not found: {}", db_path.display()));
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if let Ok(conn) = Connection::open_with_flags(db_path, flags) {
        let _ = conn.busy_timeout(Duration::from_millis(250));
        if let Ok(val) = f(&conn) {
            return Ok(val);
        }
    }
    query_sqlite_readonly_copy(db_path, f)
}

/// Copies `db_path` (plus `-wal` and `-shm` sidecars if present) into a private temp
/// folder, opens it read-only, runs `f`, and removes the temp folder afterwards.
pub fn query_sqlite_readonly_copy<T, F>(db_path: &Path, f: F) -> Result<T, String>
where
    F: FnOnce(&Connection) -> Result<T, String>,
{
    if !db_path.is_file() {
        return Err(format!("SQLite file not found: {}", db_path.display()));
    }
    let tmp_dir = std::env::temp_dir().join(format!("agent-hud-sql-{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).map_err(|e| format!("create temp dir: {e}"))?;
    let file_name = db_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("snapshot.db");
    let dst_db = tmp_dir.join(file_name);

    let result = (|| -> Result<T, String> {
        fs::copy(db_path, &dst_db).map_err(|e| format!("copy sqlite db: {e}"))?;
        for suffix in ["-wal", "-shm"] {
            let src_sidecar = Path::new(&format!("{}{suffix}", db_path.display())).to_path_buf();
            if src_sidecar.is_file() {
                let dst_sidecar = tmp_dir.join(format!("{file_name}{suffix}"));
                let _ = fs::copy(&src_sidecar, &dst_sidecar);
            }
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(&dst_db, flags)
            .map_err(|e| format!("open sqlite copy: {e}"))?;
        let _ = conn.busy_timeout(Duration::from_millis(250));
        f(&conn)
    })();

    let _ = fs::remove_dir_all(&tmp_dir);
    result
}

pub fn is_recently_modified(path: &Path, within_secs: u64) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    match SystemTime::now().duration_since(modified) {
        Ok(elapsed) => elapsed.as_secs() <= within_secs,
        Err(_) => true,
    }
}

pub fn file_mtime_ms(path: &Path) -> i64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or_else(|| Utc::now().timestamp_millis())
}

pub fn parse_rfc3339_ms(raw: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(raw.trim())
        .ok()
        .map(|dt| dt.timestamp_millis())
}

pub fn project_from_cwd(agent: AgentKind, cwd: Option<&str>) -> String {
    derive_title(agent, None, cwd)
}

pub fn u64_at(val: &Value, keys: &[&str]) -> Option<u64> {
    let mut cur = val;
    for k in keys {
        cur = cur.get(*k)?;
    }
    cur.as_u64()
}

pub fn str_at<'a>(val: &'a Value, keys: &[&str]) -> Option<&'a str> {
    let mut cur = val;
    for k in keys {
        cur = cur.get(*k)?;
    }
    cur.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    #[test]
    fn incremental_jsonl_handles_append_partial_and_truncation() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("events.jsonl");
        let mut tracker = TrackerState::default();

        fs::write(&file, "{\"a\":1}\n{\"a\":2").unwrap();
        let first = read_jsonl_incremental(&file, &mut tracker);
        assert_eq!(first, vec![(1, "{\"a\":1}".to_string())]);

        // Finish the partial line + add a third line
        let mut f = fs::OpenOptions::new().append(true).open(&file).unwrap();
        writeln!(f, "}}\n{{\"a\":3}}").unwrap();
        let second = read_jsonl_incremental(&file, &mut tracker);
        assert_eq!(
            second,
            vec![
                (2, "{\"a\":2}".to_string()),
                (3, "{\"a\":3}".to_string()),
            ]
        );

        // Truncate/rotate file
        fs::write(&file, "{\"b\":9}\n").unwrap();
        let rotated = read_jsonl_incremental(&file, &mut tracker);
        assert_eq!(rotated, vec![(1, "{\"b\":9}".to_string())]);
    }

    #[test]
    fn deterministic_event_key_and_local_provider_detection() {
        assert_eq!(
            make_event_key(AgentKind::ClaudeCode, "s1", Some("msg_9"), "s1", 42),
            "claude_code:s1:msg_9"
        );
        assert_eq!(
            make_event_key(AgentKind::Codex, "s1", None, "rollout-1", 42),
            "codex:rollout-1:L42"
        );
        assert!(is_local_provider_url("ollama"));
        assert!(is_local_provider_url("http://localhost:11434/v1"));
        assert!(is_local_provider_url("http://127.0.0.1:1234/v1"));
        assert!(is_local_provider_url("http://192.168.1.50:8000"));
        assert!(is_local_provider_url("http://[::1]:8080/v1"));
        assert!(!is_local_provider_url("https://api.openai.com/v1"));
        assert!(!is_local_provider_url("https://api.anthropic.com"));
    }

    #[test]
    fn sqlite_readonly_copy_reads_wal_db() {
        let dir = TempDir::new().unwrap();
        let db = dir.path().join("test.db");
        {
            let conn = Connection::open(&db).unwrap();
            conn.pragma_update(None, "journal_mode", "WAL").unwrap();
            conn.execute("CREATE TABLE kv(k TEXT, v TEXT)", []).unwrap();
            conn.execute("INSERT INTO kv VALUES ('a', 'hello')", [])
                .unwrap();
        }
        let val = query_sqlite_readonly_copy(&db, |conn| {
            conn.query_row("SELECT v FROM kv WHERE k = 'a'", [], |r| {
                r.get::<_, String>(0)
            })
            .map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(val, "hello");
    }

    #[test]
    fn zstd_lines_decodes_compressed_jsonl() {
        let dir = TempDir::new().unwrap();
        let zst_path = dir.path().join("rollout.jsonl.zst");
        let payload = b"{\"type\":\"a\"}\n{\"type\":\"b\"}\n";
        let compressed = zstd::stream::encode_all(&payload[..], 1).unwrap();
        fs::write(&zst_path, compressed).unwrap();
        let lines = read_zstd_lines(&zst_path).unwrap();
        assert_eq!(
            lines,
            vec![
                (1, "{\"type\":\"a\"}".to_string()),
                (2, "{\"type\":\"b\"}".to_string()),
            ]
        );
    }
}
