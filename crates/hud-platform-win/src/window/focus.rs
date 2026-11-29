use windows_sys::Win32::{
    Foundation::HWND,
    System::Threading::{AttachThreadInput, GetCurrentThreadId},
    UI::Input::KeyboardAndMouse::SetFocus,
    UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowLongW, GetWindowThreadProcessId,
        IsIconic, IsWindow, IsWindowVisible, SetForegroundWindow,
        SetWindowLongW, SetWindowPos, GWL_EXSTYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_NOZORDER, WS_EX_NOACTIVATE,
    },
};

#[derive(Clone, Copy)]
pub struct ForegroundWindow {
    hwnd: isize,
    pid: u32,
    thread: u32,
}

pub fn foreground_window() -> Option<ForegroundWindow> {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(hwnd, &mut pid);
        (thread != 0).then_some(ForegroundWindow {
            hwnd: hwnd as isize,
            pid,
            thread,
        })
    }
}

impl ForegroundWindow {
    pub fn is_window(self, hwnd: isize) -> bool {
        self.hwnd == hwnd
    }

    pub fn restore(self) {
        let hwnd = self.hwnd as HWND;
        unsafe {
            let mut pid = 0;
            if GetWindowThreadProcessId(hwnd, &mut pid) == self.thread
                && pid == self.pid
                && IsWindowVisible(hwnd) != 0
                && IsIconic(hwnd) == 0
            {
                SetForegroundWindow(hwnd);
            }
        }
    }
}

pub fn set_hud_passive(hwnd: isize, passive: bool) {
    let hwnd = hwnd as HWND;
    unsafe {
        let current = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let flag = WS_EX_NOACTIVATE as i32;
        let desired = if passive {
            current | flag
        } else {
            current & !flag
        };
        if desired != current {
            SetWindowLongW(hwnd, GWL_EXSTYLE, desired);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
        }
    }
}

/// The window that held the keyboard before the HUD took it for typing.
#[derive(Clone, Copy)]
pub struct TextFocusOrigin {
    hwnd: isize,
}

/// Gives the HUD the keyboard for a text field. Windows lets a background
/// process take the foreground only while it is attached to the input of the
/// window in front, so the HUD joins that thread for the switch and returns
/// the window that had the keyboard as a `TextFocusOrigin` lease.
pub fn begin_text_focus(target_hwnd: isize) -> Option<TextFocusOrigin> {
    let target = target_hwnd as HWND;
    unsafe {
        let previous = GetForegroundWindow();
        let origin = (!previous.is_null() && previous as isize != target_hwnd)
            .then_some(TextFocusOrigin {
                hwnd: previous as isize,
            });
        let ours = GetCurrentThreadId();
        let theirs = if previous.is_null() {
            0
        } else {
            GetWindowThreadProcessId(previous, std::ptr::null_mut())
        };
        let attached = theirs != 0
            && theirs != ours
            && AttachThreadInput(ours, theirs, 1) != 0;
        BringWindowToTop(target);
        SetForegroundWindow(target);
        SetFocus(target);
        if attached {
            AttachThreadInput(ours, theirs, 0);
        }
        origin
    }
}

/// Returns the keyboard to the window that had it, but only while the HUD
/// still holds the foreground: a window the person has since clicked into
/// keeps the keyboard. Nothing to return, or the origin window is gone, is a
/// no-op.
pub fn end_text_focus(origin: Option<TextFocusOrigin>, hud_hwnd: isize) {
    let Some(origin) = origin else {
        return;
    };
    unsafe {
        let previous = origin.hwnd as HWND;
        if GetForegroundWindow() as isize == hud_hwnd && IsWindow(previous) != 0 {
            SetForegroundWindow(previous);
        }
    }
}
