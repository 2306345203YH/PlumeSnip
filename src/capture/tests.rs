use super::*;

fn selection(mode: Mode) -> Selection {
    Selection {
        mode,
        screen: RECT {
            left: 0,
            top: 0,
            right: 24,
            bottom: 18,
        },
        windows: vec![],
        path: Vec::new(),
        cursor: POINT::default(),
    }
}

fn backdrop() -> Surface {
    let result = Surface::new(24, 18).unwrap();
    unsafe {
        assert_ne!(PatBlt(result.dc, 0, 0, 24, 18, WHITENESS), 0);
        SetPixel(result.dc, 7, 6, colorref([11, 52, 193]));
    }
    result
}

#[test]
fn reverse_drag_preserves_rgb_and_retains_optional_border_only_inside() {
    let mut sel = selection(Mode::Rect);
    sel.path.push(POINT { x: 18, y: 12 });
    sel.update(2, 3);
    let region = sel.region().unwrap().unwrap();
    let capture = backdrop()
        .finish(&region, false, Some(([210, 80, 30], 2)))
        .unwrap();
    assert_eq!(capture.dimensions(), (16, 9));
    assert_eq!(capture[(0, 0)].0, [210, 80, 30, 255]);
    assert_eq!(capture[(15, 8)].0, [210, 80, 30, 255]);
    assert_eq!(capture[(5, 3)].0, [11, 52, 193, 255]);
    assert_eq!(capture[(1, 1)].0, [210, 80, 30, 255]);
    assert_eq!(capture[(2, 2)].0, [255; 4]);
}

#[test]
fn full_and_edge_to_edge_are_pixel_identical() {
    let mut sel = selection(Mode::Full);
    let full = backdrop()
        .finish(&sel.region().unwrap().unwrap(), false, None)
        .unwrap();
    sel.mode = Mode::Rect;
    sel.path.push(POINT::default());
    sel.update(100, 100);
    let drag = backdrop()
        .finish(&sel.region().unwrap().unwrap(), false, None)
        .unwrap();
    assert_eq!(drag.dimensions(), (24, 18));
    assert_eq!(drag, full);
}

#[test]
fn freeform_zeros_all_rgba_outside_and_skips_incomplete_paths() {
    let mut sel = selection(Mode::Free);
    sel.path.push(POINT { x: 2, y: 2 });
    sel.update(20, 2);
    assert!(sel.region().unwrap().is_none());
    sel.update(2, 17);
    let region = sel.region().unwrap().unwrap();
    let image = backdrop().finish(&region, true, None).unwrap();
    assert_eq!(image[(5, 4)].0, [11, 52, 193, 255]);
    assert_eq!(image[(14, 12)].0, [0; 4]);
}

#[test]
fn window_pick_respects_z_order_and_excludes_desktop() {
    let mut sel = selection(Mode::Window);
    let window = RECT {
        left: 2,
        top: 2,
        right: 15,
        bottom: 17,
    };
    sel.windows = vec![
        (
            RECT {
                left: 5,
                right: 10,
                ..window
            },
            19,
        ),
        (window, 24),
    ];
    sel.update(7, 7);
    assert_eq!(sel.source(sel.region().unwrap().unwrap().bounds), 19);
    sel.update(10, 7);
    let selected = sel.region().unwrap().unwrap();
    assert_eq!(sel.source(selected.bounds), 24);
    sel.mode = Mode::Rect;
    assert_eq!(sel.source(selected.bounds), 19);
    sel.mode = Mode::Window;
    sel.update(20, 17);
    assert!(sel.region().unwrap().is_none());
}

#[test]
fn shade_only_changes_preview() {
    let sel = selection(Mode::Full);
    let region = sel.region().unwrap().unwrap();
    let source = backdrop();
    let mut shade = Surface::new(sel.screen.right, sel.screen.bottom).unwrap();
    source.shade_into(&mut shade).unwrap();
    let shade = shade.finish(&region, false, None).unwrap();
    let image = source.finish(&region, false, None).unwrap();
    assert_eq!(image[(7, 6)].0, [11, 52, 193, 255]);
    assert!(shade[(7, 6)].0[2] < 193);
    assert!(shade[(7, 6)].0[2] > 90);
}

#[test]
fn negative_desktop_origin_is_removed_after_clipping() {
    let desktop = RECT {
        left: -1920,
        top: -240,
        right: 2560,
        bottom: 1440,
    };
    let window = RECT {
        left: -1950,
        top: -300,
        right: 80,
        bottom: 300,
    };
    let area = local_window_rect(desktop, window).unwrap();
    assert_eq!(
        (area.left, area.top, area.right, area.bottom),
        (0, 0, 2000, 540)
    );
    assert!(
        local_window_rect(
            desktop,
            RECT {
                right: -1920,
                ..window
            }
        )
        .is_none()
    );
}

#[test]
fn shift_arrows_anchor_once_then_adjust_region() {
    let mut sel = selection(Mode::Rect);
    sel.update(3, 6);
    sel.arrow(VK_RIGHT, 1, false);
    assert!(sel.region().unwrap().is_none());
    sel.arrow(VK_RIGHT, 10, true);
    sel.arrow(VK_UP, 1, true);
    sel.arrow(VK_UP, 1, false);
    let area = sel.region().unwrap().unwrap().bounds;
    assert_eq!(
        (area.left, area.top, area.right, area.bottom),
        (4, 4, 14, 6)
    );
}

/// Requires an unlocked local desktop. No input injection, file output or clipboard access.
#[test]
#[ignore = "opens a temporary test window and the real Win32 selection overlay"]
fn win32_capture_modes_and_cancel() {
    use std::{
        os::windows::io::AsRawHandle,
        thread,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetThreadId};

    const BLUE: [u8; 3] = [18, 94, 222];
    const GOLD: [u8; 3] = [245, 190, 44];
    const GREEN: [u8; 3] = [25, 183, 102];
    const CLASS: *const u16 = w!("PlumeSnip.TestPattern");
    const FRAME: RECT = RECT {
        left: 0,
        top: 0,
        right: 360,
        bottom: 240,
    };
    const PATCH: RECT = RECT {
        left: 145,
        top: 90,
        right: 215,
        bottom: 150,
    };

    unsafe extern "system" fn paint(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            if msg != WM_PAINT {
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let patch = if GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 0 {
                GOLD
            } else {
                GREEN
            };
            for (area, color) in [(FRAME, BLUE), (PATCH, patch)] {
                SetDCBrushColor(dc, colorref(color));
                FillRect(dc, &area, GetStockObject(DC_BRUSH));
            }
            EndPaint(hwnd, &ps);
            0
        }
    }

    unsafe extern "system" fn secondary(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> i32 {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe {
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return 0;
            }
            if info.dwFlags & MONITORINFOF_PRIMARY == 0 {
                (&mut *(data as *mut Vec<RECT>)).push(info.rcMonitor);
            }
        }
        1
    }

    struct Fixture(HWND);
    impl Drop for Fixture {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
                UnregisterClassW(CLASS, GetModuleHandleW(null()));
            }
        }
    }

    // Check class, process and worker thread before every PostMessage. An open
    // editor, or another process running the same test, must receive nothing.
    fn overlay(thread_id: u32) -> Option<HWND> {
        let mut hwnd = null_mut();
        unsafe {
            loop {
                hwnd = FindWindowExW(null_mut(), hwnd, w!("PlumeSnip.Selection"), null());
                if hwnd.is_null() {
                    return None;
                }
                let mut pid = 0;
                if GetWindowThreadProcessId(hwnd, &mut pid) == thread_id
                    && pid == GetCurrentProcessId()
                {
                    return Some(hwnd);
                }
            }
        }
    }

    unsafe {
        assert!(
            !SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_null()
        );
        let x = (GetSystemMetrics(SM_CXSCREEN) - FRAME.right) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - FRAME.bottom) / 2;
        let vx = x - GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = y - GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        assert!(x >= 0 && y >= 0 && vw <= i16::MAX.into() && vh <= i16::MAX.into());
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            hInstance: instance,
            lpfnWndProc: Some(paint),
            lpszClassName: CLASS,
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&class), 0);
        let fixture = Fixture(CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            CLASS,
            w!("帧羽 · 测试色块"),
            WS_POPUP,
            x,
            y,
            FRAME.right,
            FRAME.bottom,
            null_mut(),
            null_mut(),
            instance,
            null(),
        ));
        assert!(!fixture.0.is_null());

        let run = |x: i32, y: i32, mode: Mode, path: &[(i32, i32)], finish: u32| {
            let vx = x - GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vy = y - GetSystemMetrics(SM_YVIRTUALSCREEN);
            assert_ne!(
                SetWindowPos(
                    fixture.0,
                    HWND_TOPMOST,
                    x,
                    y,
                    FRAME.right,
                    FRAME.bottom,
                    SWP_SHOWWINDOW
                ),
                0
            );
            let repaint = |updated: bool| {
                SetWindowLongPtrW(fixture.0, GWLP_USERDATA, updated as isize);
                InvalidateRect(fixture.0, null(), 0);
                UpdateWindow(fixture.0);
                GdiFlush();
                DwmFlush();
                let screen = GetDC(null_mut());
                assert!(!screen.is_null());
                let patch = if updated { GREEN } else { GOLD };
                let ready = GetPixel(screen, x + 124, y + 80) == colorref(BLUE)
                    && GetPixel(screen, x + 170, y + 115) == colorref(patch);
                ReleaseDC(null_mut(), screen);
                assert!(
                    ready,
                    "pattern not visible at ({x}, {y}), {mode:?}, updated={updated}"
                );
            };
            repaint(false);

            let worker = thread::spawn(move || snip_with_source(mode, true, None, BLUE));
            let tid = GetThreadId(worker.as_raw_handle());
            assert_ne!(tid, 0);
            let start = Instant::now();
            let mut posted = mode == Mode::Full;
            let mut msg = MSG::default();
            while !worker.is_finished() {
                while PeekMessageW(&mut msg, fixture.0, 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
                if start.elapsed() > Duration::from_secs(5) {
                    if let Some(hwnd) = overlay(tid) {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                    if start.elapsed() > Duration::from_secs(6) {
                        panic!("{mode:?} timed out")
                    }
                } else if !posted && overlay(tid).is_some_and(|h| IsWindowVisible(h) != 0) {
                    let post = |message, key, position| {
                        let hwnd = overlay(tid).expect("expected this worker's overlay");
                        assert_ne!(PostMessageW(hwnd, message, key, position), 0);
                    };
                    for (i, &(px, py)) in path.iter().enumerate() {
                        let message = if i == 0 {
                            WM_LBUTTONDOWN
                        } else if i + 1 == path.len() && finish == WM_LBUTTONUP {
                            WM_LBUTTONUP
                        } else {
                            WM_MOUSEMOVE
                        };
                        post(message, 0, ((vx + px) | ((vy + py) << 16)) as isize);
                    }
                    match finish {
                        WM_KEYDOWN => post(WM_KEYDOWN, VK_ESCAPE as usize, 1),
                        WM_CANCELMODE => post(WM_CANCELMODE, 0, 0),
                        _ => {}
                    }
                    posted = true;
                }
                thread::sleep(Duration::from_millis(10));
            }
            let result = worker.join().unwrap().unwrap();
            assert!(posted && start.elapsed() < Duration::from_secs(5));
            assert!(overlay(tid).is_none());
            repaint(true);
            result
        };

        let capture = |mode, path: &[(i32, i32)]| run(x, y, mode, path, WM_LBUTTONUP);
        let verify = |image: &RgbaImage, ox: u32, oy: u32| {
            for (px, py, [r, g, b]) in [(14, 10, BLUE), (60, 45, GOLD)] {
                assert!(
                    image[(ox + px, oy + py)].0 == [r, g, b, 255],
                    "pattern mismatch"
                );
            }
        };
        let (rect, source) = capture(Mode::Rect, &[(110, 70), (250, 170)]).unwrap();
        assert_eq!(source, fixture.0 as isize);
        assert_eq!(rect.dimensions(), (140, 100));
        verify(&rect, 0, 0);
        let (free, _) = capture(
            Mode::Free,
            &[
                (110, 70),
                (250, 70),
                (250, 170),
                (180, 170),
                (180, 140),
                (110, 140),
            ],
        )
        .unwrap();
        assert_eq!(free.dimensions(), (140, 100));
        verify(&free, 0, 0);
        assert!(free[(15, 90)].0 == [0; 4]);
        let (window, source) = capture(Mode::Window, &[(170, 115), (170, 115)]).unwrap();
        assert_eq!(source, fixture.0 as isize);
        assert_eq!(
            window.dimensions(),
            (FRAME.right as u32, FRAME.bottom as u32)
        );
        verify(&window, 110, 70);
        let (full, _) = capture(Mode::Full, &[]).unwrap();
        assert_eq!(full.dimensions(), (vw as u32, vh as u32));
        verify(&full, (vx + 110) as u32, (vy + 70) as u32);
        drop(full);
        assert!(run(x, y, Mode::Rect, &[], WM_KEYDOWN).is_none());

        let mut displays = Vec::<RECT>::new();
        assert_ne!(
            EnumDisplayMonitors(
                null_mut(),
                null(),
                Some(secondary),
                (&raw mut displays) as LPARAM
            ),
            0
        );
        for area in displays {
            let x = area.left + (area.right - area.left - FRAME.right) / 2;
            let y = area.top + (area.bottom - area.top - FRAME.bottom) * 2 / 3;
            let reverse = [(250, 170), (180, 120), (110, 70)];
            let (rect, source) = run(x, y, Mode::Rect, &reverse, WM_LBUTTONUP).unwrap();
            assert_eq!(source, fixture.0 as isize);
            assert_eq!(rect.dimensions(), (140, 100));
            verify(&rect, 0, 0);
            for cancel in [WM_KEYDOWN, WM_CANCELMODE] {
                assert!(run(x, y, Mode::Rect, &reverse, cancel).is_none());
            }
        }
    }
}
