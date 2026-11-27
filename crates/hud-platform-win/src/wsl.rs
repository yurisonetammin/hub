use std::path::PathBuf;

#[cfg(windows)]
pub fn list_running_wsl_distros() -> Vec<String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let Ok(output) = Command::new("wsl.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["-l", "-q", "--running"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };

    if !output.status.success() || output.stdout.is_empty() {
        return Vec::new();
    }

    decode_wsl_output(&output.stdout)
}

#[cfg(not(windows))]
pub fn list_running_wsl_distros() -> Vec<String> {
    Vec::new()
}

pub fn decode_wsl_output(bytes: &[u8]) -> Vec<String> {
    // wsl.exe typically outputs UTF-16LE (with null bytes between ASCII chars)
    let text = if bytes.len() >= 2 && (bytes.contains(&0)) {
        let u16s: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        String::from_utf16_lossy(&u16s)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };

    text.lines()
        .map(|l| l.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}' || c == '\0'))
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn discover_running_wsl_homes() -> Vec<PathBuf> {
    let mut homes = Vec::new();
    for distro in list_running_wsl_distros() {
        let home_root = PathBuf::from(format!(r"\\wsl.localhost\{distro}\home"));
        if let Ok(entries) = std::fs::read_dir(&home_root) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    homes.push(p);
                }
            }
        }
    }
    homes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf16le_wsl_distro_list() {
        let sample = "Ubuntu-24.04\r\nDebian\r\n";
        let utf16: Vec<u8> = sample.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        assert_eq!(decode_wsl_output(&utf16), vec!["Ubuntu-24.04", "Debian"]);
    }
}
