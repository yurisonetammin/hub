//! Global pointer state for the HUD's click-through poller: cursor position
//! plus button and modifier sampling. GetAsyncKeyState reports *physical*
//! buttons, so the user's swapped primary button (SM_SWAPBUTTON) is mapped
//! back to the logical primary, matching what the WebView's pointer events
//! report.

use serde::Serialize;

#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::POINT,
    UI::Input::KeyboardAndMouse::GetAsyncKeyState,
    UI::WindowsAndMessaging::{GetCursorPos, GetSystemMetrics, SM_SWAPBUTTON},
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct PointerState {
    pub x: i32,
    pub y: i32,
    /// Logical button bitmask: 1 primary, 2 secondary, 4 middle, 8 back, 16 forward.
    pub buttons: u32,
    pub alt: bool,
    pub ctrl: bool,
    pub meta: bool,
    pub shift: bool,
}

#[cfg(windows)]
fn key_down(virtual_key: i32) -> bool {
    // Query only current button/modifier state; the low "pressed since last
    // call" bit is deliberately ignored — no keyboard event stream is installed.
    unsafe { GetAsyncKeyState(virtual_key) < 0 }
}

#[cfg(windows)]
fn logical_mouse_buttons(swapped: bool) -> (i32, i32) {
    if swapped {
        (0x02, 0x01)
    } else {
        (0x01, 0x02)
    }
}

#[cfg(windows)]
pub fn pointer_state() -> Option<PointerState> {
    let mut point = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut point) } == 0 {
        return None;
    }
    let (primary, secondary) =
        logical_mouse_buttons(unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0);
    let buttons = [
        (primary, 1u32),
        (secondary, 2),
        (0x04, 4),
        (0x05, 8),
        (0x06, 16),
    ]
    .into_iter()
    .fold(0u32, |bits, (key, mask)| {
        if key_down(key) {
            bits | mask
        } else {
            bits
        }
    });
    Some(PointerState {
        x: point.x,
        y: point.y,
        buttons,
        alt: key_down(0x12),
        ctrl: key_down(0x11),
        meta: key_down(0x5B) || key_down(0x5C),
        shift: key_down(0x10),
    })
}

#[cfg(not(windows))]
pub fn pointer_state() -> Option<PointerState> {
    None
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn swapped_buttons_map_secondary_to_primary_bit() {
        assert_eq!(logical_mouse_buttons(false), (0x01, 0x02));
        assert_eq!(logical_mouse_buttons(true), (0x02, 0x01));
    }

    #[test]
    fn samples_pointer_state_where_a_console_exists() {
        // A hosted runner without an interactive desktop may report None;
        // anything returned must carry a coherent button bitmask.
        if let Some(state) = pointer_state() {
            assert!(state.buttons & !0b11111 == 0, "{:b}", state.buttons);
        }
    }
}
