#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod capture;
mod hotkey;
mod icons;
mod output;
mod paint;
mod platform;
mod settings;
mod source;
mod tray;
mod ui;

use eframe::egui;
use std::path::PathBuf;

const TITLE: &str = "帧羽 · 截图与标注";

enum Start {
    Editor,
    Capture,
    Open(PathBuf),
}

fn main() {
    platform::enable_dpi_awareness();
    let mut args = std::env::args_os().skip(1).peekable();
    let child = args.next_if(|arg| arg == "--child").is_some();
    let start = match args.next() {
        Some(arg) if arg == "--snip" => Start::Capture,
        Some(path) => Start::Open(path.into()),
        None if !child && tray::reopen() => return,
        None => Start::Editor,
    };
    let options = eframe::NativeOptions {
        centered: true,
        viewport: egui::ViewportBuilder::default()
            .with_visible(!matches!(start, Start::Capture))
            .with_inner_size([884., 540.])
            .with_min_inner_size([680., 380.])
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/app.png"))
                    .expect("app icon"),
            ),
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, start, child)?))),
    ) {
        rfd::MessageDialog::new()
            .set_title("无法启动帧羽")
            .set_description(e.to_string())
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}
