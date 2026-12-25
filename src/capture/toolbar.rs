use super::*;

const BLUE: u32 = 0xc45f00;
const DARK: u32 = 0x332519;
const WHITE: u32 = 0xffffff;
pub(super) const RELOCATE: usize = 4;
pub(super) const CANCEL: usize = 5;
const BUTTON_COUNT: i32 = 6;

pub(super) struct Toolbar {
    rect: RECT,
    monitor: RECT,
    desktop: RECT,
    font: HFONT,
    dpi: i32,
}

impl Drop for Toolbar {
    fn drop(&mut self) {
        unsafe { DeleteObject(self.font) };
    }
}

impl Toolbar {
    pub fn new(mut cursor: POINT, desktop: RECT) -> Result<Self, String> {
        cursor.x += desktop.left;
        cursor.y += desktop.top;
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut dpi = 0;
        let mut vertical = 0;
        unsafe {
            let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
            if GetMonitorInfoW(monitor, &mut info) == 0
                || GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut vertical) < 0
            {
                return Err(last_error("读取显示器信息"));
            }
            OffsetRect(&mut info.rcMonitor, -desktop.left, -desktop.top);
        }
        let monitor = info.rcMonitor;
        let dpi = (dpi as i32).min((monitor.right - monitor.left - 20) * 96 / (94 * BUTTON_COUNT));
        let width = (94 * dpi / 96) * BUTTON_COUNT;
        let left = (monitor.left + monitor.right - width) / 2;
        let top = monitor.top + 14 * dpi / 96;
        let rect = RECT {
            left,
            top,
            right: left + width,
            bottom: top + 44 * dpi / 96,
        };
        let font = unsafe {
            CreateFontW(
                -15 * dpi / 96,
                0,
                0,
                0,
                FW_MEDIUM as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                w!("Microsoft YaHei UI"),
            )
        };
        if font.is_null() {
            return Err(last_error("创建取景工具栏字体"));
        }
        Ok(Self {
            rect,
            monitor,
            desktop,
            font,
            dpi,
        })
    }

    pub fn hit(&self, cursor: POINT) -> Option<usize> {
        contains(&self.rect, cursor).then(|| {
            ((cursor.x - self.rect.left) * BUTTON_COUNT / (self.rect.right - self.rect.left))
                as usize
        })
    }

    pub fn relocate(&mut self) {
        let offset = self.monitor.top + self.monitor.bottom - self.rect.top - self.rect.bottom;
        self.rect.top += offset;
        self.rect.bottom += offset;
    }

    pub fn draw(&self, dc: HDC, mode: Mode, hover: Option<usize>) {
        let position = if self.rect.top < (self.monitor.top + self.monitor.bottom) / 2 {
            "Tab  下移"
        } else {
            "Tab  上移"
        };
        let buttons = [
            "1  矩形",
            "2  任意形状",
            "3  窗口",
            "4  全屏",
            position,
            "Esc  取消",
        ];
        unsafe {
            let previous = SelectObject(dc, self.font);
            let mut rect = self.rect;
            let width = (rect.right - rect.left) / BUTTON_COUNT;
            let padding = 5 * self.dpi / 96;
            InflateRect(&mut rect, padding, padding);
            label(dc, rect, "", WHITE, DARK, 10 * self.dpi / 96);
            for (i, text) in buttons.iter().enumerate() {
                let left = self.rect.left + i as i32 * width;
                let mut button = RECT {
                    left,
                    right: left + width,
                    ..self.rect
                };
                let over = Some(i) == hover;
                let space = if over { 1 } else { 3 };
                InflateRect(&mut button, -space, -space);
                let (bg, fg) = if MODES.get(i) == Some(&mode) {
                    (BLUE, WHITE)
                } else if over {
                    (0xfff0dd, BLUE)
                } else {
                    (WHITE, DARK)
                };
                label(dc, button, text, bg, fg, 8 * self.dpi / 96);
            }
            SelectObject(dc, previous);
        }
    }

    pub fn dimensions(&self, dc: HDC, point: POINT, area: RECT) {
        let width = area.right - area.left;
        let height = area.bottom - area.top;
        let text = format!("{width} × {height} px");
        let w = 152 * self.dpi / 96;
        let h = 34 * self.dpi / 96;
        let edge = if contains(&self.monitor, point) {
            self.monitor
        } else {
            // The virtual desktop can contain gaps between monitors.
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let global = POINT {
                x: point.x + self.desktop.left,
                y: point.y + self.desktop.top,
            };
            unsafe {
                let monitor = MonitorFromPoint(global, MONITOR_DEFAULTTONEAREST);
                if GetMonitorInfoW(monitor, &mut info) == 0 {
                    return;
                }
                OffsetRect(&mut info.rcMonitor, -self.desktop.left, -self.desktop.top);
            }
            info.rcMonitor
        };
        let left = if point.x + 16 + w < edge.right {
            point.x + 16
        } else {
            point.x - 16 - w
        };
        let top = if point.y + 22 + h < edge.bottom {
            point.y + 22
        } else {
            point.y - 16 - h
        };
        let rect = RECT {
            left,
            top,
            right: left + w,
            bottom: top + h,
        };
        unsafe {
            let previous = SelectObject(dc, self.font);
            label(dc, rect, &text, DARK, WHITE, 8 * self.dpi / 96);
            SelectObject(dc, previous);
        }
    }
}

fn label(dc: HDC, mut rect: RECT, text: &str, bg: COLORREF, fg: COLORREF, radius: i32) {
    unsafe {
        SelectObject(dc, GetStockObject(DC_PEN));
        SelectObject(dc, GetStockObject(DC_BRUSH));
        SetDCPenColor(dc, bg);
        SetDCBrushColor(dc, bg);
        RoundRect(
            dc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            radius,
            radius,
        );
        if !text.is_empty() {
            let utf16: Vec<_> = text.encode_utf16().collect();
            SetTextColor(dc, fg);
            SetBkMode(dc, TRANSPARENT as i32);
            DrawTextW(
                dc,
                utf16.as_ptr(),
                utf16.len() as i32,
                &mut rect,
                DT_CENTER | DT_SINGLELINE | DT_VCENTER,
            );
        }
    }
}
