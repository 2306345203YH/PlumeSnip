use std::{mem::zeroed, ptr::null};
use windows_sys::Win32::{
    Foundation::HWND,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
        WindowsAndMessaging::*,
    },
};
/// A NUL-terminated UTF-16 string for Win32 APIs.
pub fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

/// Registers a window class for this module. Callers cache the atom in a `OnceLock`.
pub fn register_class(name: &str, procedure: WNDPROC, cursor: HCURSOR) -> std::io::Result<u16> {
    let name = wide(name);
    // SAFETY: RegisterClassW copies the class name; every pointer is valid for the call.
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: procedure,
            hInstance: GetModuleHandleW(null()),
            hCursor: cursor,
            lpszClassName: name.as_ptr(),
            ..zeroed()
        };
        match RegisterClassW(&raw const class) {
            0 => Err(std::io::Error::last_os_error()),
            atom => Ok(atom),
        }
    }
}

pub fn enable_dpi_awareness() {
    // SAFETY: called before creating UI and on the capture thread so coordinates use physical pixels.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}
pub fn hide_window(token: usize) {
    // SAFETY: this borrowed handle belongs to the main application window on this thread.
    unsafe { ShowWindow(token as HWND, SW_HIDE) };
}

pub fn restore_window(token: usize, focus: bool) {
    if token == 0 {
        return;
    }
    // SAFETY: ShowWindowAsync queues work on the owning UI thread, even without repaint events.
    unsafe {
        let hwnd = token as HWND;
        let command = if IsIconic(hwnd) != 0 {
            SW_RESTORE
        } else {
            SW_SHOW
        };
        ShowWindowAsync(hwnd, command);
        if focus {
            SetForegroundWindow(hwnd);
        }
    }
}

pub fn wake_minimized_window(token: usize) {
    if token == 0 {
        return;
    }
    // SAFETY: this only wakes our own UI; foreground target was captured before this call.
    unsafe {
        let hwnd = token as HWND;
        if IsIconic(hwnd) != 0 {
            ShowWindowAsync(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

pub fn show_window_without_activation(token: usize) {
    if token == 0 {
        return;
    }
    // SAFETY: the borrowed handle is our main window. Queue a show/restore without
    // stealing focus from the foreground window being captured by a global shortcut.
    unsafe {
        let hwnd = token as HWND;
        let command = if IsIconic(hwnd) != 0 {
            SW_SHOWNOACTIVATE
        } else {
            SW_SHOWNA
        };
        ShowWindowAsync(hwnd, command);
    }
}
