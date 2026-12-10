//! Monitor work areas: the primary monitor and per-monitor lookup by
//! session-only index. Split from `window.rs` for size.
use super::enumerate_monitors;

use hud_core::DockSide;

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


/// One screen's fixed HUD canvas: a single transparent window per display
/// covering rail + drawer extents. The rail hugs the screen edge, the drawer
/// grows inward from it (seamless, zero gap), and expanding the drawer is a
/// page repaint — the window never moves or resizes between collapse states.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudCanvas {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// Rail strip inside the canvas, physical pixels.
    pub rail_x: i32,
    pub rail_y: i32,
    pub rail_w: i32,
    pub rail_h: i32,
    /// Drawer panel inside the canvas, physical pixels.
    pub drawer_x: i32,
    pub drawer_y: i32,
    pub drawer_w: i32,
    pub drawer_h: i32,
}

/// Lays out the canvas for one dock side. Rail dims are passed in rail
/// orientation (a 56x340 column for vertical edges; pass them swapped for
/// top/bottom edges, where the rail renders as a 340x56 row). The ratio is
/// the rail's travel fraction along its edge.
pub fn compute_canvas(
    work: MonitorWorkArea,
    side: DockSide,
    ratio: f64,
    rail_logical_w: f64,
    rail_logical_h: f64,
    drawer_logical_w: f64,
    drawer_logical_h: f64,
) -> HudCanvas {
    let scale = work.dpi_scale.max(1.0);
    let margin = (10.0 * scale).round() as i32;
    let work_w = (work.right - work.left).max(1);
    let work_h = (work.bottom - work.top).max(1);

    let usable_w = (work_w - margin * 2).max(1);
    let usable_h = (work_h - margin * 2).max(1);
    let rail_w = ((rail_logical_w * scale).round() as i32).clamp(1, usable_w);
    let rail_h = ((rail_logical_h * scale).round() as i32).clamp(1, usable_h);
    let drawer_w = (drawer_logical_w * scale).round() as i32;
    let drawer_h = (drawer_logical_h * scale).round() as i32;

    let (canvas_w, canvas_h, rail_x, rail_y, drawer_x, drawer_y) = match side {
        DockSide::Left | DockSide::Right => {
            let canvas_w = (rail_w + drawer_w).clamp(1, usable_w);
            let canvas_h = drawer_h.max(rail_h).clamp(1, usable_h);
            let rail_x = match side {
                DockSide::Left => 0,
                _ => canvas_w - rail_w,
            };
            let rail_y = ((canvas_h - rail_h) / 2).max(0);
            let drawer_x = match side {
                DockSide::Left => rail_w,
                _ => 0,
            };
            (canvas_w, canvas_h, rail_x, rail_y, drawer_x, 0)
        }
        DockSide::Top | DockSide::Bottom => {
            let canvas_h = (rail_h + drawer_h).clamp(1, usable_h);
            let canvas_w = drawer_w.max(rail_w).clamp(1, usable_w);
            let rail_y = match side {
                DockSide::Top => 0,
                _ => canvas_h - rail_h,
            };
            let rail_x = ((canvas_w - rail_w) / 2).max(0);
            let drawer_y = match side {
                DockSide::Top => rail_h,
                _ => 0,
            };
            (canvas_w, canvas_h, rail_x, rail_y, 0, drawer_y)
        }
    };

    // The rail's travel fraction positions the canvas center along the edge;
    // the canvas itself is clamped inside the work area.
    let ratio = ratio.clamp(0.0, 1.0);
    let (canvas_x, canvas_y) = if side.vertical_rail() {
        let work_h = work_h.max(canvas_h + margin * 2);
        let usable = (work_h - rail_h - margin * 2).max(0);
        let rail_center = work.top + margin + ((usable as f64) * ratio).round() as i32 + rail_h / 2;
        let min_y = work.top + margin;
        let max_y = (work.bottom - margin - canvas_h).max(min_y);
        let canvas_x = match side {
            DockSide::Left => work.left,
            _ => (work.right - canvas_w).max(work.left),
        };
        (canvas_x, (rail_center - canvas_h / 2).clamp(min_y, max_y))
    } else {
        let work_w = work_w.max(canvas_w + margin * 2);
        let usable = (work_w - rail_w - margin * 2).max(0);
        let rail_center = work.left + margin + ((usable as f64) * ratio).round() as i32 + rail_w / 2;
        let min_x = work.left + margin;
        let max_x = (work.right - margin - canvas_w).max(min_x);
        let canvas_y = match side {
            DockSide::Top => work.top,
            _ => (work.bottom - canvas_h).max(work.top),
        };
        ((rail_center - canvas_w / 2).clamp(min_x, max_x), canvas_y)
    };

    HudCanvas {
        x: canvas_x,
        y: canvas_y,
        width: canvas_w,
        height: canvas_h,
        rail_x,
        rail_y,
        rail_w,
        rail_h,
        drawer_x,
        drawer_y,
        drawer_w: match side.vertical_rail() {
            true => canvas_w - rail_w,
            false => canvas_w,
        },
        drawer_h: match side.vertical_rail() {
            true => canvas_h,
            false => canvas_h - rail_h,
        },
    }
}

/// Lays out the top-center Notch ("Dynamic Island") canvas on one display.
/// The compact bar (`rail_*`) sits flush against the top edge, centered
/// horizontally; the expandable panel (`drawer_*`) drops down directly below
/// it with symmetric side margins inside `canvas_w` for glow and shadows.
pub fn compute_notch_canvas(
    work: MonitorWorkArea,
    bar_logical_w: f64,
    bar_logical_h: f64,
    panel_logical_w: f64,
    panel_logical_h: f64,
    canvas_logical_w: f64,
    canvas_logical_h: f64,
) -> HudCanvas {
    let scale = work.dpi_scale.max(1.0);
    let work_w = (work.right - work.left).max(1);
    let work_h = (work.bottom - work.top).max(1);

    let canvas_w = ((canvas_logical_w * scale).round() as i32).max(1).min(work_w);
    let canvas_h = ((canvas_logical_h * scale).round() as i32).max(1).min(work_h);

    let bar_w = ((bar_logical_w * scale).round() as i32).max(1).min(canvas_w);
    let bar_h = ((bar_logical_h * scale).round() as i32).max(1).min(canvas_h);
    let panel_w = ((panel_logical_w * scale).round() as i32).max(1).min(canvas_w);
    let panel_h = ((panel_logical_h * scale).round() as i32)
        .max(0)
        .min((canvas_h - bar_h).max(0));

    let canvas_x = work.left + ((work_w - canvas_w) / 2).max(0);
    let canvas_y = work.top;
    let rail_x = ((canvas_w - bar_w) / 2).max(0);
    let drawer_x = ((canvas_w - panel_w) / 2).max(0);

    HudCanvas {
        x: canvas_x,
        y: canvas_y,
        width: canvas_w,
        height: canvas_h,
        rail_x,
        rail_y: 0,
        rail_w: bar_w,
        rail_h: bar_h,
        drawer_x,
        drawer_y: bar_h,
        drawer_w: panel_w,
        drawer_h: panel_h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work() -> MonitorWorkArea {
        MonitorWorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
            dpi_scale: 1.0,
        }
    }

    #[test]
    fn vertical_canvas_hugs_the_left_or_right_screen_edge() {
        let canvas = compute_canvas(work(), DockSide::Right, 0.44, 56.0, 340.0, 416.0, 580.0);
        assert_eq!((canvas.x, canvas.y, canvas.width, canvas.height), (1448, 189, 472, 580));
        assert_eq!((canvas.rail_x, canvas.rail_y, canvas.rail_w, canvas.rail_h), (416, 120, 56, 340));
        assert_eq!((canvas.drawer_x, canvas.drawer_y, canvas.drawer_w, canvas.drawer_h), (0, 0, 416, 580));

        let left = compute_canvas(work(), DockSide::Left, 0.44, 56.0, 340.0, 416.0, 580.0);
        assert_eq!((left.x, left.rail_x, left.drawer_x), (0, 0, 56));
    }

    #[test]
    fn horizontal_canvas_hugs_the_top_or_bottom_screen_edge() {
        let bottom = compute_canvas(work(), DockSide::Bottom, 0.44, 340.0, 56.0, 416.0, 580.0);
        assert_eq!(bottom.y + bottom.height, work().bottom);
        assert_eq!(bottom.rail_y + bottom.rail_h, bottom.height);
        assert_eq!((bottom.drawer_y, bottom.drawer_h), (0, bottom.height - bottom.rail_h));

        let top = compute_canvas(work(), DockSide::Top, 0.44, 340.0, 56.0, 416.0, 580.0);
        assert_eq!((top.y, top.rail_y), (0, 0));
        assert_eq!(top.drawer_y, top.rail_h);
    }

    #[test]
    fn canvas_travels_along_the_edge_and_stays_inside_the_work_area() {
        for ratio in [0.0, 0.44, 1.0] {
            let canvas = compute_canvas(work(), DockSide::Right, ratio, 56.0, 340.0, 416.0, 580.0);
            assert!(canvas.y >= 10 - 1 && canvas.y + canvas.height <= 1040, "{ratio}");
        }
        let low = compute_canvas(work(), DockSide::Right, 0.0, 56.0, 340.0, 416.0, 580.0);
        let high = compute_canvas(work(), DockSide::Right, 1.0, 56.0, 340.0, 416.0, 580.0);
        assert!(low.y < high.y);
    }

    #[test]
    fn canvas_clamps_into_tiny_work_areas_without_panicking() {
        let tiny = MonitorWorkArea {
            left: 0,
            top: 0,
            right: 300,
            bottom: 300,
            dpi_scale: 1.0,
        };
        for side in [DockSide::Left, DockSide::Right, DockSide::Top, DockSide::Bottom] {
            let canvas = compute_canvas(tiny, side, 0.5, 56.0, 340.0, 416.0, 580.0);
            assert!(canvas.width >= 1 && canvas.height >= 1, "{side:?}");
            assert!(canvas.rail_x >= 0 && canvas.drawer_x >= 0, "{side:?}");
        }
    }

    #[test]
    fn notch_canvas_anchors_top_center_and_aligns_bar_and_panel() {
        let canvas = compute_notch_canvas(work(), 300.0, 38.0, 460.0, 540.0, 480.0, 588.0);
        assert_eq!((canvas.x, canvas.y, canvas.width, canvas.height), (720, 0, 480, 588));
        assert_eq!((canvas.rail_x, canvas.rail_y, canvas.rail_w, canvas.rail_h), (90, 0, 300, 38));
        assert_eq!(
            (canvas.drawer_x, canvas.drawer_y, canvas.drawer_w, canvas.drawer_h),
            (10, 38, 460, 540)
        );
    }

    #[test]
    fn notch_canvas_clamps_into_tiny_work_area() {
        let tiny = MonitorWorkArea {
            left: 100,
            top: 20,
            right: 400,
            bottom: 320,
            dpi_scale: 1.0,
        };
        let canvas = compute_notch_canvas(tiny, 300.0, 38.0, 460.0, 540.0, 480.0, 588.0);
        assert_eq!((canvas.x, canvas.y, canvas.width, canvas.height), (100, 20, 300, 300));
        assert_eq!(canvas.rail_y, 0);
        assert_eq!(canvas.drawer_y, canvas.rail_h);
        assert!(canvas.drawer_y + canvas.drawer_h <= canvas.height);
    }

    #[test]
    fn mixed_dpi_dock_stays_inside_a_secondary_monitor() {
        for dpi_scale in [1.25, 1.5] {
            let work = MonitorWorkArea { left: -720, right: 0, top: 120, bottom: 600, dpi_scale };
            for side in [DockSide::Left, DockSide::Right, DockSide::Top, DockSide::Bottom] {
                let (w, h) = if side.vertical_rail() { (56.0, 340.0) } else { (340.0, 56.0) };
                let canvas = compute_canvas(work, side, 0.9, w, h, 416.0, 580.0);
                assert!(canvas.x >= work.left && canvas.x + canvas.width <= work.right);
                assert!(canvas.y >= work.top && canvas.y + canvas.height <= work.bottom);
                assert!(canvas.rail_x >= 0 && canvas.rail_x + canvas.rail_w <= canvas.width);
                assert!(canvas.rail_y >= 0 && canvas.rail_y + canvas.rail_h <= canvas.height);
                assert!(canvas.drawer_x + canvas.drawer_w <= canvas.width);
                assert!(canvas.drawer_y + canvas.drawer_h <= canvas.height);
            }
        }
    }
}
