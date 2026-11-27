//! Single-instance lock (`TryLock` backed by Windows `LockFileEx`) plus a
//! DACL-protected handover pipe so a second launch wakes the running HUD.
use super::acl::{private_directory, private_file};
use super::ipc::{create_secured_pipe, open_pipe_with_retry, pipe_name_for, read_bounded_line};
use serde_json::{json, Value};
use std::{
    fs::{File, TryLockError},
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::JoinHandle,
    time::Duration,
};
use tokio::{io::AsyncWriteExt, sync::watch};

const HANDOVER_LIMIT: usize = 64;
const CHANNEL: &str = "instance";

pub type OnShow = Arc<dyn Fn() + Send + Sync>;

pub enum Claim {
    Acquired(InstanceLock),
    Held,
    Unavailable(String),
}

pub struct InstanceLock {
    path: PathBuf,
    _file: File,
}

pub struct InstanceRunning {
    _lock: InstanceLock,
    stop: Option<watch::Sender<bool>>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for InstanceRunning {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(true);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub fn claim(lock_path: &Path) -> Claim {
    if let Some(parent) = lock_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        if let Err(err) = private_directory(parent) {
            return Claim::Unavailable(format!("{}: {err}", parent.display()));
        }
    }
    let mut file = match private_file(lock_path, false) {
        Ok(file) => file,
        Err(err) => return Claim::Unavailable(format!("{}: {err}", lock_path.display())),
    };
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Claim::Held,
        Err(TryLockError::Error(err)) => {
            return Claim::Unavailable(format!("{}: {err}", lock_path.display()))
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let text = exe.to_string_lossy();
        let _ = file.set_len(0);
        let _ = file.seek(SeekFrom::Start(0));
        let _ = file.write_all(text.as_bytes());
    }
    Claim::Acquired(InstanceLock {
        path: lock_path.to_path_buf(),
        _file: file,
    })
}

impl InstanceLock {
    pub fn listen(self, on_show: OnShow) -> InstanceRunning {
        let dir = self.path.parent().unwrap_or(&self.path).to_path_buf();
        let Ok(pipe_name) = pipe_name_for(&dir, CHANNEL) else {
            return InstanceRunning {
                _lock: self,
                stop: None,
                thread: None,
            };
        };
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return InstanceRunning {
                _lock: self,
                stop: None,
                thread: None,
            };
        };
        let initial = {
            let _g = rt.enter();
            create_secured_pipe(&pipe_name, true)
        };
        let Ok(mut listener) = initial else {
            return InstanceRunning {
                _lock: self,
                stop: None,
                thread: None,
            };
        };
        let (stop, mut stopped) = watch::channel(false);
        let running = Arc::new(AtomicBool::new(true));
        let thread = std::thread::Builder::new()
            .name("agenthud-instance".into())
            .spawn(move || {
                rt.block_on(async move {
                    loop {
                        let connected = tokio::select! {
                            _ = stopped.changed() => break,
                            res = listener.connect() => res,
                        };
                        if connected.is_err() || !running.load(Ordering::Acquire) {
                            break;
                        }
                        let Ok(next) = create_secured_pipe(&pipe_name, false) else {
                            break;
                        };
                        let mut stream = std::mem::replace(&mut listener, next);
                        let cb = Arc::clone(&on_show);
                        let mut child_stop = stopped.clone();
                        tokio::spawn(async move {
                            let req = tokio::select! {
                                _ = child_stop.changed() => return,
                                r = tokio::time::timeout(
                                    Duration::from_secs(2),
                                    read_bounded_line(&mut stream, HANDOVER_LIMIT),
                                ) => match r {
                                    Ok(Ok(bytes)) => bytes,
                                    _ => return,
                                }
                            };
                            if serde_json::from_slice::<Value>(&req).ok() == Some(json!("show")) {
                                cb();
                                let _ = stream.write_all(b"\"shown\"\n").await;
                                let _ = stream.flush().await;
                            }
                        });
                    }
                });
            })
            .ok();
        InstanceRunning {
            _lock: self,
            stop: Some(stop),
            thread,
        }
    }
}

pub fn hand_over(lock_path: &Path) -> bool {
    let dir = lock_path.parent().unwrap_or(lock_path);
    let Ok(pipe_name) = pipe_name_for(dir, CHANNEL) else {
        return false;
    };
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return false;
    };
    rt.block_on(async move {
        let Ok(mut client) = open_pipe_with_retry(&pipe_name, Duration::from_secs(2)).await else {
            return false;
        };
        if client.write_all(b"\"show\"\n").await.is_err() || client.flush().await.is_err() {
            return false;
        }
        let Ok(Ok(bytes)) = tokio::time::timeout(
            Duration::from_secs(2),
            read_bounded_line(&mut client, HANDOVER_LIMIT),
        )
        .await
        else {
            return false;
        };
        serde_json::from_slice::<Value>(&bytes).ok() == Some(json!("shown"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use uuid::Uuid;

    struct TempDirGuard(PathBuf);
    impl TempDirGuard {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("agent-hud-inst-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn held_lock_blocks_second_claim_and_hands_over() {
        let dir = TempDirGuard::new();
        let lock_path = dir.0.join("app/instance.lock");
        assert!(!hand_over(&lock_path));

        let Claim::Acquired(lock) = claim(&lock_path) else {
            panic!("first claim should acquire");
        };
        assert!(matches!(claim(&lock_path), Claim::Held));

        let shown = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&shown);
        let running = lock.listen(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }));

        assert!(hand_over(&lock_path));
        assert!(hand_over(&lock_path));
        assert_eq!(shown.load(Ordering::SeqCst), 2);

        drop(running);
        assert!(matches!(claim(&lock_path), Claim::Acquired(_)));
    }
}
