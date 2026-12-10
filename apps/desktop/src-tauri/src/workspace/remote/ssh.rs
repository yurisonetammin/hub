#![allow(dead_code)]
//! SSH targets are a host spec, never a shell command line.

pub fn valid_target(target: &str) -> Result<(), String> {
    let target = target.trim();
    if target.is_empty() || target.len() > 200 {
        return Err("Enter an SSH target such as dev@gpu-box.".into());
    }
    if target.contains([';', '|', '&', '\n', '\r', '`', '$', ' ', '"', '\'']) {
        return Err("The SSH target contains characters that are not allowed.".into());
    }
    let (user, host) = target.split_once('@').unwrap_or(("", target));
    if host.is_empty() || host.starts_with('-') || user.starts_with('-') {
        return Err("Enter an SSH target such as dev@gpu-box.".into());
    }
    Ok(())
}

pub fn argv(target: &str, remote_args: &[&str]) -> Result<Vec<String>, String> {
    valid_target(target)?;
    let mut args = vec!["ssh".into(), "-o".into(), "BatchMode=yes".into(), target.into()];
    args.extend(remote_args.iter().map(|arg| (*arg).to_owned()));
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_shell_metacharacters() {
        assert!(valid_target("dev@gpu-box").is_ok());
        assert!(valid_target("dev@gpu-box; rm -rf /").is_err());
        assert!(argv("dev@gpu-box", &["git", "status"]).unwrap().contains(&"git".to_owned()));
    }
}
