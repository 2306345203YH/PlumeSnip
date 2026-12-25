use super::*;

// Top-down 32-bit DIB. The screen copy and all previews share physical pixels.
pub(super) struct Surface {
    pub dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    pixels: *const [u8; 4],
    width: i32,
    height: i32,
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

impl Surface {
    pub fn new(width: i32, height: i32) -> Result<Self, String> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err(last_error("创建绘图上下文"));
            }
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                let error = last_error("创建屏幕位图");
                DeleteDC(dc);
                return Err(error);
            }
            let previous = SelectObject(dc, bitmap);
            if previous.is_null() {
                let error = last_error("绑定屏幕位图");
                DeleteObject(bitmap);
                DeleteDC(dc);
                return Err(error);
            }
            Ok(Self {
                dc,
                bitmap,
                previous,
                pixels: bits.cast(),
                width,
                height,
            })
        }
    }

    pub fn capture(desktop: RECT) -> Result<Self, String> {
        let surface = Self::new(desktop.right - desktop.left, desktop.bottom - desktop.top)?;
        unsafe {
            DwmFlush();
            let screen = GetDC(null_mut());
            if screen.is_null() {
                return Err(last_error("访问桌面"));
            }
            let copied = BitBlt(
                surface.dc,
                0,
                0,
                surface.width,
                surface.height,
                screen,
                desktop.left,
                desktop.top,
                SRCCOPY | CAPTUREBLT,
            );
            let error = (copied == 0).then(|| last_error("截取桌面"));
            ReleaseDC(null_mut(), screen);
            if let Some(error) = error {
                return Err(error);
            }
        }
        Ok(surface)
    }

    pub fn shaded(&self) -> Result<Self, String> {
        let result = Self::new(self.width, self.height)?;
        unsafe {
            let opacity = BLENDFUNCTION {
                SourceConstantAlpha: 145,
                ..Default::default()
            };
            if PatBlt(result.dc, 0, 0, self.width, self.height, BLACKNESS) == 0
                || AlphaBlend(
                    result.dc,
                    0,
                    0,
                    self.width,
                    self.height,
                    self.dc,
                    0,
                    0,
                    self.width,
                    self.height,
                    opacity,
                ) == 0
            {
                return Err(last_error("绘制遮罩"));
            }
        }
        Ok(result)
    }

    pub fn copy_to(&self, dest: HDC, rect: RECT) -> Result<(), String> {
        let ok = unsafe {
            BitBlt(
                dest,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                self.dc,
                rect.left,
                rect.top,
                SRCCOPY,
            )
        };
        if ok == 0 {
            return Err(last_error("绘制屏幕快照"));
        }
        Ok(())
    }

    // Access DIB memory only after flushing all drawing on this thread.
    fn row(&self, y: i32, x: i32, count: u32) -> &[[u8; 4]] {
        assert!(y >= 0 && y < self.height && x >= 0 && x as u32 + count <= self.width as u32);
        let offset = y as usize * self.width as usize + x as usize;
        unsafe { std::slice::from_raw_parts(self.pixels.add(offset), count as usize) }
    }

    pub fn finish(
        self,
        region: &Region,
        free: bool,
        border: Option<([u8; 3], u8)>,
    ) -> Result<RgbaImage, String> {
        let area = region.bounds;
        let width = area.right - area.left;
        let height = area.bottom - area.top;
        if let Some((color, thickness)) = border {
            region.outline(self.dc, color, i32::from(thickness))?;
        }
        let mask = if free {
            let mask = Self::new(width, height)?;
            unsafe {
                if PatBlt(mask.dc, 0, 0, width, height, BLACKNESS) == 0
                    || SetViewportOrgEx(mask.dc, -area.left, -area.top, null_mut()) == 0
                    || FillRgn(mask.dc, region.handle, GetStockObject(WHITE_BRUSH)) == 0
                {
                    return Err(last_error("生成任意形状选区"));
                }
            }
            Some(mask)
        } else {
            None
        };
        if unsafe { GdiFlush() } == 0 {
            return Err(last_error("读取屏幕像素"));
        }
        let mut output = RgbaImage::new(width as u32, height as u32);
        for (y, pixels) in output.rows_mut().enumerate() {
            let row = self.row(y as i32 + area.top, area.left, width as u32);
            let alpha = mask.as_ref().map(|m| m.row(y as i32, 0, width as u32));
            for (x, (pixel, bgra)) in pixels.zip(row).enumerate() {
                if alpha.is_none_or(|a| a[x][0] != 0) {
                    *pixel = image::Rgba([bgra[2], bgra[1], bgra[0], 255]);
                }
            }
        }
        Ok(output)
    }
}
