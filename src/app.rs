use crate::{
    Start, TITLE, capture,
    hotkey::{HotkeyService, Shortcut},
    output,
    paint::Document,
    platform,
    settings::Settings,
    source,
    tray::{TrayEvent, TrayService},
    ui,
};
use eframe::egui::{Context, ViewportCommand};
use image::RgbaImage;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    borrow::Cow,
    path::PathBuf,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::SYSTEMTIME,
    Graphics::Dwm::DwmFlush,
    System::SystemInformation::GetLocalTime,
    UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE},
};

pub enum Action {
    New,
    Open,
    Load(PathBuf),
    Paste,
    Copy,
    Save,
    Print,
    Share,
    Mail(bool),
    OpenWith(bool),
    Close,
    Quit,
    Resolve(Decision),
}

pub enum Decision {
    Save,
    Discard,
    Cancel,
}

enum Pending {
    Quit,
    Open(RgbaImage, Option<PathBuf>),
    Snip(RgbaImage, Option<String>, bool),
}

type CaptureResult = Result<Option<(RgbaImage, Option<String>)>, String>;

pub struct App {
    pub prefs: Settings,
    pub doc: Option<Document>,
    pub status: String,
    pub shortcut_ready: bool,
    pub child: bool,
    pub draft: Option<Settings>,
    pub help: bool,
    pub action: Option<Action>,
    pub dirty: bool,
    hwnd: usize,
    file: Option<PathBuf>,
    saved: Option<u64>,
    url: Option<String>,
    seen: u64,
    copy_at: Option<Instant>,
    hotkey: Option<HotkeyService>,
    tray: Option<TrayService>,
    hidden: Arc<AtomicBool>,
    capturing: Option<Receiver<CaptureResult>>,
    pending: Option<Pending>,
    closing: bool,
    quick: bool,
    start: Option<Start>,
    persisted: Settings,
    title: String,
}

fn copy_image(img: &RgbaImage) -> Result<(), String> {
    arboard::Clipboard::new()
        .and_then(|mut clipboard| {
            clipboard.set_image(arboard::ImageData {
                width: img.width() as usize,
                height: img.height() as usize,
                bytes: Cow::Borrowed(img.as_raw()),
            })
        })
        .map_err(|e| format!("无法复制到剪贴板\n{e}"))
}

fn capture_after_delay(prefs: &Settings) -> CaptureResult {
    let wait = Duration::from_secs(prefs.delay.into()).max(Duration::from_millis(165));
    let began = Instant::now();
    while began.elapsed() < wait {
        if capture::cancelled() || unsafe { GetAsyncKeyState(VK_ESCAPE as i32) } < 0 {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    unsafe { DwmFlush() };
    let shot = capture::snip_with_source(
        prefs.mode,
        prefs.dim,
        prefs.border.then_some((prefs.ink, prefs.border_width)),
        prefs.ink,
    )?;
    Ok(shot.map(|(img, hwnd)| {
        let url = if prefs.url {
            source::page_url(hwnd)
        } else {
            None
        };
        (img, url)
    }))
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        start: Start,
        child: bool,
    ) -> Result<Self, Box<dyn std::error::Error + Sync + Send>> {
        let ctx = &cc.egui_ctx;
        ui::style(ctx)?;
        let RawWindowHandle::Win32(handle) = cc.window_handle()?.as_raw() else {
            return Err("需要 Windows 窗口".into());
        };
        let hwnd = handle.hwnd.get() as usize;
        let prefs = Settings::read()?;
        let hidden = Arc::new(AtomicBool::new(false));
        let hotkey = (!child).then(|| HotkeyService::new(ctx.clone(), hwnd, hidden.clone()));
        let mut status = String::new();
        let mut shortcut_ready = false;
        if let Some(service) = &hotkey {
            match service.register(prefs.active_hotkey()) {
                Ok(()) => shortcut_ready = true,
                Err(_) => {
                    status = format!("{} 不可用，请在设置中更换快捷键", prefs.active_hotkey())
                }
            }
        }
        let tray = if child {
            None
        } else {
            match TrayService::new(ctx.clone(), hwnd, hidden.clone()) {
                Ok(tray) => Some(tray),
                Err(e) => {
                    status = e;
                    None
                }
            }
        };
        Ok(Self {
            title: TITLE.into(),
            persisted: prefs.clone(),
            prefs,
            doc: None,
            status,
            shortcut_ready,
            child,
            draft: None,
            help: false,
            action: None,
            dirty: false,
            hwnd,
            file: None,
            saved: None,
            url: None,
            seen: 0,
            copy_at: None,
            hotkey,
            tray,
            hidden,
            capturing: None,
            pending: None,
            closing: false,
            quick: false,
            start: Some(start),
        })
    }

    pub fn configure(&mut self, mut draft: Settings) -> Result<(), String> {
        draft.hotkey = draft.hotkey.trim().to_owned();
        if draft.use_win_shift_s || Shortcut::is_shell_snip(&draft.hotkey) {
            draft.use_win_shift_s = true;
            draft.hotkey.clone_from(&self.prefs.hotkey);
        }
        if let Some(keys) = &self.hotkey {
            keys.register(draft.active_hotkey())?;
            self.shortcut_ready = true;
        }
        self.prefs = draft;
        if !self.prefs.copy_edits {
            self.copy_at = None;
        }
        self.draft = None;
        self.status = "设置已更新".into();
        Ok(())
    }

    fn capture(&mut self, ctx: &Context) {
        self.copy_at = None;
        let (tx, rx) = mpsc::channel();
        self.capturing = Some(rx);
        let prefs = self.prefs.clone();
        let hwnd = self.hwnd;
        let ctx = ctx.clone();
        ctx.memory_mut(|m| m.close_popup());
        let quick = self.quick;
        capture::begin();
        platform::hide_window(hwnd);
        std::thread::spawn(move || {
            // The window must be restored even if the capture worker panics.
            let result = std::panic::catch_unwind(|| capture_after_delay(&prefs))
                .map_err(|_| "截图线程异常终止".to_owned())
                .and_then(|result| result);
            let _ = tx.send(result);
            if quick {
                platform::show_window_without_activation(hwnd);
            } else {
                platform::restore_window(hwnd, true);
            }
            ctx.request_repaint();
        });
    }

    fn load(&mut self, img: RgbaImage, file: Option<PathBuf>, url: Option<String>) {
        self.url = url;
        self.saved = file.as_ref().map(|_| 0);
        self.file = file;
        self.seen = 0;
        self.copy_at = None;
        self.doc = Some(Document::new(img));
        self.status.clear();
    }

    fn update_title(&mut self, ctx: &Context) {
        if let Some(doc) = &self.doc {
            self.dirty = self.saved != Some(doc.revision());
            let file = self
                .file
                .as_ref()
                .and_then(|p| p.file_name())
                .map_or(Cow::Borrowed("截图"), |n| n.to_string_lossy());
            let star = if self.dirty { "*" } else { "" };
            let prompt = if self.confirming() {
                "等待确认 · "
            } else {
                ""
            };
            let title = format!("{prompt}{star}{file}  -  {TITLE}");
            if title != self.title {
                self.title = title.clone();
                ctx.send_viewport_cmd(ViewportCommand::Title(title));
            }
        }
    }

    fn save(&mut self, frame: &eframe::Frame) -> Result<bool, String> {
        let Some(doc) = &self.doc else {
            return Ok(false);
        };
        let mut now = SYSTEMTIME::default();
        unsafe { GetLocalTime(&mut now) };
        let name = format!(
            "截图 {:04}-{:02}-{:02} {:02}{:02}{:02}",
            now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
        );
        let mut dialog = rfd::FileDialog::new()
            .set_parent(frame)
            .set_title("另存为")
            .set_file_name(name)
            .add_filter("PNG 图像", &["png"])
            .add_filter("JPEG 图像", &["jpg", "jpeg"])
            .add_filter("GIF 图像", &["gif"])
            .add_filter("BMP 位图", &["bmp"])
            .add_filter("单个文件网页", &["mht", "mhtml"]);
        if let Some(dir) = self.file.as_ref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.save_file() else {
            return Ok(false);
        };
        let img = doc.render();
        if let Some(url) = self.url.as_deref().filter(|_| self.prefs.url) {
            output::save_with_url(&img, &path, url)?;
        } else {
            output::save(&img, &path)?;
        }
        self.saved = Some(doc.revision());
        self.status = "已保存".into();
        self.file = Some(path);
        Ok(true)
    }

    pub fn confirming(&self) -> bool {
        self.pending.is_some()
    }

    fn propose(&mut self, ctx: &Context, change: Pending) -> Result<(), String> {
        // The editor may still be hidden after a tray capture. Never open a
        // blocking native save prompt owned by that hidden window.
        if self.prefs.prompt && self.dirty {
            self.pending = Some(change);
            self.help = false;
            self.draft = None;
            ctx.memory_mut(|m| m.close_popup());
            platform::restore_window(self.hwnd, true);
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            ctx.request_repaint();
            return Ok(());
        }
        self.apply(ctx, change)
    }

    fn apply(&mut self, ctx: &Context, change: Pending) -> Result<(), String> {
        match change {
            Pending::Quit => {
                self.closing = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Pending::Open(image, file) => self.load(image, file, None),
            Pending::Snip(image, url, quick) => {
                let copied = self.prefs.auto_copy.then(|| copy_image(&image));
                self.load(image, None, url);
                if let Some(result) = copied {
                    result?;
                    self.status = "已复制到剪贴板".into();
                    if quick && self.tray.as_ref().is_some_and(TrayService::notify) {
                        self.hidden.store(true, Ordering::Release);
                        platform::hide_window(self.hwnd);
                    }
                }
            }
        }
        Ok(())
    }

    fn dispatch(
        &mut self,
        ctx: &Context,
        frame: &eframe::Frame,
        action: Action,
    ) -> Result<(), String> {
        use Action::*;
        let hwnd = self.hwnd as isize;
        match action {
            Resolve(decision) => {
                if matches!(decision, Decision::Save) && !self.save(frame)? {
                    return Ok(());
                }
                if let Some(change) = self.pending.take()
                    && !matches!(decision, Decision::Cancel)
                {
                    self.apply(ctx, change)?;
                }
            }
            _ if self.confirming() => {
                self.quick = false;
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
            Close if self.prefs.tray && self.tray.is_some() => {
                self.draft = None;
                self.help = false;
                ctx.memory_mut(|m| m.close_popup());
                self.hidden.store(true, Ordering::Release);
                platform::hide_window(self.hwnd);
            }
            Close | Quit => self.propose(ctx, Pending::Quit)?,
            New if self.doc.is_some() && self.prefs.multi => {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                Command::new(exe)
                    .args(["--child", "--snip"])
                    .spawn()
                    .map_err(|e| e.to_string())?;
            }
            New => self.capture(ctx),
            Open => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_parent(frame)
                    .add_filter("图像", &["png", "jpg", "jpeg", "bmp", "gif"])
                    .pick_file()
                {
                    self.dispatch(ctx, frame, Load(path))?;
                }
            }
            Load(path) => {
                let img = image::open(&path)
                    .map_err(|e| format!("无法打开图片\n{e}"))?
                    .into_rgba8();
                self.propose(ctx, Pending::Open(img, Some(path)))?;
            }
            Paste => {
                let clip = arboard::Clipboard::new()
                    .and_then(|mut c| c.get_image())
                    .map_err(|e| format!("无法粘贴图片\n{e}"))?;
                let img = RgbaImage::from_raw(
                    clip.width as u32,
                    clip.height as u32,
                    clip.bytes.into_owned(),
                )
                .ok_or("无效的剪贴板图片")?;
                self.propose(ctx, Pending::Open(img, None))?;
            }
            Save => {
                self.save(frame)?;
            }
            other => {
                let Some(doc) = &self.doc else { return Ok(()) };
                let img = doc.render();
                match other {
                    Copy => {
                        copy_image(&img)?;
                        self.copy_at = None;
                        self.status = "已复制到剪贴板".into();
                    }
                    Print => output::print(&img, hwnd)?,
                    Share => output::share(&img, hwnd)?,
                    Mail(attach) => output::mail(&img, hwnd, attach)?,
                    OpenWith(paint) => output::open_with(&img, hwnd, paint)?,
                    _ => unreachable!(),
                }
            }
        }
        Ok(())
    }

    fn events(&mut self, ctx: &Context) -> Result<(), String> {
        // A close request can arrive on the first paint during restoration.
        // Keep it until the worker has finished, including the unsaved check.
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            capture::cancel_active();
            self.action = Some(Action::Close);
        }
        if let Some(rx) = &self.capturing {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                Err(mpsc::TryRecvError::Disconnected) => Err("截图线程已停止".into()),
            };
            self.capturing = None;
            capture::end();
            let quick = std::mem::take(&mut self.quick);
            if !quick {
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
            if let Some((image, url)) = result? {
                self.propose(ctx, Pending::Snip(image, url, quick))?;
            } else {
                self.status = "已取消截图".into();
                if quick {
                    self.hidden.store(true, Ordering::Release);
                    platform::hide_window(self.hwnd);
                }
            }
        }
        // eframe shows the window unconditionally after the first rendered frame.
        if matches!(self.start, Some(Start::Capture)) && ctx.cumulative_pass_nr() == 0 {
            ctx.request_repaint();
            return Ok(());
        }
        if let Some(start) = self.start.take() {
            match start {
                Start::Editor => {}
                Start::Open(path) => self.action = Some(Action::Load(path)),
                Start::Capture => {
                    self.capture(ctx);
                    return Ok(());
                }
            }
        }
        if let Some(tray) = &self.tray {
            while let Ok(event) = tray.events.try_recv() {
                match event {
                    TrayEvent::Open | TrayEvent::Exit => {
                        if self.hidden.swap(false, Ordering::AcqRel) {
                            platform::restore_window(self.hwnd, true);
                        }
                        ctx.send_viewport_cmd(ViewportCommand::Focus);
                        if event == TrayEvent::Exit {
                            self.action = Some(Action::Quit);
                        }
                    }
                    TrayEvent::New => self.action = Some(Action::New),
                    TrayEvent::Error(e) => {
                        self.status = e;
                        self.prefs.tray = false;
                    }
                }
            }
        }
        if let Some(in_tray) = self
            .hotkey
            .as_ref()
            .and_then(|s| s.events.try_iter().last())
        {
            self.quick = in_tray && self.prefs.auto_copy && !self.prefs.multi;
            self.action = Some(Action::New);
        }
        Ok(())
    }

    fn tick(&mut self, ctx: &Context, frame: &eframe::Frame) -> Result<(), String> {
        self.events(ctx)?;
        if self.capturing.is_some() {
            return Ok(());
        }
        self.update_title(ctx);
        ui::draw(self, ctx);
        if !self.child && self.persisted != self.prefs && !ctx.input(|i| i.pointer.any_down()) {
            self.prefs
                .write()
                .map_err(|e| format!("无法写入设置\n{e}"))?;
            self.persisted = self.prefs.clone();
        }
        if let Some(doc) = &self.doc {
            if doc.revision() != self.seen {
                self.status.clear();
                self.seen = doc.revision();
                if self.prefs.copy_edits {
                    self.copy_at = Some(Instant::now() + Duration::from_millis(250));
                }
            }
            if let Some(at) = self.copy_at {
                if at <= Instant::now() {
                    self.copy_at = None;
                    copy_image(&doc.render())?;
                    self.status = "已复制标注".into();
                } else {
                    ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
                }
            }
        }
        self.update_title(ctx);
        if let Some(action) = self.action.take() {
            self.dispatch(ctx, frame, action)?;
            self.update_title(ctx);
            ctx.request_repaint();
        }
        Ok(())
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        if let Err(e) = self.tick(ctx, frame) {
            rfd::MessageDialog::new()
                .set_parent(frame)
                .set_title("帧羽")
                .set_description(e)
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
    }
    fn clear_color(&self, _: &eframe::egui::Visuals) -> [f32; 4] {
        [1.; 4]
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        output::shutdown();
    }
}
#[cfg(test)]
mod clipboard_tests;
