use image::RgbaImage;
use windows_sys::{
    Win32::{
        Foundation::{GlobalFree, HWND},
        Graphics::Gdi::*,
        Storage::Xps::*,
        UI::Controls::Dialogs::*,
    },
    core::w,
};

pub fn print(img: &RgbaImage, hwnd: isize) -> Result<(), String> {
    let mut dialog = PRINTDLGW {
        lStructSize: size_of::<PRINTDLGW>() as u32,
        hwndOwner: hwnd as HWND,
        Flags: PD_RETURNDC | PD_USEDEVMODECOPIESANDCOLLATE | PD_NOPAGENUMS | PD_NOSELECTION,
        nCopies: 1,
        ..Default::default()
    };
    // PrintDlg allocates both global handles and, on acceptance, a printer DC.
    unsafe {
        let result = if PrintDlgW(&mut dialog) == 0 {
            match CommDlgExtendedError() {
                0 => Ok(()), // User cancelled.
                code => Err(format!("无法打开打印对话框（0x{code:X}）")),
            }
        } else {
            print_page(img, dialog.hDC, dialog.Flags & PD_PRINTTOFILE != 0)
        };
        if !dialog.hDC.is_null() {
            DeleteDC(dialog.hDC);
        }
        GlobalFree(dialog.hDevMode);
        GlobalFree(dialog.hDevNames);
        result
    }
}

fn print_page(img: &RgbaImage, dc: HDC, to_file: bool) -> Result<(), String> {
    let width = img.width() as i32;
    let height = img.height() as i32;
    let mut pixels = Vec::with_capacity(img.as_raw().len());
    for p in super::on_white(img).pixels() {
        let [r, g, b] = p.0;
        pixels.extend_from_slice(&[b, g, r, 0]);
    }
    let bitmap = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // Top-down 32-bit DIB, naturally DWORD aligned.
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let doc = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: w!("截图"),
        lpszOutput: if to_file {
            w!("FILE:")
        } else {
            std::ptr::null()
        },
        ..Default::default()
    };
    // dc remains valid until the caller releases it after EndDoc or AbortDoc.
    unsafe {
        let page_w = GetDeviceCaps(dc, HORZRES as i32);
        let page_h = GetDeviceCaps(dc, VERTRES as i32);
        let scale = (page_w as f64 / width as f64).min(page_h as f64 / height as f64);
        let dst_w = (width as f64 * scale).round().max(1.0) as i32;
        let dst_h = (height as f64 * scale).round().max(1.0) as i32;
        if StartDocW(dc, &doc) <= 0 {
            return Err(format!("未能开始打印，{}", std::io::Error::last_os_error()));
        }
        if StartPage(dc) <= 0 {
            AbortDoc(dc);
            return Err("无法创建打印页".into());
        }
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, std::ptr::null_mut());
        let lines = StretchDIBits(
            dc,
            (page_w - dst_w) / 2,
            (page_h - dst_h) / 2,
            dst_w,
            dst_h,
            0,
            0,
            width,
            height,
            pixels.as_ptr().cast(),
            &bitmap,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        if lines <= 0 || EndPage(dc) <= 0 || EndDoc(dc) <= 0 {
            AbortDoc(dc);
            return Err("打印截图失败，请检查打印机".into());
        }
    }
    Ok(())
}
