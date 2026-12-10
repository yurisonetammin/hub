//! Project-boundary checks. WSL `/mnt/<drive>/...` paths are rewritten to a
//! Windows path before `canonicalize`, so a Linux-shaped cwd can still belong
//! to the project.

use std::path::{Component, Path, PathBuf};

pub fn to_host_path(cwd: &str) -> String {
    let slashed = cwd.replace('\\', "/");
    let Some(rest) = slashed.strip_prefix("/mnt/") else {
        return cwd.to_owned();
    };
    let mut parts = rest.splitn(2, '/');
    let Some(drive) = parts.next().filter(|drive| drive.len() == 1) else {
        return cwd.to_owned();
    };
    let Some(letter) = drive.chars().next().filter(|ch| ch.is_ascii_alphabetic()) else {
        return cwd.to_owned();
    };
    let tail = parts.next().unwrap_or("");
    if tail.is_empty() {
        format!("{}:\\", letter.to_ascii_uppercase())
    } else {
        format!("{}:\\{}", letter.to_ascii_uppercase(), tail.replace('/', "\\"))
    }
}

pub fn admits(cwd: &str, root: &Path, extras: &[PathBuf]) -> bool {
    let host = to_host_path(cwd);
    let Ok(cwd) = Path::new(&host).canonicalize() else {
        return false;
    };
    let inside = |folder: &Path| folder.canonicalize().ok().is_some_and(|folder| cwd.starts_with(folder));
    inside(root) || extras.iter().any(|folder| inside(folder))
}

pub fn contained_file(root: &Path, relative: &str) -> Result<PathBuf, String> {
    if relative.is_empty() || relative.contains('\0') {
        return Err("Choose a file inside the project.".into());
    }
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let mut joined = root.clone();
    for part in Path::new(relative).components() {
        match part {
            Component::Normal(part) => joined.push(part),
            Component::CurDir => {}
            _ => return Err("That path leaves the project.".into()),
        }
    }
    if relative.split(['/', '\\']).any(|part| part == ".git" || part == ".env") {
        return Err("That path is not available to the workbench.".into());
    }
    let mut ancestor = joined.as_path();
    let canonical = loop {
        if ancestor.exists() {
            break ancestor.canonicalize().map_err(|error| error.to_string())?;
        }
        ancestor = ancestor.parent().ok_or("That path leaves the project.")?;
    };
    if !canonical.starts_with(&root) {
        return Err("That path leaves the project.".into());
    }
    Ok(joined)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn wsl_and_native_paths_stay_inside_and_outsiders_do_not() {
        let dir = TempDir::new().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let text = root.to_string_lossy().trim_start_matches(r"\\?\").to_string();
        assert!(admits(&text, &root, &[]));
        let rest = text.trim_start_matches(|ch: char| ch != '\\');
        let drive = text.chars().next().unwrap().to_ascii_lowercase();
        let wsl = format!("/mnt/{drive}{}", rest.replace('\\', "/"));
        assert!(admits(&wsl, &root, &[]), "{wsl}");
        assert!(!admits(r"C:\Windows", &root, &[]) && !admits(r"C:\Windows\System32\drivers\etc\hosts", &root, &[]));
        assert!(contained_file(&root, r"..\..\Windows\System32\notepad.exe").is_err());
        assert!(contained_file(&root, ".git/hooks/pre-commit").is_err());
        assert!(contained_file(&root, ".env").is_err());
    }
}
