use std::{fs, io, path::{Path, PathBuf}};

pub struct TempDir {
    parent: PathBuf,
    path: PathBuf,
}

impl TempDir {
    pub fn new() -> io::Result<Self> {
        let parent = fs::canonicalize(std::env::temp_dir())?;
        let path = parent.join(format!("agent-hud-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&path)?;
        Ok(Self { parent, path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        if let Ok(resolved) = fs::canonicalize(&self.path) {
            if resolved == self.path && resolved.parent() == Some(self.parent.as_path()) {
                let _ = fs::remove_dir_all(resolved);
            }
        }
    }
}
