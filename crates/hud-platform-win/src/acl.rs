//! Per-user access control on Windows: current user's SID, protected DACL for
//! the current user and SYSTEM, and private directories/files created with it.
use std::{
    ffi::{c_void, OsStr},
    io,
    path::Path,
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, LocalFree, ERROR_ALREADY_EXISTS, GENERIC_READ, GENERIC_WRITE, HANDLE,
        INVALID_HANDLE_VALUE,
    },
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            GetNamedSecurityInfoW, SE_FILE_OBJECT,
        },
        GetTokenInformation, SetFileSecurityW, TokenUser, DACL_SECURITY_INFORMATION,
        OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSID, SECURITY_ATTRIBUTES,
        TOKEN_QUERY, TOKEN_USER,
    },
    Storage::FileSystem::{
        CreateDirectoryW, CreateFileW, CREATE_NEW, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_ALWAYS,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

pub(crate) fn wide(value: &OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    value.encode_wide().chain(Some(0)).collect()
}

pub(crate) struct LocalMem(pub(crate) *mut c_void);

impl Drop for LocalMem {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { LocalFree(self.0) };
        }
    }
}

pub fn current_user_sid() -> Result<String, String> {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err("Current-user token unavailable".into());
        }
        let mut bytes = 0;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut bytes);
        let mut buffer = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
        let ok = GetTokenInformation(token, TokenUser, buffer.as_mut_ptr().cast(), bytes, &mut bytes);
        CloseHandle(token);
        if ok == 0 {
            return Err("Current-user identity unavailable".into());
        }
        let sid = (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        sid_text(sid).ok_or_else(|| "Current-user identity unavailable".into())
    }
}

pub(crate) fn sid_text(sid: PSID) -> Option<String> {
    let mut text = std::ptr::null_mut();
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
        return None;
    }
    let text = LocalMem(text.cast());
    let mut count = 0;
    unsafe {
        while *text.0.cast::<u16>().add(count) != 0 {
            count += 1;
        }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(
            text.0.cast::<u16>(),
            count,
        )))
    }
}

pub(crate) fn security_descriptor(inherit: bool) -> Result<LocalMem, String> {
    let sid = current_user_sid()?;
    let flags = if inherit { "OICI" } else { "" };
    descriptor(&format!(
        "O:{sid}D:P(A;{flags};GA;;;{sid})(A;{flags};GA;;;SY)"
    ))
}

fn descriptor(sddl: &str) -> Result<LocalMem, String> {
    let sddl = wide(OsStr::new(sddl));
    let mut desc = std::ptr::null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut desc,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err("Per-user IPC access control unavailable".into());
    }
    Ok(LocalMem(desc))
}

pub fn owned_by_current_user(path: &Path) -> bool {
    path_owner_sid(path).is_some_and(|owner| current_user_sid().is_ok_and(|sid| sid == owner))
}

fn path_owner_sid(path: &Path) -> Option<String> {
    let mut owner = std::ptr::null_mut();
    let mut desc = std::ptr::null_mut();
    let path = wide(path.as_os_str());
    let status = unsafe {
        GetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut desc,
        )
    };
    let _desc = LocalMem(desc);
    if status != 0 || owner.is_null() {
        return None;
    }
    sid_text(owner)
}

pub fn private_directory(path: &Path) -> Result<(), String> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        if !parent
            .try_exists()
            .map_err(|_| "The private directory is unavailable")?
        {
            private_directory(parent)?;
        }
    }
    let desc = security_descriptor(true)?;
    let wide_path = wide(path.as_os_str());
    create_directory(&wide_path, &desc)?;
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|err| format!("The private directory is unavailable: {err}"))?;
    use std::os::windows::fs::MetadataExt;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err("The private directory cannot be a reparse point".into());
    }
    let sid = current_user_sid()?;
    if path_owner_sid(path).as_deref() != Some(sid.as_str()) {
        return Err(format!(
            "Directory must be owned by the current Windows user: {}",
            path.display()
        ));
    }
    if super::dacl::is_private(path, &sid) {
        return Ok(());
    }
    if unsafe {
        SetFileSecurityW(
            wide_path.as_ptr(),
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            desc.0,
        )
    } == 0
    {
        return Err(format!(
            "Failed to protect directory ACL: {}",
            io::Error::last_os_error()
        ));
    }
    Ok(())
}

fn create_directory(path: &[u16], desc: &LocalMem) -> Result<(), String> {
    let attrs = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: desc.0,
        bInheritHandle: 0,
    };
    if unsafe { CreateDirectoryW(path.as_ptr(), &attrs) } == 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() != Some(ERROR_ALREADY_EXISTS as i32) {
            return Err(format!("The private directory is unavailable: {err}"));
        }
    }
    Ok(())
}

pub fn private_file(path: &Path, create_new: bool) -> io::Result<std::fs::File> {
    use std::os::windows::{fs::MetadataExt, io::FromRawHandle};
    let desc = security_descriptor(false).map_err(io::Error::other)?;
    let attrs = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: desc.0,
        bInheritHandle: 0,
    };
    let handle = unsafe {
        CreateFileW(
            wide(path.as_os_str()).as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            &attrs,
            if create_new { CREATE_NEW } else { OPEN_ALWAYS },
            FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let file = unsafe { std::fs::File::from_raw_handle(handle) };
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || !owned_by_current_user(path)
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "The private file must be a regular file owned by the current user",
        ));
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use uuid::Uuid;

    struct TempDirGuard(PathBuf);
    impl TempDirGuard {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("agent-hud-acl-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn current_user_sid_is_non_empty() {
        let sid = current_user_sid().expect("SID should resolve");
        assert!(sid.starts_with("S-1-"));
    }

    #[test]
    fn private_directory_sets_and_tightens_dacl() {
        let root = TempDirGuard::new();
        let new_dir = root.0.join("new_private");
        private_directory(&new_dir).expect("new private dir should succeed");
        let sid = current_user_sid().unwrap();
        assert!(crate::dacl::is_private(&new_dir, &sid));

        let inherited = root.0.join("inherited");
        let owner = descriptor(&format!("O:{sid}")).unwrap();
        create_directory(&wide(inherited.as_os_str()), &owner).unwrap();
        assert!(!crate::dacl::is_private(&inherited, &sid));
        private_directory(&inherited).expect("tighten inherited dir");
        assert!(crate::dacl::is_private(&inherited, &sid));
    }
}
