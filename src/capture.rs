//! Frozen Win32 selection overlay. All geometry is relative to the top left of
//! the virtual desktop, in physical pixels, including on mixed-scale displays.
mod surface;
#[cfg(test)]
mod tests;
mod toolbar;

use image::RgbaImage;
use std::{
    ptr::{null, null_mut},
    sync::atomic::{AtomicU8, Ordering},
    time::Instant,
};
use surface::Surface;
use toolbar::Toolbar;
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

#[derive(Copy, Clone, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    Rect,
    Free,
    Window,
    Full,
}
const MODES: [Mode; 4] = [Mode::Rect, Mode::Free, Mode::Window, Mode::Full];

// Each editor has its own process. Hotkey and tray callbacks must be able to
// cancel a delayed or active snip even while the editor has no visible window.
const IDLE: u8 = 0;
const ACTIVE: u8 = 1;
const CANCELLED: u8 = 2;
static SESSION: AtomicU8 = AtomicU8::new(IDLE);

pub fn begin() {
    SESSION.store(ACTIVE, Ordering::Release);
}

pub fn cancel_active() -> bool {
    matches!(
        SESSION.compare_exchange(ACTIVE, CANCELLED, Ordering::AcqRel, Ordering::Acquire),
        Ok(_) | Err(CANCELLED)
    )
}

pub fn cancelled() -> bool {
    SESSION.load(Ordering::Acquire) == CANCELLED
}

pub fn end() {
    SESSION.store(IDLE, Ordering::Release);
}

fn last_error(stage: &str) -> String {
    format!("{stage}失败：{}", std::io::Error::last_os_error())
}

fn contains(area: &RECT, point: POINT) -> bool {
    (area.left..area.right).contains(&point.x) && (area.top..area.bottom).contains(&point.y)
}

fn colorref([r, g, b]: [u8; 3]) -> u32 {
    u32::from_le_bytes([r, g, b, 0])
}

struct Region {
    handle: HRGN,
    bounds: RECT,
}

impl Drop for Region {
    fn drop(&mut self) {
        unsafe { DeleteObject(self.handle) };
    }
}

impl Region {
    fn new(handle: HRGN) -> Result<Option<Self>, String> {
        if handle.is_null() {
            return Err(last_error("创建选区"));
        }
        let mut region = Self {
            handle,
            bounds: RECT::default(),
        };
        match unsafe { GetRgnBox(handle, &mut region.bounds) } {
            0 => Err(last_error("读取选区")),
            NULLREGION => Ok(None),
            _ => Ok(Some(region)),
        }
    }

    fn outline(&self, dc: HDC, color: [u8; 3], width: i32) -> Result<(), String> {
        unsafe {
            SetDCBrushColor(dc, colorref(color));
            if FrameRgn(dc, self.handle, GetStockObject(DC_BRUSH), width, width) == 0 {
                return Err(last_error("绘制选区边线"));
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct DesktopWindows {
    desktop: RECT,
    // EnumWindows supplies windows in front-to-back order.
    items: Vec<(RECT, isize)>,
}

fn local_window_rect(desktop: RECT, bounds: RECT) -> Option<RECT> {
    let mut visible = RECT::default();
    unsafe {
        if IntersectRect(&mut visible, &desktop, &bounds) == 0 {
            return None;
        }
        OffsetRect(&mut visible, -desktop.left, -desktop.top);
    }
    Some(visible)
}

unsafe extern "system" fn collect_window(hwnd: HWND, data: LPARAM) -> i32 {
    unsafe {
        if IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || hwnd == GetShellWindow()
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0
        {
            return 1;
        }
        let mut cloaked: u32 = 0;
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
        if cloaked != 0 {
            return 1;
        }
        let mut class = [0; 32];
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        if matches!(
            String::from_utf16_lossy(&class[..len as usize]).as_str(),
            "WorkerW" | "Progman"
        ) {
            return 1;
        }
        let mut bounds = RECT::default();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&raw mut bounds).cast(),
            size_of::<RECT>() as u32,
        ) < 0
            && GetWindowRect(hwnd, &mut bounds) == 0
        {
            return 1;
        }
        let windows = &mut *(data as *mut DesktopWindows);
        if let Some(visible) = local_window_rect(windows.desktop, bounds) {
            windows.items.push((visible, hwnd as isize));
        }
        1
    }
}

struct Selection {
    mode: Mode,
    screen: RECT,
    windows: Vec<(RECT, isize)>,
    cursor: POINT,
    path: Vec<POINT>,
}

impl Selection {
    fn top_window(&self, point: POINT) -> Option<(RECT, isize)> {
        self.windows
            .iter()
            .find(|(area, _)| contains(area, point))
            .copied()
    }

    fn update(&mut self, x: i32, y: i32) {
        self.cursor = POINT {
            x: x.clamp(0, self.screen.right - 1),
            y: y.clamp(0, self.screen.bottom - 1),
        };
        if self.mode == Mode::Free && self.path.last().is_some_and(|p| p.x != x || p.y != y) {
            self.path.push(self.cursor);
        }
    }

    fn arrow(&mut self, key: u16, step: i32, extend: bool) {
        if extend && self.path.is_empty() && matches!(self.mode, Mode::Rect | Mode::Free) {
            self.path.push(self.cursor);
        }
        let x = self.cursor.x + step * ((key == VK_RIGHT) as i32 - (key == VK_LEFT) as i32);
        let y = self.cursor.y + step * ((key == VK_DOWN) as i32 - (key == VK_UP) as i32);
        self.update(x, y);
    }

    fn region(&self) -> Result<Option<Region>, String> {
        let area = match self.mode {
            Mode::Full => self.screen,
            Mode::Window => match self.top_window(self.cursor) {
                Some((area, _)) => area,
                None => return Ok(None),
            },
            Mode::Rect => {
                let Some(a) = self.path.first() else {
                    return Ok(None);
                };
                let b = self.cursor;
                // Normally the drag endpoint is exclusive. Include the last
                // pixel when dragging all the way to the desktop edge.
                let edge = |p: i32, limit| if p == limit - 1 { limit } else { p };
                RECT {
                    left: a.x.min(b.x),
                    top: a.y.min(b.y),
                    right: edge(a.x.max(b.x), self.screen.right),
                    bottom: edge(a.y.max(b.y), self.screen.bottom),
                }
            }
            Mode::Free if self.path.len() < 3 => return Ok(None),
            Mode::Free => {
                return Region::new(unsafe {
                    CreatePolygonRgn(self.path.as_ptr(), self.path.len() as i32, ALTERNATE)
                });
            }
        };
        Region::new(unsafe { CreateRectRgnIndirect(&area) })
    }

    fn source(&self, area: RECT) -> isize {
        let point = if self.mode == Mode::Window {
            self.cursor
        } else {
            POINT {
                x: (area.left + area.right) / 2,
                y: (area.top + area.bottom) / 2,
            }
        };
        self.top_window(point).map_or(0, |(_, hwnd)| hwnd)
    }
}

// The overlay is owned by the dedicated capture thread. Keep all state in
// its message loop so no reentrant window procedure can alias the selection.
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CLOSE | WM_DISPLAYCHANGE | WM_CANCELMODE | WM_KILLFOCUS | WM_CAPTURECHANGED => {
                PostMessageW(hwnd, WM_APP, msg as usize, 0);
                0
            }
            WM_ACTIVATE if wp & 0xffff == WA_INACTIVE as usize => {
                PostMessageW(hwnd, WM_APP, 0, 0);
                0
            }
            WM_ERASEBKGND => 1,
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

struct Overlay(HWND);

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            ShowWindow(self.0, SW_HIDE);
            if GetCapture() == self.0 {
                ReleaseCapture();
            }
            DestroyWindow(self.0);
        }
    }
}

fn create_overlay(desktop: RECT, animate: bool) -> Result<Overlay, String> {
    unsafe {
        let class = WNDCLASSW {
            hInstance: GetModuleHandleW(null()),
            lpszClassName: w!("PlumeSnip.Selection"),
            lpfnWndProc: Some(window_proc),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(last_error("注册取景窗口"));
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | if animate { WS_EX_LAYERED } else { 0 },
            class.lpszClassName,
            w!("帧羽 · 屏幕取景"),
            WS_POPUP,
            desktop.left,
            desktop.top,
            desktop.right - desktop.left,
            desktop.bottom - desktop.top,
            null_mut(),
            null_mut(),
            class.hInstance,
            null(),
        );
        if hwnd.is_null() {
            return Err(last_error("创建取景窗口"));
        }
        Ok(Overlay(hwnd))
    }
}

struct Preview<'a> {
    snapshot: &'a Surface,
    shade: Option<Surface>,
    back: Surface,
    toolbar: Toolbar,
    ink: [u8; 3],
}

impl Preview<'_> {
    fn compose(&self, sel: &Selection) -> Result<(), String> {
        let hover = if sel.path.is_empty() {
            self.toolbar.hit(sel.cursor)
        } else {
            None
        };
        let dc = self.back.dc;
        self.shade
            .as_ref()
            .unwrap_or(self.snapshot)
            .copy_to(dc, sel.screen)?;
        unsafe {
            SetCursor(LoadCursorW(
                null_mut(),
                if hover.is_some() { IDC_HAND } else { IDC_CROSS },
            ));
            if hover.is_none()
                && let Some(region) = sel.region()?
            {
                if self.shade.is_some() {
                    SelectClipRgn(dc, region.handle);
                    self.snapshot.copy_to(dc, region.bounds)?;
                    SelectClipRgn(dc, null_mut());
                }
                region.outline(dc, self.ink, 2)?;
                self.toolbar.dimensions(dc, sel.cursor, region.bounds);
            }
            if sel.mode == Mode::Free && sel.path.len() >= 2 {
                SelectObject(dc, GetStockObject(DC_PEN));
                SetDCPenColor(dc, colorref(self.ink));
                Polyline(dc, sel.path.as_ptr(), sel.path.len() as i32);
            }
            if sel.path.is_empty() {
                self.toolbar.draw(dc, sel.mode, hover);
            }
        }
        Ok(())
    }

    fn present(&self, hwnd: HWND, screen: RECT) -> Result<(), String> {
        unsafe {
            let target = GetDC(hwnd);
            if target.is_null() {
                return Err(last_error("访问取景窗口"));
            }
            let result = self.back.copy_to(target, screen);
            ReleaseDC(hwnd, target);
            ValidateRect(hwnd, null());
            result
        }
    }
}

fn interact(
    hwnd: HWND,
    desktop: RECT,
    sel: &mut Selection,
    view: &mut Preview<'_>,
) -> Result<Option<Region>, String> {
    let mut msg = MSG::default();
    let mut dragging = false;
    let shown = Instant::now();
    unsafe {
        loop {
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                -1 => return Err(last_error("读取取景操作")),
                0 => return Ok(None),
                _ => {}
            }
            if cancelled() || GetAsyncKeyState(VK_ESCAPE.into()) < 0 {
                return Ok(None);
            }
            if msg.hwnd != hwnd {
                DispatchMessageW(&msg);
                continue;
            }
            let mut finish = false;
            let mut mode = None;
            match msg.message {
                WM_APP
                    if msg.wParam == WM_CAPTURECHANGED as usize
                        && (!dragging || GetCapture() == hwnd) =>
                {
                    continue;
                }
                WM_APP | WM_CLOSE | WM_RBUTTONDOWN | WM_CANCELMODE | WM_KILLFOCUS
                | WM_DISPLAYCHANGE => return Ok(None),
                WM_TIMER if msg.wParam == 1 => continue,
                WM_TIMER if msg.wParam == 2 => {
                    let alpha = (128 + shown.elapsed().as_millis() * 2).min(255) as u8;
                    if SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA) == 0 {
                        return Err(last_error("更新取景窗口透明度"));
                    }
                    if alpha == 255 {
                        KillTimer(hwnd, 2);
                    }
                    continue;
                }
                WM_PAINT => {
                    view.compose(sel)?;
                    view.present(hwnd, sel.screen)?;
                    continue;
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                    let (x, y) = if sel.screen.right > i16::MAX as i32
                        || sel.screen.bottom > i16::MAX as i32
                    {
                        (msg.pt.x - desktop.left, msg.pt.y - desktop.top)
                    } else {
                        (msg.lParam as i16 as i32, (msg.lParam >> 16) as i16 as i32)
                    };
                    let previous_hover = view.toolbar.hit(sel.cursor);
                    sel.update(x, y);
                    if msg.message == WM_LBUTTONDOWN {
                        if let Some(button) =
                            view.toolbar.hit(sel.cursor).filter(|_| sel.path.is_empty())
                        {
                            match button {
                                toolbar::CANCEL => return Ok(None),
                                toolbar::RELOCATE => view.toolbar.relocate(),
                                _ => mode = Some(MODES[button]),
                            }
                        } else {
                            SetCapture(hwnd);
                            if GetCapture() != hwnd {
                                return Err(last_error("获取取景鼠标输入"));
                            }
                            dragging = true;
                            sel.path = vec![sel.cursor];
                        }
                    } else if msg.message == WM_LBUTTONUP && !sel.path.is_empty() {
                        dragging = false;
                        ReleaseCapture();
                        finish = true;
                    } else if sel.path.is_empty()
                        && sel.mode != Mode::Window
                        && view.toolbar.hit(sel.cursor) == previous_hover
                    {
                        continue;
                    }
                }
                WM_KEYDOWN => {
                    let key = msg.wParam as u16;
                    match key {
                        VK_ESCAPE => return Ok(None),
                        VK_TAB if sel.path.is_empty() && msg.lParam & (1 << 30) == 0 => {
                            view.toolbar.relocate()
                        }
                        VK_1..=VK_4 => mode = Some(MODES[(key - VK_1) as usize]),
                        VK_NUMPAD1..=VK_NUMPAD4 => mode = Some(MODES[(key - VK_NUMPAD1) as usize]),
                        VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                            let step = if GetKeyState(VK_CONTROL.into()) < 0 {
                                10
                            } else {
                                1
                            };
                            sel.arrow(key, step, GetKeyState(VK_SHIFT.into()) < 0);
                            SetCursorPos(sel.cursor.x + desktop.left, sel.cursor.y + desktop.top);
                        }
                        VK_RETURN | VK_SPACE if msg.lParam & (1 << 30) == 0 => {
                            if sel.path.is_empty() && sel.mode != Mode::Window {
                                sel.path.push(sel.cursor);
                            } else {
                                finish = true;
                            }
                        }
                        _ => continue,
                    }
                }
                _ => {
                    DispatchMessageW(&msg);
                    continue;
                }
            }
            if let Some(new_mode) = mode {
                dragging = false;
                ReleaseCapture();
                sel.path.clear();
                sel.mode = new_mode;
                finish = new_mode == Mode::Full;
            }
            if finish {
                if let Some(region) = sel.region()? {
                    return Ok(Some(region));
                }
                sel.path.clear();
            }
            // Let Windows merge pointer moves into one paint. Input and
            // cancellation take priority over copying the entire desktop.
            InvalidateRect(hwnd, null(), 0);
        }
    }
}

fn choose(
    desktop: RECT,
    snapshot: &mut Surface,
    sel: &mut Selection,
    dim: bool,
    ink: [u8; 3],
) -> Result<Option<Region>, String> {
    let mut motion: i32 = 0;
    let animate = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut motion).cast(), 0);
        motion != 0 && GetSystemMetrics(SM_CMONITORS) == 1
    };
    if cancelled() {
        return Ok(None);
    }
    let mut shade = dim
        .then(|| Surface::new(sel.screen.right, sel.screen.bottom))
        .transpose()?;
    if unsafe { GdiFlush() } == 0 {
        return Err(last_error("准备屏幕位图"));
    }
    let copy = surface::ScreenCopy {
        frame: snapshot,
        shade: shade.as_mut(),
    };
    let (overlay, toolbar, back) = std::thread::scope(|scope| -> Result<_, String> {
        let worker = scope.spawn(move || copy.run(desktop));
        // Creating an invisible window can run in parallel with the screen read.
        let overlay = create_overlay(desktop, animate)?;
        let toolbar = Toolbar::new(sel.cursor, desktop)?;
        let back = Surface::new(sel.screen.right, sel.screen.bottom)?;
        worker
            .join()
            .map_err(|_| "读取屏幕的线程异常终止".to_owned())??;
        Ok((overlay, toolbar, back))
    })?;
    let mut view = Preview {
        snapshot,
        shade,
        back,
        toolbar,
        ink,
    };
    let hwnd = overlay.0;
    view.compose(sel)?;
    if cancelled() {
        return Ok(None);
    }
    unsafe {
        if animate && SetLayeredWindowAttributes(hwnd, 0, 1, LWA_ALPHA) == 0 {
            return Err(last_error("显示取景窗口"));
        }
        if SetTimer(hwnd, 1, 40, None) == 0 {
            return Err(last_error("启动取景取消检查"));
        }
        // Present the prepared first frame before activating the window.
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        view.present(hwnd, sel.screen)?;
        if GdiFlush() == 0 {
            return Err(last_error("显示取景首帧"));
        }
        if animate
            && (SetLayeredWindowAttributes(hwnd, 0, 128, LWA_ALPHA) == 0
                || SetTimer(hwnd, 2, 16, None) == 0)
        {
            return Err(last_error("启动取景渐显"));
        }
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
    }
    interact(hwnd, desktop, sel, &mut view)
}

/// Call on a dedicated thread after hiding the editor. The source is the
/// chosen window or the topmost window at the center of the selection.
pub fn snip_with_source(
    mode: Mode,
    dim: bool,
    border: Option<([u8; 3], u8)>,
    ink: [u8; 3],
) -> Result<Option<(RgbaImage, isize)>, String> {
    let mut cursor = POINT::default();
    let mut windows = DesktopWindows::default();
    unsafe {
        if SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_null() {
            return Err(last_error("切换到物理像素坐标"));
        }
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        windows.desktop = RECT {
            left,
            top,
            right: left + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            bottom: top + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        };
        if GetCursorPos(&mut cursor) == 0
            || EnumWindows(Some(collect_window), (&raw mut windows) as LPARAM) == 0
        {
            return Err(last_error("读取桌面布局"));
        }
        cursor.x -= left;
        cursor.y -= top;
    }
    let desktop = windows.desktop;
    let mut snapshot = Surface::new(desktop.right - desktop.left, desktop.bottom - desktop.top)?;
    let screen = RECT {
        left: 0,
        top: 0,
        right: desktop.right - desktop.left,
        bottom: desktop.bottom - desktop.top,
    };
    let mut sel = Selection {
        mode,
        screen,
        windows: windows.items,
        cursor,
        path: vec![],
    };
    let region = if mode == Mode::Full {
        snapshot.capture(desktop)?;
        sel.region()?
    } else {
        choose(desktop, &mut snapshot, &mut sel, dim, ink)?
    };
    let Some(region) = region else {
        return Ok(None);
    };
    let source = sel.source(region.bounds);
    Ok(Some((
        snapshot.finish(&region, sel.mode == Mode::Free, border)?,
        source,
    )))
}
