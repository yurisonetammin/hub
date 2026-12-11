use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

pub(super) fn read(path: &Path, mime: &str) -> Result<(u32, u32), String> {
    let mut file = File::open(path).map_err(|error| error.to_string())?;
    let size = match mime {
        "image/png" => png(&mut file),
        "image/jpeg" => jpeg(&mut file),
        "image/webp" => webp(&mut file),
        "video/mp4" => mp4(&mut file),
        _ => Ok(None),
    }
    .map_err(|error| error.to_string())?;
    size.filter(|(w, h)| *w > 0 && *h > 0)
        .ok_or_else(|| "Could not determine the asset dimensions.".into())
}

fn png(file: &mut File) -> io::Result<Option<(u32, u32)>> {
    let mut header = [0; 24];
    file.read_exact(&mut header)?;
    if &header[..8] != b"\x89PNG\r\n\x1a\n" || &header[12..16] != b"IHDR" {
        return Ok(None);
    }
    Ok(Some((be32(&header[16..20]), be32(&header[20..24]))))
}

fn jpeg(file: &mut File) -> io::Result<Option<(u32, u32)>> {
    let mut marker = [0; 2];
    file.read_exact(&mut marker)?;
    if marker != [0xff, 0xd8] {
        return Ok(None);
    }
    let end = file.metadata()?.len();
    while file.stream_position()? + 4 <= end {
        file.read_exact(&mut marker)?;
        if marker[0] != 0xff || matches!(marker[1], 0xda | 0xd9 | 0x00) {
            break;
        }
        if marker[1] == 0xff {
            file.seek(SeekFrom::Current(-1))?;
            continue;
        }
        let mode = marker[1];
        file.read_exact(&mut marker)?;
        let size = u16::from_be_bytes(marker).saturating_sub(2);
        if matches!(mode,0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) && size >= 5 {
            let mut frame = [0; 5];
            file.read_exact(&mut frame)?;
            return Ok(Some((
                u32::from(u16::from_be_bytes([frame[3], frame[4]])),
                u32::from(u16::from_be_bytes([frame[1], frame[2]])),
            )));
        }
        file.seek(SeekFrom::Current(i64::from(size)))?;
    }
    Ok(None)
}

fn webp(file: &mut File) -> io::Result<Option<(u32, u32)>> {
    let mut header = [0; 30];
    file.read_exact(&mut header)?;
    if &header[..4] != b"RIFF" || &header[8..12] != b"WEBP" {
        return Ok(None);
    }
    Ok(match &header[12..16] {
        b"VP8X" => Some((1 + le24(&header[24..27]), 1 + le24(&header[27..30]))),
        b"VP8L" if header[20] == 0x2f => {
            let packed = u32::from_le_bytes([header[21], header[22], header[23], header[24]]);
            Some((1 + (packed & 0x3fff), 1 + ((packed >> 14) & 0x3fff)))
        }
        b"VP8 " if header[23..26] == [0x9d, 0x01, 0x2a] => Some((
            u32::from(u16::from_le_bytes([header[26], header[27]]) & 0x3fff),
            u32::from(u16::from_le_bytes([header[28], header[29]]) & 0x3fff),
        )),
        _ => None,
    })
}

fn le24(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0])
}
fn be32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn mp4(file: &mut File) -> io::Result<Option<(u32, u32)>> {
    let length = file.metadata()?.len();
    let mut best = None;
    scan_boxes(file, 0, length, 0, &mut best)?;
    Ok(best)
}

fn scan_boxes(
    file: &mut File,
    mut cursor: u64,
    end: u64,
    depth: u8,
    best: &mut Option<(u32, u32)>,
) -> io::Result<()> {
    while cursor + 8 <= end {
        file.seek(SeekFrom::Start(cursor))?;
        let mut header = [0; 8];
        file.read_exact(&mut header)?;
        let mut offset = 8;
        let size = match be32(&header[..4]) {
            0 => end - cursor,
            1 if cursor + 16 <= end => {
                offset = 16;
                let mut size = [0; 8];
                file.read_exact(&mut size)?;
                u64::from_be_bytes(size)
            }
            other => u64::from(other),
        };
        if size < offset || size > end - cursor {
            break;
        }
        let body = cursor + offset;
        let next = cursor + size;
        match (&header[4..], depth) {
            (b"moov", 0) | (b"trak", 1) => scan_boxes(file, body, next, depth + 1, best)?,
            (b"tkhd", 2) if next - body >= 84 => {
                let mut version = [0; 1];
                file.read_exact(&mut version)?;
                let position = match version[0] {
                    0 => 76,
                    1 => 88,
                    _ => 0,
                };
                if position > 0 && body + position + 8 <= next {
                    file.seek(SeekFrom::Start(body + position))?;
                    let mut frame = [0; 8];
                    file.read_exact(&mut frame)?;
                    let w = be32(&frame[..4]) >> 16;
                    let h = be32(&frame[4..]) >> 16;
                    if w > 0 && h > 0 && best.is_none_or(|(pw, ph)| w * h > pw * ph) {
                        *best = Some((w, h));
                    }
                }
            }
            _ => {}
        }
        cursor = next;
    }
    Ok(())
}
