use std::path::PathBuf;
use windows::Win32::{
    Foundation::HWND,
    System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED},
    UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH},
};

pub(super) fn pick(owner: Option<usize>) -> Result<Option<PathBuf>, String> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() }.map_err(|err| err.to_string())?;
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) { unsafe { CoUninitialize() }; }
    }
    let _apartment = Apartment;
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).map_err(|err| err.to_string())?;
        let options = dialog.GetOptions().map_err(|err| err.to_string())?;
        dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).map_err(|err| err.to_string())?;
        match dialog.Show(owner.map(|handle| HWND(handle as *mut _))) {
            Ok(()) => {}
            Err(err) if err.code().0 as u32 == 0x800704c7 => return Ok(None),
            Err(err) => return Err(err.to_string()),
        }
        let selected = dialog.GetResult().and_then(|item| item.GetDisplayName(SIGDN_FILESYSPATH)).map_err(|err| err.to_string())?;
        let path = selected.to_string().map(PathBuf::from).map_err(|err| err.to_string());
        CoTaskMemFree(Some(selected.0.cast()));
        path.map(Some)
    }
}
