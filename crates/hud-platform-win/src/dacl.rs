//! Verifies whether a directory's DACL is protected from inheritance and
//! restricted to the current user and SYSTEM.
use super::acl::{sid_text, wide, LocalMem};
use std::path::Path;
use windows_sys::Win32::{
    Foundation::GENERIC_ALL,
    Security::{
        Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT},
        GetAce, GetSecurityDescriptorControl, ACCESS_ALLOWED_ACE, ACL, CONTAINER_INHERIT_ACE,
        DACL_SECURITY_INFORMATION, INHERIT_ONLY_ACE, OBJECT_INHERIT_ACE, SE_DACL_PROTECTED,
    },
    Storage::FileSystem::FILE_ALL_ACCESS,
};

const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
const SYSTEM_SID: &str = "S-1-5-18";

pub fn is_private(path: &Path, user_sid: &str) -> bool {
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut desc = std::ptr::null_mut();
    let path = wide(path.as_os_str());
    let status = unsafe {
        GetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut desc,
        )
    };
    let _desc = LocalMem(desc);
    if status != 0 || dacl.is_null() {
        return false;
    }
    let mut control = 0;
    let mut revision = 0;
    if unsafe { GetSecurityDescriptorControl(desc, &mut control, &mut revision) } == 0
        || control & SE_DACL_PROTECTED == 0
    {
        return false;
    }
    let (mut opens, mut inherits_down) = (false, false);
    for index in 0..unsafe { (*dacl).AceCount } {
        let mut ace = std::ptr::null_mut();
        if unsafe { GetAce(dacl, u32::from(index), &mut ace) } == 0 {
            return false;
        }
        let ace = ace.cast::<ACCESS_ALLOWED_ACE>();
        let (header, mask) = unsafe { ((*ace).Header, (*ace).Mask) };
        if header.AceType != ACCESS_ALLOWED_ACE_TYPE {
            return false;
        }
        let Some(trustee) = sid_text(unsafe { std::ptr::addr_of_mut!((*ace).SidStart) }.cast())
        else {
            return false;
        };
        if trustee == SYSTEM_SID {
            continue;
        }
        if trustee != user_sid {
            return false;
        }
        let full = mask & GENERIC_ALL != 0 || mask & FILE_ALL_ACCESS == FILE_ALL_ACCESS;
        let flags = u32::from(header.AceFlags);
        let inherit_flags = OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE;
        opens |= full && flags & INHERIT_ONLY_ACE == 0;
        inherits_down |= full && flags & inherit_flags == inherit_flags;
    }
    opens && inherits_down
}
