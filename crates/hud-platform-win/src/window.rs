use hud_core::{DockSide, MonitorInfoView, RailSnapMode};

#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{BOOL, HWND, LPARAM, POINT, RECT, TRUE},
    Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, HDC, HMONITOR, MONITORINFO,
        MONITORINFOEXW, MONITOR_DEFAULTTOPRIMARY,
    },
    UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
    UI::Shell::{
        SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE,
        QUNS_RUNNING_D3D_FULL_SCREEN,
    },
    UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    },
};

#[derive(Debug, Clone, Copy)]
pub struct MonitorWorkArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub dpi_scale: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct DockPosition {
    pub rail_x: i32,
    pub rail_y: i32,
    pub drawer_x: i32,
    pub drawer_y: i32,
}

#[cfg(windows)]
pub fn apply_hud_window_style(hwnd_raw: isize) {
    let hwnd: HWND = hwnd_raw as HWND;
    if hwnd.is_null() {
        return;
    }
    unsafe {
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let desired = ex_style
            | (WS_EX_TOPMOST as i32)
            | (WS_EX_NOACTIVATE as i32)
            | (WS_EX_TOOLWINDOW as i32);
        SetWindowLongW(hwnd, GWL_EXSTYLE, desired);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

#[cfg(not(windows))]
pub fn apply_hud_window_style(_hwnd_raw: isize) {}

#[cfg(windows)]
mod focus;
#[cfg(windows)]
pub use focus::{foreground_window, set_hud_passive, ForegroundWindow};

#[cfg(windows)]
unsafe extern "system" fn enum_monitors_cb(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let mut info = MONITORINFOEXW {
        monitorInfo: MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32,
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
        },
        szDevice: [0u16; 32],
    };

    if GetMonitorInfoW(hmonitor, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO) != 0 {
        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        let hr = GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        if hr != 0 || dpi_x < 96 {
            dpi_x = 96;
        }
        let dev_len = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        let raw_name = String::from_utf16_lossy(&info.szDevice[..dev_len]);
        let clean_name = raw_name.trim_start_matches(r"\\.\").to_string();
        let is_primary = (info.monitorInfo.dwFlags & 1) != 0;

        let list = &mut *(lparam as *mut Vec<MonitorInfoView>);
        list.push(MonitorInfoView {
            index: list.len(),
            name: if clean_name.is_empty() {
                format!("Display {}", list.len() + 1)
            } else {
                clean_name
            },
            is_primary,
            left: info.monitorInfo.rcWork.left,
            top: info.monitorInfo.rcWork.top,
            right: info.monitorInfo.rcWork.right,
            bottom: info.monitorInfo.rcWork.bottom,
            dpi_scale: dpi_x as f64 / 96.0,
        });
    }
    TRUE
}

#[cfg(windows)]
pub fn enumerate_monitors() -> Vec<MonitorInfoView> {
    let mut monitors: Vec<MonitorInfoView> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(enum_monitors_cb),
            (&mut monitors as *mut Vec<MonitorInfoView>) as LPARAM,
        );
    }

    monitors.sort_by(|a, b| {
        b.is_primary
            .cmp(&a.is_primary)
            .then_with(|| a.left.cmp(&b.left))
            .then_with(|| a.top.cmp(&b.top))
    });
    for (idx, mon) in monitors.iter_mut().enumerate() {
        mon.index = idx;
    }
    monitors
}

#[cfg(not(windows))]
pub fn enumerate_monitors() -> Vec<MonitorInfoView> {
    vec![MonitorInfoView {
        index: 0,
        name: "DISPLAY1".to_string(),
        is_primary: true,
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
        dpi_scale: 1.0,
    }]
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

pub fn snap_rail_y_ratio(ratio: f64, mode: RailSnapMode) -> f64 {
    let clamped = ratio.clamp(0.05, 0.92);
    match mode {
        RailSnapMode::Free => clamped,
        RailSnapMode::Thirds => {
            const ANCHORS: [f64; 3] = [0.14, 0.44, 0.78];
            ANCHORS
                .into_iter()
                .min_by(|a, b| {
                    (a - clamped)
                        .abs()
                        .partial_cmp(&(b - clamped).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .unwrap_or(0.44)
        }
    }
}

pub fn compute_dock_positions(
    work: MonitorWorkArea,
    dock_side: DockSide,
    rail_y_ratio: f64,
    rail_logical_w: f64,
    rail_logical_h: f64,
    drawer_logical_w: f64,
    drawer_logical_h: f64,
    rail_collapsed: bool,
) -> DockPosition {
    let scale = work.dpi_scale.max(1.0);
    let rail_w = (rail_logical_w * scale).round() as i32;
    let rail_h = (rail_logical_h * scale).round() as i32;
    let drawer_w = (drawer_logical_w * scale).round() as i32;
    let drawer_h = (drawer_logical_h * scale).round() as i32;
    let gap = (8.0 * scale).round() as i32;
    let margin = (10.0 * scale).round() as i32;
    let peek_w = (10.0 * scale).round() as i32;

    let work_h = (work.bottom - work.top).max(rail_h + margin * 2);
    let usable_h = (work_h - rail_h - margin * 2).max(0);
    let ratio = rail_y_ratio.clamp(0.0, 1.0);
    let rail_y = work.top + margin + ((usable_h as f64) * ratio).round() as i32;

    let rail_x = if rail_collapsed {
        match dock_side {
            DockSide::Left => work.left - rail_w + peek_w,
            DockSide::Right => work.right - peek_w,
        }
    } else {
        match dock_side {
            DockSide::Left => work.left,
            DockSide::Right => (work.right - rail_w).max(work.left),
        }
    };

    let drawer_x = match dock_side {
        DockSide::Left => (work.left + rail_w + gap).min(work.right - drawer_w),
        DockSide::Right => (work.right - rail_w - gap - drawer_w).max(work.left),
    };

    let rail_center_y = rail_y + rail_h / 2;
    let raw_drawer_y = rail_center_y - drawer_h / 2;
    let min_drawer_y = work.top + margin;
    let max_drawer_y = (work.bottom - margin - drawer_h).max(min_drawer_y);
    let drawer_y = raw_drawer_y.clamp(min_drawer_y, max_drawer_y);

    DockPosition {
        rail_x,
        rail_y,
        drawer_x,
        drawer_y,
    }
}

#[cfg(windows)]
pub fn is_fullscreen_busy() -> bool {
    unsafe {
        let mut state = 0i32;
        let hr = SHQueryUserNotificationState(&mut state);
        if hr != 0 {
            return false;
        }
        state == QUNS_BUSY || state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE
    }
}

#[cfg(not(windows))]
pub fn is_fullscreen_busy() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enumerates_at_least_one_monitor_with_valid_work_area() {
        let monitors = enumerate_monitors();
        assert!(!monitors.is_empty());
        assert!(monitors[0].right > monitors[0].left);
        assert!(monitors[0].bottom > monitors[0].top);
        assert!(monitors[0].dpi_scale >= 1.0);
    }

    #[test]
    fn snaps_thirds_and_computes_collapsed_edge_peek() {
        assert!((snap_rail_y_ratio(0.18, RailSnapMode::Thirds) - 0.14).abs() < 1e-6);
        assert!((snap_rail_y_ratio(0.51, RailSnapMode::Thirds) - 0.44).abs() < 1e-6);
        assert!((snap_rail_y_ratio(0.89, RailSnapMode::Thirds) - 0.78).abs() < 1e-6);

        let work = MonitorWorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
            dpi_scale: 1.0,
        };
        let pos_right = compute_dock_positions(
            work,
            DockSide::Right,
            0.44,
            56.0,
            340.0,
            416.0,
            580.0,
            true,
        );
        assert_eq!(pos_right.rail_x, 1910);

        let pos_left = compute_dock_positions(
            work,
            DockSide::Left,
            0.44,
            56.0,
            340.0,
            416.0,
            580.0,
            true,
        );
        assert_eq!(pos_left.rail_x, -46);
    }
}
