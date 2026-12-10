//! Interactive console sessions. The ConPTY pair lives in `portable-pty`;
//! this module only exposes the operations the workbench terminal needs.

use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

const CAP: usize = 200_000;
const KEEP: usize = 100_000;

struct Transcript {
    text: String,
    base: u64,
}

impl Transcript {
    fn push(&mut self, chunk: &str) {
        self.text.push_str(chunk);
        if self.text.len() <= CAP {
            return;
        }
        let mut drop_bytes = self.text.len() - KEEP;
        while drop_bytes < self.text.len() && !self.text.is_char_boundary(drop_bytes) {
            drop_bytes += 1;
        }
        self.text.drain(..drop_bytes);
        self.base += drop_bytes as u64;
    }

    fn read_from(&self, cursor: u64) -> (String, u64, bool) {
        let end = self.base.saturating_add(self.text.len() as u64);
        if cursor < self.base || cursor > end {
            return (self.text.clone(), end, cursor != 0);
        }
        let start = (cursor - self.base) as usize;
        if !self.text.is_char_boundary(start) {
            return (self.text.clone(), end, true);
        }
        (self.text[start..].to_owned(), end, false)
    }
}

pub struct Session {
    writer: Box<dyn Write + Send>,
    child: Box<dyn portable_pty::Child + Send + Sync>,
    master: Box<dyn portable_pty::MasterPty + Send>,
    output: Arc<Mutex<Transcript>>,
}

impl Session {
    pub fn open(cwd: &Path, cols: u16, rows: u16) -> Result<Self, String> {
        let pair = native_pty_system()
            .openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })
            .map_err(|error| error.to_string())?;
        let mut command = CommandBuilder::new("powershell.exe");
        command.arg("-NoLogo");
        command.cwd(cwd);
        let child = pair.slave.spawn_command(command).map_err(|error| error.to_string())?;
        if let Some(pid) = child.process_id() {
            crate::process_job::assign_pid(pid);
        }
        let mut reader = pair.master.try_clone_reader().map_err(|error| error.to_string())?;
        let writer = pair.master.take_writer().map_err(|error| error.to_string())?;
        let output = Arc::new(Mutex::new(Transcript { text: String::new(), base: 0 }));
        let sink = Arc::clone(&output);
        std::thread::spawn(move || {
            let mut buffer = [0u8; 4096];
            let mut pending = Vec::new();
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(size) => {
                        pending.extend_from_slice(&buffer[..size]);
                        let (text, rest) = split_utf8(&pending);
                        if !text.is_empty() {
                            if let Ok(mut guard) = sink.lock() {
                                guard.push(&text);
                            }
                        }
                        pending = rest;
                    }
                }
            }
        });
        Ok(Self { writer, child, master: pair.master, output })
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.writer.write_all(bytes).and_then(|()| self.writer.flush()).map_err(|error| error.to_string())
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
        self.master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).map_err(|error| error.to_string())
    }

    pub fn output(&self) -> String {
        self.output.lock().map(|guard| guard.text.clone()).unwrap_or_default()
    }

    pub fn read_from(&self, cursor: u64) -> (String, u64, bool) {
        self.output.lock().map(|guard| guard.read_from(cursor)).unwrap_or_else(|_| (String::new(), cursor, false))
    }

    pub fn close(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn split_utf8(bytes: &[u8]) -> (String, Vec<u8>) {
    match std::str::from_utf8(bytes) {
        Ok(text) => (text.to_owned(), Vec::new()),
        Err(error) if error.error_len().is_none() => {
            let end = error.valid_up_to();
            (String::from_utf8_lossy(&bytes[..end]).into_owned(), bytes[end..].to_vec())
        }
        Err(_) => (String::from_utf8_lossy(bytes).into_owned(), Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trimming_does_not_panic_inside_a_chinese_character() {
        let mut transcript = Transcript { text: String::new(), base: 0 };
        transcript.push(&"你".repeat(70_000));
        assert!(transcript.text.len() <= CAP);
        assert!(transcript.text.is_char_boundary(0));
        assert_eq!(transcript.text.chars().next(), Some('你'));
        let (text, cursor, reset) = transcript.read_from(0);
        assert!(!reset);
        assert_eq!(text, transcript.text);
        let (next, end, _) = transcript.read_from(cursor);
        assert!(next.is_empty());
        assert_eq!(end, cursor);
    }

    #[test]
    fn split_reads_keep_a_chinese_character_whole() {
        let (text, rest) = split_utf8(&[0xE4, 0xBD]);
        assert!(text.is_empty());
        assert_eq!(rest, vec![0xE4, 0xBD]);
        let mut bytes = rest;
        bytes.push(0xA0);
        let (text, rest) = split_utf8(&bytes);
        assert_eq!(text, "你");
        assert!(rest.is_empty());
    }
}
