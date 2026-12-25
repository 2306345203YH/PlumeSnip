use image::{Rgba, RgbaImage};
use std::{io, process::Command, ptr::null};
use windows_sys::Win32::{
    Foundation::HANDLE,
    System::{StationsAndDesktops::*, Threading::GetCurrentThreadId},
    UI::WindowsAndMessaging::*,
};

fn object_name(handle: HANDLE) -> String {
    let mut name = [0u16; 256];
    let mut bytes = 0;
    assert!(!handle.is_null(), "{}", io::Error::last_os_error());
    let ok = unsafe {
        GetUserObjectInformationW(
            handle,
            UOI_NAME,
            name.as_mut_ptr().cast(),
            std::mem::size_of_val(&name) as u32,
            &mut bytes,
        )
    };
    assert_ne!(ok, 0, "{}", io::Error::last_os_error());
    assert!(bytes > 2);
    String::from_utf16(&name[..bytes as usize / 2 - 1]).unwrap()
}

#[test]
#[ignore = "Requires a new noninteractive Windows window station"]
fn isolated_clipboard_round_trip() {
    const CHILD: &str = "PLUMESNIP_PRIVATE_CLIPBOARD_CHILD";
    const PASSED: &str = "private clipboard round trip passed";
    if std::env::var_os(CHILD).is_none() {
        // Changing the station affects every thread, so never do this in the
        // shared test runner. A marker also catches an incorrect test filter.
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "app::clipboard_tests::isolated_clipboard_round_trip",
                "--test-threads=1",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            result.status.success() && String::from_utf8_lossy(&result.stdout).contains(PASSED),
            "{result:?}"
        );
        return;
    }

    // A desktop alone still shares its station's clipboard. Require a *new*
    // station, confirm its identity and flags, then bind this thread to it.
    // The child exits on this station, releasing its handles on every path.
    unsafe {
        let original = object_name(GetProcessWindowStation());
        let access = WINSTA_CREATEDESKTOP
            | WINSTA_ACCESSCLIPBOARD
            | WINSTA_ACCESSGLOBALATOMS
            | WINSTA_READATTRIBUTES
            | WINSTA_ENUMDESKTOPS
            | WINSTA_ENUMERATE;
        let station_name = crate::platform::wide(&format!("SnipStation-{}", std::process::id()));
        let station = CreateWindowStationW(
            station_name.as_ptr(),
            CWF_CREATE_ONLY,
            access as u32,
            null(),
        );
        let private = object_name(station);
        assert!(!private.eq_ignore_ascii_case(&original));
        assert!(!private.eq_ignore_ascii_case("WinSta0"));
        assert_ne!(
            SetProcessWindowStation(station),
            0,
            "{}",
            io::Error::last_os_error()
        );
        let name = format!("PlumeSnipClipboard-{}", std::process::id());
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let desktop = CreateDesktopW(
            wide.as_ptr(),
            null(),
            null(),
            0,
            DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS,
            null(),
        );
        assert!(!desktop.is_null(), "{}", io::Error::last_os_error());
        assert_ne!(
            SetThreadDesktop(desktop),
            0,
            "{}",
            io::Error::last_os_error()
        );
        let active = GetProcessWindowStation();
        assert_eq!(object_name(active), private);
        assert_eq!(object_name(GetThreadDesktop(GetCurrentThreadId())), name);
        let mut flags = USEROBJECTFLAGS::default();
        assert_ne!(
            GetUserObjectInformationW(
                active,
                UOI_FLAGS,
                (&raw mut flags).cast(),
                size_of::<USEROBJECTFLAGS>() as u32,
                std::ptr::null_mut(),
            ),
            0,
            "{}",
            io::Error::last_os_error()
        );
        assert_eq!(flags.dwFlags & WSF_VISIBLE as u32, 0);
    }

    let img = RgbaImage::from_fn(7, 5, |x, y| {
        Rgba([
            (x * 39) as u8,
            (y * 57) as u8,
            183,
            [255, 128, 0][(x % 3) as usize],
        ])
    });
    super::copy_image(&img).unwrap();
    let copied = arboard::Clipboard::new().unwrap().get_image().unwrap();
    assert_eq!((copied.width, copied.height), (7, 5));
    assert_eq!(copied.bytes.as_ref(), img.as_raw().as_slice());
    println!("{PASSED}");
}
