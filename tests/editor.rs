use std::{
    fs,
    os::windows::io::AsRawHandle,
    process::{Child, Command},
    ptr::{null, null_mut},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{FILETIME, HWND, RECT},
        Graphics::Gdi::UpdateWindow,
        System::{LibraryLoader::GetModuleHandleW, Threading::GetProcessTimes},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

struct TestChild(Child);

impl Drop for TestChild {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn check_idle(child: &Child, stage: &str) {
    let cpu = || {
        let (mut start, mut exit, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        assert_ne!(
            unsafe {
                GetProcessTimes(
                    child.as_raw_handle(),
                    &mut start,
                    &mut exit,
                    &mut kernel,
                    &mut user,
                )
            },
            0
        );
        let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        Duration::from_micros((ticks(kernel) + ticks(user)) / 10)
    };
    thread::sleep(Duration::from_millis(550));
    let before = cpu();
    let now = Instant::now();
    thread::sleep(Duration::from_millis(900));
    let used = cpu() - before;
    eprintln!("{stage}: {used:?} CPU in {:?}", now.elapsed());
    assert!(used < now.elapsed() / 2, "{stage} busy loop");
}

fn wait_for<T>(stage: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(result) = check() {
            return result;
        }
        assert!(start.elapsed() < Duration::from_secs(8), "timeout: {stage}");
        thread::sleep(Duration::from_millis(10));
    }
}

fn window(pid: u32, title: &str, class: *const u16, min_width: i32) -> Option<HWND> {
    let mut hwnd = null_mut();
    unsafe {
        loop {
            hwnd = FindWindowExW(null_mut(), hwnd, class, null());
            if hwnd.is_null() {
                return None;
            }
            let mut owner = 0;
            GetWindowThreadProcessId(hwnd, &mut owner);
            if owner != pid {
                continue;
            }
            let mut text = [0; 64];
            let n = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32);
            let mut rect = RECT::default();
            if text[..n as usize].iter().copied().eq(title.encode_utf16())
                && GetWindowRect(hwnd, &mut rect) != 0
                && rect.right - rect.left >= min_width
            {
                return Some(hwnd);
            }
        }
    }
}

#[test]
#[ignore = "opens the real editor on an unlocked Windows desktop"]
fn delayed_snip_restores_same_editor() {
    run_snips(false);
}

#[test]
#[ignore = "takes two snips of a test tile and cancels an in-editor prompt"]
fn consecutive_snips_keep_the_editor_responsive() {
    run_snips(true);
}

fn run_snips(repeat: bool) {
    let root = tempfile::tempdir().unwrap();
    let prefs = root.path().join("PlumeSnip");
    fs::create_dir(&prefs).unwrap();
    fs::write(
        prefs.join("settings.json"),
        r#"{
        "hotkey":"Ctrl+Alt+X", "tray":false, "auto_copy":false, "copy_edits":false,
        "prompt":false, "dim":true, "border":false, "border_width":1, "ink":[237,50,42], "show_hints":false,
        "url":false, "touch":false, "multi":false, "mode":"Rect", "delay":1,
        "brushes":[
            {"rgb":[229,44,58],"width":4,"square":false},
            {"rgb":[31,44,60],"width":3,"square":false},
            {"rgb":[255,225,0],"width":20,"square":true}
        ]
    }"#.replace("\"prompt\":false", &format!("\"prompt\":{repeat}")),
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_plumesnip"));
    if !repeat {
        command.arg("--child");
    }
    let mut child = TestChild(
        command
            .arg("--snip")
            .env("LOCALAPPDATA", root.path())
            .spawn()
            .unwrap(),
    );
    let pid = child.0.id();
    let original = || window(pid, "帧羽 · 截图与标注", null(), 680);
    let picker = || window(pid, "帧羽 · 屏幕取景", w!("PlumeSnip.Selection"), 680);
    let edited = || window(pid, "*截图  -  帧羽 · 截图与标注", null(), 680);
    let prompt = || window(pid, "等待确认 · *截图  -  帧羽 · 截图与标注", null(), 680);
    unsafe {
        assert!(
            !SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_null()
        );
        let editor = wait_for("editor", original);
        let start = Instant::now();

        // Select a blank rectangle owned by the test, never a user's document.
        const SS_WHITERECT: u32 = 6;
        let x = GetSystemMetrics(SM_CXSCREEN) / 2;
        let y = GetSystemMetrics(SM_CYSCREEN) / 2;
        let select_tile = |first: bool| {
            let tile = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                null(),
                WS_POPUP | WS_VISIBLE | SS_WHITERECT,
                x,
                y,
                112,
                84,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!tile.is_null());
            UpdateWindow(tile);
            let overlay = wait_for("visible selection overlay", || {
                if first {
                    assert_eq!(IsWindowVisible(editor), 0, "editor flashed before --snip");
                }
                picker().filter(|&hwnd| IsWindowVisible(hwnd) != 0)
            });
            DestroyWindow(tile);
            assert!(
                start.elapsed() >= Duration::from_millis(900),
                "one-second delay skipped"
            );
            if first {
                assert_eq!(original(), Some(editor));
            }
            assert_eq!(IsWindowVisible(editor), 0, "editor visible during capture");

            let px = x - GetSystemMetrics(SM_XVIRTUALSCREEN);
            let py = y - GetSystemMetrics(SM_YVIRTUALSCREEN);
            for (message, dx, dy) in [(WM_LBUTTONDOWN, 8, 8), (WM_LBUTTONUP, 104, 76)] {
                assert_eq!(picker(), Some(overlay));
                let pos = ((px + dx) | ((py + dy) << 16)) as isize;
                assert_ne!(PostMessageW(overlay, message, 0, pos), 0);
            }
        };
        select_tile(true);
        let restored = || {
            (edited() == Some(editor) && IsWindowVisible(editor) != 0 && picker().is_none())
                .then_some(())
        };
        wait_for("same editor restored with unsaved image", restored);
        assert_eq!(edited(), Some(editor));
        check_idle(&child.0, "editor after capture");
        let key = |vk: u16| {
            let pos = (MapVirtualKeyW(vk.into(), MAPVK_VK_TO_VSC) << 16) | 1;
            assert_ne!(PostMessageW(editor, WM_KEYDOWN, vk.into(), pos as isize), 0);
            assert_ne!(
                PostMessageW(editor, WM_KEYUP, vk.into(), (pos | 0xc0000000) as isize),
                0
            );
        };
        if repeat {
            let tray = window(pid, "PlumeSnip Tray", w!("PlumeSnipTrayService"), 0).unwrap();
            assert_ne!(PostMessageW(tray, WM_COMMAND, 3, 0), 0);
            select_tile(false);
            wait_for("save prompt visible in the editor", || {
                prompt().filter(|&h| h == editor && IsWindowVisible(h) != 0)
            });
            assert!(IsWindowEnabled(editor) != 0 && IsWindowVisible(editor) != 0);
            assert!(picker().is_none() && window(pid, "帧羽", w!("#32770"), 0).is_none());
            check_idle(&child.0, "save prompt");
            key(VK_ESCAPE);
            wait_for("cancel keeps the unsaved editor", restored);
            assert_ne!(PostMessageW(tray, WM_COMMAND, 3, 0), 0);
            wait_for("another snip", || {
                picker().filter(|&h| IsWindowVisible(h) != 0)
            });
            assert_ne!(PostMessageW(tray, WM_COMMAND, 1, 0), 0);
            wait_for("tray open cancels capture", restored);
        }
        assert_ne!(PostMessageW(editor, WM_CLOSE, 0, 0), 0);
        if repeat {
            wait_for("confirm closing the test image", prompt);
            key(VK_N);
        }
        let status = wait_for("normal exit", || child.0.try_wait().unwrap());
        assert!(status.success(), "unexpected process status {status}");
    }
}

#[test]
#[ignore = "opens the main editor and requires a running Windows notification area"]
fn default_close_hides_until_tray_open_or_exit() {
    const OPEN: usize = 1;
    const EXIT: usize = 2;
    let root = tempfile::tempdir().unwrap();
    let mut child = TestChild(
        Command::new(env!("CARGO_BIN_EXE_plumesnip"))
            .env("LOCALAPPDATA", root.path())
            .spawn()
            .unwrap(),
    );
    let pid = child.0.id();
    let editor = || window(pid, "帧羽 · 截图与标注", null(), 680);
    let tray = || window(pid, "PlumeSnip Tray", w!("PlumeSnipTrayService"), 0);
    let main = wait_for("editor", editor);
    let service = wait_for("tray service", tray);
    unsafe {
        let picker = || window(pid, "帧羽 · 屏幕取景", w!("PlumeSnip.Selection"), 680);
        let snip = |background: bool| {
            let start = Instant::now();
            assert_ne!(PostMessageW(service, WM_COMMAND, 3, 0), 0);
            let mut flashed = false;
            let overlay = loop {
                if background && IsWindowVisible(main) != 0 {
                    flashed = true;
                }
                if let Some(h) = picker().filter(|&h| IsWindowVisible(h) != 0) {
                    break h;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(4),
                    "snip failed to start"
                );
                thread::sleep(Duration::from_millis(1));
            };
            eprintln!(
                "background={background}, overlay after {:?}, editor flashed={flashed}",
                start.elapsed()
            );
            assert_eq!(IsWindowVisible(main), 0);
            assert_ne!(PostMessageW(overlay, WM_KEYDOWN, VK_ESCAPE.into(), 1), 0);
            wait_for("overlay closed", || picker().is_none().then_some(()));
            if background {
                for _ in 0..100 {
                    flashed |= IsWindowVisible(main) != 0;
                    thread::sleep(Duration::from_millis(2));
                }
                assert!(!flashed, "tray capture briefly showed the editor");
            } else {
                wait_for("editor after cancel", || {
                    (IsWindowVisible(main) != 0).then_some(())
                });
            }
        };
        wait_for("initial display", || {
            (IsWindowVisible(main) != 0).then_some(())
        });
        check_idle(&child.0, "ready");
        snip(false);
        for command in [None, Some(OPEN), Some(EXIT)] {
            wait_for("visible editor", || {
                (editor() == Some(main) && IsWindowVisible(main) != 0).then_some(())
            });
            assert_ne!(PostMessageW(main, WM_CLOSE, 0, 0), 0);
            wait_for("editor hidden in tray", || {
                assert!(
                    child.0.try_wait().unwrap().is_none(),
                    "close exited the app"
                );
                (editor() == Some(main) && IsWindowVisible(main) == 0).then_some(())
            });
            assert_eq!(tray(), Some(service));
            if let Some(command) = command {
                assert_ne!(PostMessageW(service, WM_COMMAND, command, 0), 0);
            } else {
                check_idle(&child.0, "tray");
                for _ in 0..3 {
                    snip(true);
                }
                let mut relaunch = TestChild(
                    Command::new(env!("CARGO_BIN_EXE_plumesnip"))
                        .env("LOCALAPPDATA", root.path())
                        .spawn()
                        .unwrap(),
                );
                assert!(
                    wait_for("reopen existing instance", || relaunch
                        .0
                        .try_wait()
                        .unwrap())
                    .success()
                );
            }
        }
    }
    let status = wait_for("tray exit", || child.0.try_wait().unwrap());
    assert!(status.success(), "unexpected process status {status}");
}
