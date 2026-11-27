//! Windows system UI locale detection.

pub fn system_language_tag() -> String {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultLocaleName(lpLocaleName: *mut u16, cchLocaleName: i32) -> i32;
    }

    let mut buf = [0u16; 85];
    let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if len > 1 {
        let end = (len as usize).saturating_sub(1).min(buf.len());
        let tag = String::from_utf16_lossy(&buf[..end])
            .trim_end_matches('\0')
            .to_string();
        if !tag.is_empty() {
            return tag;
        }
    }
    "en-US".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_language_tag_is_non_empty() {
        assert!(!system_language_tag().is_empty());
    }
}
