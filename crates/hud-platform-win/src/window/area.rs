//! Monitor work areas: the primary monitor and per-monitor lookup by
//! session-only index. Split from `window.rs` for size.
use super::enumerate_monitors;

#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY},
    UI::HiDpi::GetDpiForWindow,
};

#[derive(Debug, Clone, Copy)]
pub struct MonitorWorkArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub dpi_scale: f64,
}

#[cfg(windows)]
pub fn primary_work_area(hwnd_raw: Option<isize>) -> MonitorWorkArea {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            rcWork: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            },
            dwFlags: 0,
        };
        let _ = GetMonitorInfoW(hmon, &mut info as *mut MONITORINFO);

        let dpi = hwnd_raw
            .filter(|&h| h != 0)
            .map(|h| GetDpiForWindow(h as HWND))
            .filter(|&d| d >= 96)
            .unwrap_or(96);

        MonitorWorkArea {
            left: info.rcWork.left,
            top: info.rcWork.top,
            right: info.rcWork.right,
            bottom: info.rcWork.bottom,
            dpi_scale: dpi as f64 / 96.0,
        }
    }
}

#[cfg(not(windows))]
pub fn primary_work_area(_hwnd_raw: Option<isize>) -> MonitorWorkArea {
    MonitorWorkArea {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
        dpi_scale: 1.0,
    }
}

pub fn work_area_for_monitor(
    monitor_index: usize,
    fallback_hwnd: Option<isize>,
) -> MonitorWorkArea {
    let monitors = enumerate_monitors();
    if let Some(m) = monitors.get(monitor_index).or_else(|| monitors.first()) {
        MonitorWorkArea {
            left: m.left,
            top: m.top,
            right: m.right,
            bottom: m.bottom,
            dpi_scale: m.dpi_scale,
        }
    } else {
        primary_work_area(fallback_hwnd)
    }
}

