use hud_core::{HotkeyAction, HotkeyBindingStatus};
use std::collections::HashMap;
use std::sync::mpsc;

#[cfg(windows)]
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    },
    WindowsAndMessaging::{
        GetMessageW, PeekMessageW, PostThreadMessageW, MSG, PM_NOREMOVE, WM_HOTKEY, WM_QUIT,
    },
};

const WM_APP_RELOAD: u32 = 0x8001;

pub fn parse_shortcut(spec: &str) -> Result<(u32, u32), String> {
    let parts: Vec<&str> = spec
        .split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() < 2 {
        return Err("快捷键需至少包含 1 个修饰键和 1 个主键（如 Alt+Shift+H）".to_string());
    }

    let mut mods: u32 = 0;
    let mut vk: Option<u32> = None;

    for (idx, part) in parts.iter().enumerate() {
        let lower = part.to_ascii_lowercase();
        let is_last = idx == parts.len() - 1;
        if !is_last {
            match lower.as_str() {
                "ctrl" | "control" => mods |= 0x0002,
                "alt" => mods |= 0x0001,
                "shift" => mods |= 0x0004,
                "win" | "meta" | "super" => mods |= 0x0008,
                _ => return Err(format!("不支持的修饰键: {part}")),
            }
        } else {
            vk = Some(parse_vk(&lower)?);
        }
    }

    if mods == 0 {
        return Err("至少需要 Ctrl / Alt / Shift / Win 中的一个修饰键".to_string());
    }

    #[cfg(windows)]
    {
        let _ = (MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN);
        mods |= MOD_NOREPEAT;
    }

    Ok((mods, vk.ok_or_else(|| "缺少主键".to_string())?))
}

fn parse_vk(key: &str) -> Result<u32, String> {
    if key.len() == 1 {
        let b = key.as_bytes()[0];
        if b.is_ascii_lowercase() {
            return Ok(b.to_ascii_uppercase() as u32);
        }
        if b.is_ascii_digit() {
            return Ok(b as u32);
        }
    }

    match key {
        "space" => Ok(0x20),
        "tab" => Ok(0x09),
        "up" | "arrowup" => Ok(0x26),
        "down" | "arrowdown" => Ok(0x28),
        "left" | "arrowleft" => Ok(0x25),
        "right" | "arrowright" => Ok(0x27),
        "home" => Ok(0x24),
        "end" => Ok(0x23),
        "insert" => Ok(0x2D),
        "delete" | "del" => Ok(0x2E),
        "f1" => Ok(0x70),
        "f2" => Ok(0x71),
        "f3" => Ok(0x72),
        "f4" => Ok(0x73),
        "f5" => Ok(0x74),
        "f6" => Ok(0x75),
        "f7" => Ok(0x76),
        "f8" => Ok(0x77),
        "f9" => Ok(0x78),
        "f10" => Ok(0x79),
        "f11" => Ok(0x7A),
        "f12" => Ok(0x7B),
        _ => Err(format!("不支持的按键: {key}")),
    }
}

struct ReloadCommand {
    enabled: bool,
    bindings: Vec<(HotkeyAction, String)>,
    reply: mpsc::SyncSender<Vec<HotkeyBindingStatus>>,
}

pub struct HotkeyManager {
    #[cfg(windows)]
    thread_id: u32,
    tx: mpsc::Sender<ReloadCommand>,
}

impl HotkeyManager {
    #[cfg(windows)]
    pub fn start<F>(on_hotkey: F) -> Self
    where
        F: Fn(HotkeyAction) + Send + Sync + 'static,
    {
        let (tx, rx) = mpsc::channel::<ReloadCommand>();
        let (tid_tx, tid_rx) = mpsc::sync_channel::<u32>(1);

        std::thread::spawn(move || unsafe {
            let mut msg: MSG = std::mem::zeroed();
            // Force Windows message queue creation before exposing thread_id
            PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
            let tid = windows_sys::Win32::System::Threading::GetCurrentThreadId();
            let _ = tid_tx.send(tid);

            let mut active_ids: Vec<i32> = Vec::new();
            let mut id_to_action: HashMap<i32, HotkeyAction> = HashMap::new();

            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_HOTKEY {
                    let id = msg.wParam as i32;
                    if let Some(&action) = id_to_action.get(&id) {
                        on_hotkey(action);
                    }
                } else if msg.message == WM_APP_RELOAD {
                    while let Ok(cmd) = rx.try_recv() {
                        for id in active_ids.drain(..) {
                            let _ = UnregisterHotKey(std::ptr::null_mut(), id);
                        }
                        id_to_action.clear();

                        let mut statuses = Vec::with_capacity(cmd.bindings.len());
                        for (idx, (action, shortcut)) in cmd.bindings.into_iter().enumerate() {
                            if !cmd.enabled {
                                statuses.push(HotkeyBindingStatus {
                                    action,
                                    shortcut,
                                    registered: false,
                                    error: None,
                                });
                                continue;
                            }

                            match parse_shortcut(&shortcut) {
                                Ok((mods, vk)) => {
                                    let id = (idx as i32) + 1;
                                    let ok = RegisterHotKey(std::ptr::null_mut(), id, mods, vk) != 0;
                                    if ok {
                                        active_ids.push(id);
                                        id_to_action.insert(id, action);
                                        statuses.push(HotkeyBindingStatus {
                                            action,
                                            shortcut,
                                            registered: true,
                                            error: None,
                                        });
                                    } else {
                                        statuses.push(HotkeyBindingStatus {
                                            action,
                                            shortcut,
                                            registered: false,
                                            error: Some("快捷键已被其他程序占用".to_string()),
                                        });
                                    }
                                }
                                Err(err) => {
                                    statuses.push(HotkeyBindingStatus {
                                        action,
                                        shortcut,
                                        registered: false,
                                        error: Some(err),
                                    });
                                }
                            }
                        }

                        let _ = cmd.reply.send(statuses);
                    }
                }
            }

            for id in active_ids.drain(..) {
                let _ = UnregisterHotKey(std::ptr::null_mut(), id);
            }
        });

        let thread_id = tid_rx.recv().unwrap_or(0);
        Self { thread_id, tx }
    }

    #[cfg(not(windows))]
    pub fn start<F>(_on_hotkey: F) -> Self
    where
        F: Fn(HotkeyAction) + Send + Sync + 'static,
    {
        let (tx, _rx) = mpsc::channel();
        Self { tx }
    }

    pub fn apply_bindings(
        &self,
        enabled: bool,
        bindings: Vec<(HotkeyAction, String)>,
    ) -> Vec<HotkeyBindingStatus> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        if self
            .tx
            .send(ReloadCommand {
                enabled,
                bindings: bindings.clone(),
                reply: reply_tx,
            })
            .is_err()
        {
            return bindings
                .into_iter()
                .map(|(action, shortcut)| HotkeyBindingStatus {
                    action,
                    shortcut,
                    registered: false,
                    error: Some("快捷键服务未就绪".to_string()),
                })
                .collect();
        }

        #[cfg(windows)]
        if self.thread_id != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_APP_RELOAD, 0, 0);
            }
        }

        reply_rx
            .recv_timeout(std::time::Duration::from_secs(1))
            .unwrap_or_else(|_| {
                bindings
                    .into_iter()
                    .map(|(action, shortcut)| HotkeyBindingStatus {
                        action,
                        shortcut,
                        registered: false,
                        error: Some("注册超时".to_string()),
                    })
                    .collect()
            })
    }
}

#[cfg(windows)]
impl Drop for HotkeyManager {
    fn drop(&mut self) {
        if self.thread_id != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_and_invalid_shortcuts() {
        let (mods, vk) = parse_shortcut("Alt+Shift+H").unwrap();
        assert_eq!(vk, b'H' as u32);
        assert_ne!(mods & 0x0001, 0);
        assert_ne!(mods & 0x0004, 0);

        let (mods2, vk2) = parse_shortcut("ctrl + f9").unwrap();
        assert_eq!(vk2, 0x78);
        assert_ne!(mods2 & 0x0002, 0);

        assert!(parse_shortcut("H").is_err());
        assert!(parse_shortcut("Alt+UnknownKey").is_err());
    }
}
