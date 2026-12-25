use image::{ImageFormat, RgbaImage};
use std::{
    cell::{Cell, RefCell},
    ffi::OsString,
    mem::transmute,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    process::Command,
    ptr::null_mut,
    time::SystemTime,
};
use tempfile::TempPath;
use windows::{
    ApplicationModel::DataTransfer::{DataPackage, DataRequestedEventArgs, DataTransferManager},
    Foundation::{Collections::IIterable, EventRegistrationToken, TypedEventHandler},
    Storage::{IStorageItem, StorageFile, Streams::RandomAccessStreamReference},
    Win32::{
        Foundation::{E_POINTER, HWND},
        System::WinRT::{RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize},
        UI::Shell::IDataTransferManagerInterop,
    },
    core::{Error, HRESULT, HSTRING, Interface, factory},
};
use windows_sys::{
    Win32::{
        Foundation::FreeLibrary,
        System::{LibraryLoader::*, Mapi::*, SystemInformation::GetSystemDirectoryW},
        UI::Shell::{OAIF_EXEC, OPENASINFO, SHOpenWithDialog},
    },
    core::{s, w},
};

// The Windows share pane and external editors can open the file after the
// initiating call returns. Keep their temporary copies alive on the UI thread.
thread_local! {
    static SHARE: Cell<Option<(DataTransferManager, EventRegistrationToken, TempPath)>> = const {Cell::new(None)};
    static EXTERNAL: RefCell<Vec<(TempPath, SystemTime)>> = const {RefCell::new(Vec::new())};
}

pub fn shutdown() {
    close_share();
    // Don't delete a copy if the user saved changes in the external program.
    for (path, original) in EXTERNAL.take() {
        if path
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|time| time != original)
        {
            let _ = path.keep();
        }
    }
}

fn temporary_png(img: &RgbaImage) -> Result<TempPath, String> {
    let mut file = tempfile::Builder::new()
        .prefix("Snip-")
        .suffix(".png")
        .tempfile()
        .map_err(|e| e.to_string())?;
    img.write_to(file.as_file_mut(), ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(file.into_temp_path())
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

pub fn open_with(img: &RgbaImage, hwnd: isize, paint: bool) -> Result<(), String> {
    let path = temporary_png(img)?;
    let original = path
        .metadata()
        .and_then(|m| m.modified())
        .map_err(|e| e.to_string())?;
    if paint {
        let mut folder = [0u16; 260];
        let len = unsafe { GetSystemDirectoryW(folder.as_mut_ptr(), folder.len() as u32) } as usize;
        if len == 0 || len >= folder.len() {
            return Err("未找到 Windows 系统目录".into());
        }
        let exe = PathBuf::from(OsString::from_wide(&folder[..len])).join("mspaint.exe");
        Command::new(exe)
            .arg(&path)
            .spawn()
            .map_err(|e| format!("无法打开画图，{e}"))?;
    } else {
        let name = wide(&path);
        let info = OPENASINFO {
            pcszFile: name.as_ptr(),
            oaifInFlags: OAIF_EXEC,
            ..Default::default()
        };
        let result = HRESULT(unsafe { SHOpenWithDialog(hwnd as _, &info) });
        if result == HRESULT::from_win32(1223) {
            return Ok(()); // ERROR_CANCELLED
        }
        result.ok().map_err(|e| format!("无法选择打开方式，{e}"))?;
    }
    EXTERNAL.with_borrow_mut(|files| files.push((path, original)));
    Ok(())
}

pub fn mail(img: &RgbaImage, hwnd: isize, attachment: bool) -> Result<(), String> {
    let path = temporary_png(img)?;
    let mut name = wide(&path);
    let mut filename = wide(Path::new("截图.png"));
    let mut title = wide(Path::new("截图"));
    let mut body = [b' ' as u16, 0];
    let mut file = MapiFileDescW {
        // Inline replaces the first space in NoteText. Position -1 is an attachment.
        nPosition: if attachment { u32::MAX } else { 0 },
        lpszPathName: name.as_mut_ptr(),
        lpszFileName: filename.as_mut_ptr(),
        ..Default::default()
    };
    let message = MapiMessageW {
        lpszSubject: title.as_mut_ptr(),
        lpszNoteText: body.as_mut_ptr(),
        nFileCount: 1,
        lpFiles: &mut file,
        ..Default::default()
    };
    // Simple MAPI is optional. Require the modal compose dialog, no recipients.
    let status = unsafe {
        let dll = LoadLibraryExW(w!("mapi32.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if dll.is_null() {
            return Err("未安装支持 MAPI 的邮件客户端".into());
        }
        let send = transmute::<windows_sys::Win32::Foundation::FARPROC, LPMAPISENDMAILW>(
            GetProcAddress(dll, s!("MAPISendMailW")),
        );
        let status =
            send.map(|send| send(0, hwnd as usize, &message, MAPI_DIALOG | MAPI_LOGON_UI, 0));
        FreeLibrary(dll);
        status
    };
    match status {
        Some(0 | MAPI_USER_ABORT) => Ok(()),
        Some(code) => Err(format!("无法创建邮件，请检查默认邮件客户端（MAPI {code}）")),
        None => Err("邮件客户端不支持 Unicode MAPI".into()),
    }
}

pub fn share(img: &RgbaImage, hwnd: isize) -> Result<(), String> {
    let path = temporary_png(img)?;
    close_share();
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }.map_err(|e| e.to_string())?;
    if let Err(e) = show_share(HWND(hwnd as _), path) {
        unsafe { RoUninitialize() };
        return Err(format!("无法打开系统共享，{e}"));
    }
    Ok(())
}

fn close_share() {
    if let Some((manager, token, _file)) = SHARE.take() {
        let _ = manager.RemoveDataRequested(token);
        drop(manager);
        unsafe { RoUninitialize() };
    }
}

fn share_data(path: &Path) -> windows::core::Result<DataPackage> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.get()?;
    let bitmap = RandomAccessStreamReference::CreateFromFile(&file)?;
    let data = DataPackage::new()?;
    data.Properties()?.SetTitle(&HSTRING::from("截图"))?;
    data.Properties()?.SetThumbnail(&bitmap)?;
    data.SetBitmap(&bitmap)?;
    let items = IIterable::<IStorageItem>::try_from(vec![Some(file.cast()?)])?;
    data.SetStorageItemsReadOnly(&items)?;
    Ok(data)
}

fn show_share(hwnd: HWND, path: TempPath) -> windows::core::Result<()> {
    let interop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    let manager: DataTransferManager = unsafe { interop.GetForWindow(hwnd)? };
    let data = share_data(&path)?;
    let handler =
        TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(move |_, args| {
            let args = args
                .as_ref()
                .ok_or_else(|| Error::from_hresult(E_POINTER))?;
            args.Request()?.SetData(&data)
        });
    let token = manager.DataRequested(&handler)?;
    if let Err(e) = unsafe { interop.ShowShareUIForWindow(hwnd) } {
        manager.RemoveDataRequested(token)?;
        return Err(e);
    }
    SHARE.set(Some((manager, token, path)));
    Ok(())
}

#[test]
fn local_share_package_contains_bitmap_and_file() {
    use windows::ApplicationModel::DataTransfer::StandardDataFormats;
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }.unwrap();
    {
        let temp = temporary_png(&RgbaImage::new(7, 9)).unwrap();
        let view = share_data(&temp).unwrap().GetView().unwrap();
        assert!(
            view.Contains(&StandardDataFormats::Bitmap().unwrap())
                .unwrap()
        );
        let items = view.GetStorageItemsAsync().unwrap().get().unwrap();
        assert_eq!(items.Size().unwrap(), 1);
        assert_eq!(items.GetAt(0).unwrap().Path().unwrap(), temp.as_os_str());
    }
    unsafe { RoUninitialize() };
}
