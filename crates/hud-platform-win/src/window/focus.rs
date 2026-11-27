use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowLongW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        SetForegroundWindow, SetWindowLongW, SetWindowPos, GWL_EXSTYLE, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_EX_NOACTIVATE,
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
