use std::{
    ptr::null_mut,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
};

use windows_sys::Win32::{
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_CONTROL, VK_LWIN,
            VK_MENU, VK_RWIN, VK_S, VK_SHIFT,
        },
        WindowsAndMessaging::{
            CallNextHookEx, GetMessageW, HHOOK, KBDLLHOOKSTRUCT, MSG, PM_NOREMOVE, PeekMessageW,
            PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_APP,
            WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYUP,
        },
    },
};

/// Posted to the worker thread whenever a command is queued on the channel.
const WAKE: u32 = WM_APP + 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    modifiers: u32,
    key: u32,
}

impl Shortcut {
    pub fn is_shell_snip(text: &str) -> bool {
        Self::parse(text) == Ok(SHELL_SNIP)
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let mut modifiers = 0;
        let mut key = None;
        for part in text.split('+').map(|s| s.trim().to_ascii_uppercase()) {
            let modifier = match part.as_str() {
                "CTRL" | "CONTROL" => Some(2),
                "SHIFT" => Some(4),
                "ALT" => Some(1),
                "WIN" | "SUPER" => Some(8),
                _ => None,
            };
            if let Some(modifier) = modifier {
                if modifiers & modifier != 0 {
                    return Err("修饰键不可重复".into());
                }
                modifiers |= modifier;
                continue;
            }
            let value = if part.len() == 1 && part.as_bytes()[0].is_ascii_alphanumeric() {
                u32::from(part.as_bytes()[0])
            } else if part == "PRINTSCREEN" || part == "PRTSC" {
                0x2C
            } else if let Some(number) = part.strip_prefix('F') {
                let number: u32 = number.parse().map_err(|_| "功能键需为 F1～F24")?;
                if !(1..=24).contains(&number) {
                    return Err("功能键需为 F1～F24".into());
                }
                0x70 + number - 1
            } else {
                return Err("格式示例：Ctrl+Shift+S、Alt+F9、Ctrl+PrintScreen".into());
            };
            if key.replace(value).is_some() {
                return Err("请指定一个主键（A～Z、0～9、F1～F24 或 PrintScreen）".into());
            }
        }
        if modifiers == 0 && key != Some(0x2c) {
            return Err("请加入 Ctrl、Shift、Alt 或 Win 至少一个修饰键".into());
        }
        Ok(Self {
            modifiers,
            key: key.ok_or("快捷键缺少主键")?,
        })
    }
}

struct Command {
    shortcut: Shortcut,
    reply: Sender<Result<(), String>>,
}

pub struct HotkeyService {
    commands: Sender<Command>,
    thread_id: u32,
    pub events: Receiver<bool>,
    worker: Option<JoinHandle<()>>,
}

impl HotkeyService {
    pub fn new(ctx: eframe::egui::Context, window: usize, hidden_in_tray: Arc<AtomicBool>) -> Self {
        let (commands, receiver) = mpsc::channel::<Command>();
        let (events_tx, events) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            // SAFETY: MSG is a plain output struct. PeekMessageW forces this thread's
            // message queue to exist before its id is published for PostThreadMessageW.
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                PeekMessageW(&raw mut message, null_mut(), WM_APP, WM_APP, PM_NOREMOVE);
                let _ = ready_tx.send(GetCurrentThreadId());
            }
            let mut active: Option<Binding> = None;
            // RegisterHotKey and its Win32 message queue must live on the same thread.
            // GetMessageW blocks, so the worker never wakes while the app is idle.
            loop {
                // SAFETY: MSG is a plain Win32 output struct; only this thread's queue is read.
                let message = unsafe {
                    let mut message: MSG = std::mem::zeroed();
                    if GetMessageW(&raw mut message, null_mut(), 0, 0) <= 0 {
                        break; // WM_QUIT from Drop, or an invalid queue.
                    }
                    message
                };
                match message.message {
                    WAKE => {
                        while let Ok(Command { shortcut, reply }) = receiver.try_recv() {
                            let _ = reply.send(register(&mut active, shortcut));
                        }
                    }
                    WM_HOTKEY
                        if active
                            .as_ref()
                            .is_some_and(|b| message.wParam == b.id as usize) =>
                    {
                        if crate::capture::cancel_active() {
                            continue;
                        }
                        let in_tray = hidden_in_tray.swap(false, Ordering::AcqRel);
                        let _ = events_tx.send(in_tray);
                        if in_tray {
                            crate::platform::show_window_without_activation(window);
                        } else {
                            crate::platform::wake_minimized_window(window);
                        }
                        ctx.request_repaint();
                    }
                    _ => {}
                }
            }
        });
        Self {
            commands,
            thread_id: ready_rx.recv().expect("hotkey worker startup"),
            events,
            worker: Some(worker),
        }
    }

    pub fn register(&self, text: &str) -> Result<(), String> {
        let shortcut = Shortcut::parse(text)?;
        let (reply, result) = mpsc::channel();
        self.commands
            .send(Command { shortcut, reply })
            .map_err(|_| "快捷键服务已停止".to_string())?;
        // SAFETY: posts a payload-free message to our own worker thread.
        if unsafe { PostThreadMessageW(self.thread_id, WAKE, 0, 0) } == 0 {
            return Err("快捷键服务已停止".into());
        }
        result
            .recv()
            .map_err(|_| "快捷键服务没有响应".to_string())?
    }
}

// The shell reserves Win+Shift+S. Only the explicit opt-in for this exact chord
// uses a thread-owned hook. Other shortcuts always use RegisterHotKey.
const SHELL_SNIP: Shortcut = Shortcut {
    modifiers: 12,
    key: VK_S as u32,
};
const SHELL_ID: i32 = 3;
thread_local! { static HELD: std::cell::Cell<bool> = const {std::cell::Cell::new(false)}; }

unsafe extern "system" fn shell_chord(code: i32, message: usize, data: isize) -> isize {
    unsafe {
        if code == 0 && (*(data as *const KBDLLHOOKSTRUCT)).vkCode == VK_S as u32 {
            if matches!(message as u32, WM_KEYUP | WM_SYSKEYUP) && HELD.replace(false) {
                return 1;
            }
            if message == WM_KEYDOWN as usize {
                if HELD.get() {
                    return 1;
                }
                let down = |key: u16| GetAsyncKeyState(key as i32) < 0;
                if (down(VK_LWIN) || down(VK_RWIN))
                    && down(VK_SHIFT)
                    && !down(VK_CONTROL)
                    && !down(VK_MENU)
                    && PostThreadMessageW(GetCurrentThreadId(), WM_HOTKEY, SHELL_ID as usize, 0)
                        != 0
                {
                    HELD.set(true);
                    return 1;
                }
            }
        }
        CallNextHookEx(null_mut(), code, message, data)
    }
}
struct Binding {
    shortcut: Shortcut,
    id: i32,
    hook: HHOOK,
}

impl Drop for Binding {
    fn drop(&mut self) {
        unsafe {
            if self.hook.is_null() {
                UnregisterHotKey(null_mut(), self.id);
            } else {
                UnhookWindowsHookEx(self.hook);
                HELD.set(false);
            }
        }
    }
}

/// The previous binding remains active until the new one succeeds.
fn register(active: &mut Option<Binding>, shortcut: Shortcut) -> Result<(), String> {
    if active.as_ref().is_some_and(|b| b.shortcut == shortcut) {
        return Ok(());
    }
    let binding = if shortcut == SHELL_SNIP {
        let hook = unsafe {
            SetWindowsHookExW(
                WH_KEYBOARD_LL,
                Some(shell_chord),
                windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()),
                0,
            )
        };
        if hook.is_null() {
            return Err(format!(
                "无法接管 Win+Shift+S，{}",
                std::io::Error::last_os_error()
            ));
        }
        Binding {
            shortcut,
            id: SHELL_ID,
            hook,
        }
    } else {
        let id = if active.as_ref().is_some_and(|b| b.id == 1) {
            2
        } else {
            1
        };
        if unsafe {
            RegisterHotKey(
                null_mut(),
                id,
                shortcut.modifiers | MOD_NOREPEAT,
                shortcut.key,
            )
        } == 0
        {
            return Err(format!(
                "无法注册快捷键，可能已被其他程序使用。{}",
                std::io::Error::last_os_error()
            ));
        }
        Binding {
            shortcut,
            id,
            hook: null_mut(),
        }
    };
    *active = Some(binding);
    Ok(())
}

impl Drop for HotkeyService {
    fn drop(&mut self) {
        // SAFETY: WM_QUIT ends the worker's GetMessageW loop. If posting fails the
        // worker has already exited (or never started), so joining cannot block.
        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_user_shortcut_and_aliases() {
        assert_eq!(Shortcut::parse("Win+Shift+S").unwrap(), SHELL_SNIP);
        assert_eq!(Shortcut::parse("PrtSc").unwrap().key, 44);
        assert_eq!(
            Shortcut::parse("Ctrl + Shift + S").unwrap(),
            Shortcut {
                modifiers: 6,
                key: 0x53
            }
        );
        assert_eq!(
            Shortcut::parse(" alt + f24 ").unwrap(),
            Shortcut {
                modifiers: 1,
                key: 0x87
            }
        );
        assert_eq!(
            Shortcut::parse("Control+PrtSc"),
            Shortcut::parse("Ctrl+PrintScreen")
        );
    }

    #[test]
    fn rejects_ambiguous_or_unmodified_shortcuts() {
        for text in [
            "S",
            "Ctrl",
            "Ctrl++S",
            "Ctrl+Ctrl+S",
            "Ctrl+S+A",
            "Alt+F0",
            "Alt+F25",
        ] {
            assert!(Shortcut::parse(text).is_err(), "accepted {text}");
        }
    }

    #[test]
    fn blocking_worker_publishes_its_queue_and_stops_on_drop() {
        // Registration itself is covered by the ignored desktop test below.
        let service = HotkeyService::new(eframe::egui::Context::default(), 0, Arc::default());
        assert_ne!(service.thread_id, 0);
        drop(service); // must post WM_QUIT and join without hanging
    }

    #[test]
    #[ignore = "checks Win+Shift+S registration and tray dispatch without sending keystrokes"]
    fn switching_bindings_restores_the_saved_key_and_routes_tray_capture() {
        let hidden = Arc::new(AtomicBool::new(true));
        let service = HotkeyService::new(eframe::egui::Context::default(), 0, hidden);
        let other = HotkeyService::new(eframe::egui::Context::default(), 0, Arc::default());
        let custom = "Ctrl+Alt+Shift+F22";
        service.register(custom).unwrap();
        service.register("Win+Shift+S").unwrap();
        other.register(custom).unwrap();
        assert!(service.register(custom).is_err());
        // Only the service's own queue receives a signal. No global key injection.
        let trigger = || unsafe {
            assert_ne!(
                PostThreadMessageW(service.thread_id, WM_HOTKEY, SHELL_ID as usize, 0),
                0
            );
        };
        trigger();
        assert!(
            service
                .events
                .recv_timeout(std::time::Duration::from_secs(1))
                .unwrap()
        );
        crate::capture::begin();
        trigger();
        trigger();
        service.register("Win+Shift+S").unwrap();
        let cancelled = crate::capture::cancelled();
        crate::capture::end();
        assert!(cancelled && service.events.try_recv().is_err());
        drop(other);
        service.register(custom).unwrap();
        trigger();
        service.register(custom).unwrap(); // Wait for the preceding message to be handled.
        assert!(service.events.try_recv().is_err());
    }

    #[test]
    #[ignore = "temporarily registers Ctrl+Alt+Shift+F23/F24 on the Windows desktop"]
    fn registration_conflict_keeps_old_shortcut_and_releases_on_drop() {
        let first = HotkeyService::new(eframe::egui::Context::default(), 0, Arc::default());
        let second = HotkeyService::new(eframe::egui::Context::default(), 0, Arc::default());
        let third = HotkeyService::new(eframe::egui::Context::default(), 0, Arc::default());
        first.register("Ctrl+Alt+Shift+F23").unwrap();
        second.register("Ctrl+Alt+Shift+F24").unwrap();
        assert!(second.register("Ctrl+Alt+Shift+F23").is_err());
        assert!(third.register("Ctrl+Alt+Shift+F24").is_err());
        drop(first);
        second.register("Ctrl+Alt+Shift+F23").unwrap();
        third.register("Ctrl+Alt+Shift+F24").unwrap();
    }
}
