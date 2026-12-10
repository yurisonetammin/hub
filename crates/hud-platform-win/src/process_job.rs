//! One job object for every managed child. Closing the job (process exit)
//! kills the child and anything that child spawned.

use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, SetInformationJobObject,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JobObjectExtendedLimitInformation,
};
use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess};

const ASSIGN_ACCESS: u32 = 0x0100 | 0x0001;

fn job() -> Option<HANDLE> {
    static JOB: OnceLock<usize> = OnceLock::new();
    let raw = *JOB.get_or_init(|| unsafe {
        let created = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if created.is_null() {
            return 0;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let wrote = SetInformationJobObject(
            created,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if wrote == 0 {
            CloseHandle(created);
            return 0;
        }
        created as usize
    });
    let handle = raw as HANDLE;
    (!handle.is_null()).then_some(handle)
}

/// # Safety
/// `process` must be null or a live process handle opened with assign access.
pub unsafe fn assign(process: HANDLE) {
    let Some(job) = job() else { return };
    if process.is_null() {
        return;
    }
    unsafe { AssignProcessToJobObject(job, process); }
}

pub fn assign_pid(pid: u32) {
    if pid == 0 {
        return;
    }
    unsafe {
        let process = OpenProcess(ASSIGN_ACCESS, 0, pid);
        if process.is_null() {
            return;
        }
        assign(process);
        CloseHandle(process);
    }
}

pub fn terminate(pid: u32) {
    if pid == 0 {
        return;
    }
    unsafe {
        let process = OpenProcess(0x0001, 0, pid);
        if process.is_null() {
            return;
        }
        TerminateProcess(process, 1);
        CloseHandle(process);
    }
}
