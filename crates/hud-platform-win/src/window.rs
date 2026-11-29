use hud_core::{MonitorInfoView, RailSnapMode};

#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{BOOL, HWND, LPARAM, RECT, TRUE},
    Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
    },
    UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
    UI::Shell::{
        SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE,
        QUNS_RUNNING_D3D_FULL_SCREEN,
    },
    UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    },
};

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

mod area;
pub use area::{compute_canvas, primary_work_area, work_area_for_monitor, HudCanvas, MonitorWorkArea};

#[cfg(windows)]
mod focus;
#[cfg(windows)]
pub use focus::{
    begin_text_focus, end_text_focus, foreground_window, set_hud_passive, TextFocusOrigin,
    ForegroundWindow,
};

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
        let clean_name = if clean_name.is_empty() {
            format!("Display {}", list.len() + 1)
        } else {
            clean_name
        };
        let runtime_id = format!("monitor:{}", clean_name.to_ascii_lowercase());
        list.push(MonitorInfoView {
            index: list.len(),
            name: clean_name,
            is_primary,
            left: info.monitorInfo.rcWork.left,
            top: info.monitorInfo.rcWork.top,
            right: info.monitorInfo.rcWork.right,
            bottom: info.monitorInfo.rcWork.bottom,
            dpi_scale: dpi_x as f64 / 96.0,
            runtime_id: runtime_id.clone(),
            persistent_id: None,
            screen_id: runtime_id,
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
    crate::display::apply_display_identities(&mut monitors);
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
        runtime_id: "monitor:display1".to_string(),
        persistent_id: None,
        screen_id: "monitor:display1".to_string(),
    }]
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
    use hud_core::DockSide;

    #[test]
    fn enumerates_at_least_one_monitor_with_valid_work_area() {
        let monitors = enumerate_monitors();
        assert!(!monitors.is_empty());
        assert!(monitors[0].right > monitors[0].left);
        assert!(monitors[0].bottom > monitors[0].top);
        assert!(monitors[0].dpi_scale >= 1.0);
    }

    #[test]
    fn snaps_thirds_anchors() {
        assert!((snap_rail_y_ratio(0.18, RailSnapMode::Thirds) - 0.14).abs() < 1e-6);
        assert!((snap_rail_y_ratio(0.51, RailSnapMode::Thirds) - 0.44).abs() < 1e-6);
        assert!((snap_rail_y_ratio(0.89, RailSnapMode::Thirds) - 0.78).abs() < 1e-6);
    }

    #[test]
    fn canvas_keeps_the_rail_on_its_screen_edge_on_all_four_sides() {
        let work = MonitorWorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
            dpi_scale: 1.0,
        };
        let rail = |side| {
            compute_canvas(work, side, 0.44, 56.0, 340.0, 416.0, 580.0)
        };
        let right = rail(DockSide::Right);
        assert_eq!(right.x + right.rail_x + right.rail_w, 1920);
        assert_eq!(right.x + right.width, 1920);
        assert_eq!(right.drawer_x + right.drawer_w, right.rail_x);
        let left = rail(DockSide::Left);
        assert_eq!(left.rail_x, 0);
        assert_eq!(left.x, 0);
        assert_eq!(left.drawer_x, left.rail_w);
        let bottom = rail(DockSide::Bottom);
        assert_eq!(bottom.y + bottom.rail_y + bottom.rail_h, 1040);
        assert_eq!(bottom.drawer_y + bottom.drawer_h, bottom.rail_y);
        let top = rail(DockSide::Top);
        assert_eq!((top.rail_y, top.y), (0, 0));
        assert_eq!(top.drawer_y, top.rail_h);
    }

    #[test]
    fn canvas_travels_along_the_edge_and_stays_inside_the_work_area() {
        let work = MonitorWorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
            dpi_scale: 1.0,
        };
        let at = |ratio| compute_canvas(work, DockSide::Right, ratio, 56.0, 340.0, 416.0, 580.0);
        let low = at(0.0);
        let high = at(1.0);
        assert!(low.y < high.y);
        for ratio in [0.0, 0.44, 1.0] {
            let canvas = at(ratio);
            assert!(canvas.y >= 10 - 1 && canvas.y + canvas.height <= 1040, "{ratio}");
        }
    }
}
