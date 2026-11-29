//! Persistent display identity. Windows names GDI sources `\\.\DISPLAY1` and
//! may renumber them when a display is plugged or the enumeration order
//! changes, so a HUD pinned by that name can land on the wrong screen.
//! QueryDisplayConfig exposes each active path's hardware device path
//! (`monitorDevicePath`), which survives both; the HUD pins screens by it and
//! falls back to the session-only GDI identity when the query is denied.

use hud_core::MonitorInfoView;

#[cfg(windows)]
use windows_sys::Win32::{
    Devices::Display::{
        DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
        DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
        DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
        DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
    },
    Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS},
};

/// What one active display path reports: the GDI source name it is reached
/// through, the hardware-persistent device path, and the friendly name.
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayIdentity {
    pub source: String,
    pub device_path: Option<String>,
    pub name: Option<String>,
}

/// A screen the HUD addresses: the session-only runtime id it falls back to,
/// and the persistent id when the OS could supply one.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenIdentity {
    pub runtime_id: String,
    pub persistent_id: Option<String>,
    pub name: Option<String>,
}

fn utf16_string(value: &[u16]) -> Option<String> {
    let length = value.iter().position(|&unit| unit == 0).unwrap_or(value.len());
    String::from_utf16(&value[..length]).ok().filter(|s| !s.is_empty())
}

/// GDI source names compare equal however they are spelled: EnumDisplayMonitors
/// reports `DISPLAY1` while DisplayConfig's GET_SOURCE_NAME returns the same
/// source as `\\.\DISPLAY1`. Keys are case-insensitive and prefix-insensitive.
fn gdi_key(name: &str) -> &str {
    name.trim_start_matches(r"\\.\")
}

/// The persistent key for a GDI source: its device path when exactly one
/// active path carries that source and no other path shares the device path.
/// Mirrored or duplicated targets must never give two independently placed
/// HUD windows the same persistent key.
pub fn resolve_identity(
    identities: &[DisplayIdentity],
    source: &str,
) -> Option<ScreenIdentity> {
    let wanted = gdi_key(source);
    let mut matches = identities.iter().filter(|identity| {
        gdi_key(&identity.source).eq_ignore_ascii_case(wanted)
    });
    let candidate = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    let unique_path = candidate.device_path.as_deref().is_some_and(|path| {
        identities
            .iter()
            .filter(|identity| {
                identity
                    .device_path
                    .as_deref()
                    .is_some_and(|other| other.eq_ignore_ascii_case(path))
            })
            .count()
            == 1
    });
    Some(ScreenIdentity {
        runtime_id: format!("monitor:{}", source.to_ascii_lowercase()),
        persistent_id: unique_path
            .then(|| candidate.device_path.clone())
            .flatten()
            .map(|path| format!("windows-display:{}", path.to_ascii_lowercase())),
        name: candidate.name.clone(),
    })
}

/// The screen identity of a monitor that no active path accounted for.
pub fn fallback_identity(index: usize) -> ScreenIdentity {
    ScreenIdentity {
        runtime_id: format!("monitor:{index}"),
        persistent_id: None,
        name: None,
    }
}

/// Fills each monitor's runtime id, persistent id and friendly name from one
/// QueryDisplayConfig snapshot. Monitors the query cannot account for keep a
/// session-only identity, so the HUD still renders when the API is denied
/// (remote sessions, non-WDDM drivers).
pub fn apply_display_identities(monitors: &mut [MonitorInfoView]) {
    let identities = active_identities();
    for (index, monitor) in monitors.iter_mut().enumerate() {
        let runtime_id = if monitor.name.is_empty() {
            fallback_identity(index).runtime_id
        } else {
            format!("monitor:{}", monitor.name.to_ascii_lowercase())
        };
        monitor.runtime_id = runtime_id.clone();
        monitor.screen_id = runtime_id.clone();
        monitor.persistent_id = None;
        if let Some(identity) = resolve_identity(&identities, &monitor.name) {
            if let Some(persistent) = identity.persistent_id {
                monitor.persistent_id = Some(persistent.clone());
                monitor.screen_id = persistent;
            }
            if let Some(name) = identity.name {
                monitor.name = name;
            }
        }
    }
}

#[cfg(windows)]
fn active_paths() -> Result<Vec<DISPLAYCONFIG_PATH_INFO>, u32> {
    // A display can connect between the size query and the snapshot; Windows
    // asks callers to size the arrays again on ERROR_INSUFFICIENT_BUFFER.
    for _ in 0..3 {
        let (mut path_count, mut mode_count) = (0u32, 0u32);
        let status =
            unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count) };
        if status != ERROR_SUCCESS {
            return Err(status);
        }
        if path_count == 0 {
            return Ok(Vec::new());
        }
        // SAFETY: zeroed Win32 structs are valid to fill in field by field.
        let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> =
            vec![unsafe { std::mem::zeroed() }; path_count as usize];
        let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> =
            vec![unsafe { std::mem::zeroed() }; mode_count as usize];
        let status = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                std::ptr::null_mut(),
            )
        };
        if status == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        if status != ERROR_SUCCESS {
            return Err(status);
        }
        paths.truncate(path_count as usize);
        return Ok(paths);
    }
    Err(ERROR_INSUFFICIENT_BUFFER)
}

#[cfg(windows)]
fn device_info_name(
    path: &DISPLAYCONFIG_PATH_INFO,
    target: bool,
) -> Option<(String, Option<String>)> {
    if target {
        let mut info = DISPLAYCONFIG_TARGET_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            },
            ..unsafe { std::mem::zeroed() }
        };
        let ok = unsafe { DisplayConfigGetDeviceInfo(&mut info.header) } == 0;
        return ok.then(|| {
            (
                utf16_string(&info.monitorFriendlyDeviceName).unwrap_or_default(),
                utf16_string(&info.monitorDevicePath),
            )
        });
    }
    let mut info = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: path.sourceInfo.adapterId,
            id: path.sourceInfo.id,
        },
        ..unsafe { std::mem::zeroed() }
    };
    let ok = unsafe { DisplayConfigGetDeviceInfo(&mut info.header) } == 0;
    ok.then(|| (utf16_string(&info.viewGdiDeviceName).unwrap_or_default(), None))
}

#[cfg(windows)]
fn active_identities() -> Vec<DisplayIdentity> {
    let Ok(paths) = active_paths() else {
        return Vec::new();
    };
    paths
        .iter()
        .filter_map(|path| {
            let (source, _) = device_info_name(path, false)?;
            // Keep the source even when its target query fails: another
            // successful path for the same source must not stand in for it.
            let (name, device_path) =
                device_info_name(path, true).unwrap_or((String::new(), None));
            let name = (!name.is_empty()).then_some(name);
            Some(DisplayIdentity {
                source,
                device_path: device_path.filter(|path| !path.is_empty()),
                name,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(source: &str, device_path: &str) -> DisplayIdentity {
        DisplayIdentity {
            source: source.into(),
            device_path: Some(device_path.into()),
            name: Some("Same model".into()),
        }
    }

    #[test]
    fn identity_follows_device_path_when_display_order_changes() {
        let before = [
            identity(r"\\.\DISPLAY1", r"\\?\DISPLAY#ABC#first"),
            identity(r"\\.\DISPLAY2", r"\\?\DISPLAY#ABC#second"),
        ];
        let after = [
            identity(r"\\.\DISPLAY2", r"\\?\display#abc#FIRST"),
            identity(r"\\.\DISPLAY1", r"\\?\DISPLAY#ABC#second"),
        ];
        let id = |identities: &[DisplayIdentity], source: &str| {
            resolve_identity(identities, source).unwrap().persistent_id
        };
        assert_eq!(id(&before, r"\\.\DISPLAY1"), id(&after, r"\\.\display2"));
        assert_ne!(id(&before, r"\\.\DISPLAY1"), id(&before, r"\\.\DISPLAY2"));
    }

    #[test]
    fn mirrored_missing_and_duplicate_targets_keep_session_identity() {
        let source = r"\\.\DISPLAY1";
        let mut identities = vec![identity(source, "first"), identity(source, "second")];
        assert!(resolve_identity(&identities, source)
            .is_none_or(|identity| identity.persistent_id.is_none()));
        identities[1].device_path = None;
        assert!(resolve_identity(&identities, source)
            .is_none_or(|identity| identity.persistent_id.is_none()));
        identities = vec![identity(source, "same"), identity(r"\\.\DISPLAY2", "SAME")];
        assert!(resolve_identity(&identities, source)
            .is_none_or(|identity| identity.persistent_id.is_none()));
        assert_eq!(fallback_identity(2).runtime_id, "monitor:2");
    }

    #[test]
    fn unknown_sources_fall_back_to_runtime_ids() {
        let identities = vec![identity(r"\\.\DISPLAY1", "first")];
        let resolved = resolve_identity(&identities, r"\\.\DISPLAY9");
        assert!(resolved.is_none());
        assert_eq!(fallback_identity(0).persistent_id, None);
    }

    #[test]
    fn gdi_names_match_with_or_without_the_device_prefix() {
        // EnumDisplayMonitors yields `DISPLAY1`; DisplayConfig's GET_SOURCE_NAME
        // reports the very same source as `\\.\DISPLAY1`. The two spellings
        // must meet, or persistent pinning never binds on a real desktop.
        let identities = vec![identity(r"\\.\DISPLAY1", r"\\?\DISPLAY#ABC#first")];
        for source in [r"\\.\DISPLAY1", "DISPLAY1", r"\\.\display1", "display1"] {
            let resolved = resolve_identity(&identities, source);
            assert_eq!(
                resolved.and_then(|identity| identity.persistent_id),
                Some("windows-display:\\\\?\\display#abc#first".into()),
                "{source}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn enumerate_binds_persistent_ids_on_live_displays() {
        // On a real console session the GDI enumeration and the display-config
        // identities must meet end to end; skipped where the query is denied
        // (remote sessions, non-WDDM drivers).
        let paths = active_paths();
        let Ok(paths) = paths else {
            return;
        };
        if paths.is_empty() {
            return;
        }
        let monitors = crate::window::enumerate_monitors();
        assert!(!monitors.is_empty());
        assert!(
            monitors.iter().any(|m| m.persistent_id.is_some()),
            "no monitor got a persistent id; source-name matching is broken: {:?}",
            monitors
        );
    }
}
