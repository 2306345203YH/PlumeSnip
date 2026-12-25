use crate::{
    app::{Action, App, Decision},
    capture::Mode,
    icons::*,
    paint::{Document, Guide, Tool},
    settings::Settings,
};
use eframe::egui::{self, *};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
};

const BLUE: Color32 = Color32::from_rgb(23, 103, 221);
const PALE: Color32 = Color32::from_rgb(230, 240, 255);
const TEXT: Color32 = Color32::from_rgb(23, 35, 55);
const SUB: Color32 = Color32::from_rgb(84, 101, 126);
const LINE: Color32 = Color32::from_rgb(218, 226, 237);
const BG: Color32 = Color32::from_rgb(246, 248, 252);
const WHITE: Color32 = Color32::WHITE;

pub fn style(ctx: &Context) -> std::io::Result<()> {
    let mut fonts = FontDefinitions::default();
    let fonts_dir = std::path::PathBuf::from(
        std::env::var_os("WINDIR").ok_or_else(|| std::io::Error::other("找不到字体目录"))?,
    )
    .join("Fonts");
    for (name, file) in [("yahei", "msyh.ttc"), ("bold", "msyhbd.ttc")] {
        let data = std::fs::read(fonts_dir.join(file))?;
        fonts
            .font_data
            .insert(name.into(), FontData::from_owned(data));
    }
    fonts.font_data.insert(
        "lucide".into(),
        FontData::from_static(include_bytes!("../assets/lucide.ttf")),
    );
    for list in fonts.families.values_mut() {
        list.insert(0, "yahei".into());
    }
    for name in ["bold", "lucide"] {
        fonts
            .families
            .insert(FontFamily::Name(name.into()), vec![name.into()]);
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(Theme::Light);
    let mut animate = 0i32;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animate).cast(), 0) };
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.style_mut(|s| {
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(14.));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(14.));
        s.spacing.item_spacing = vec2(6., 6.);
        s.spacing.button_padding = vec2(9., 5.);
        s.spacing.interact_size.y = 28.;
        s.animation_time = if animate != 0 { 0.135 } else { 0. };
        s.visuals.override_text_color = Some(TEXT);
        s.visuals.window_fill = WHITE;
        s.visuals.panel_fill = WHITE;
        s.visuals.window_rounding = 10_f32.into();
        s.visuals.window_stroke = Stroke::new(1_f32, LINE);
        s.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, LINE);
        s.visuals.hyperlink_color = BLUE;
        s.visuals.selection.bg_fill = Color32::from_rgb(184, 217, 255);
        s.visuals.selection.stroke = Stroke::new(1_f32, BLUE);
    });
    Ok(())
}

fn sym(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("lucide".into()))
}
fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

#[derive(Clone, Copy, PartialEq)]
enum Face {
    Plain,
    Selected,
    Primary,
    Disabled,
    Outline,
}
fn face(on: bool) -> Face {
    if on { Face::Selected } else { Face::Plain }
}
fn enabled(on: bool) -> Face {
    if on { Face::Plain } else { Face::Disabled }
}

fn button(ui: &mut Ui, icon: &str, text: &str, tip: &str, face: Face) -> Response {
    let arrow = text.ends_with('▾');
    let label = text.trim_end_matches('▾');
    let font = FontId::proportional(14.);
    let width = ui.fonts(|f| f.layout_no_wrap(label.into(), font.clone(), TEXT).size().x);
    let w = if label.is_empty() {
        36.
    } else {
        width + 24. + if icon.is_empty() { 0. } else { 25. } + if arrow { 21. } else { 0. }
    };
    let (rect, r) = ui.allocate_exact_size(
        vec2(w, 36.),
        if face == Face::Disabled {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, face != Face::Disabled, tip));
    let hover = ui
        .ctx()
        .animate_bool(r.id.with("h"), r.hovered() && face != Face::Disabled);
    let down = ui
        .ctx()
        .animate_bool(r.id.with("p"), r.is_pointer_button_down_on());
    let scale = 1. + 0.032 * hover - 0.078 * down;
    let bg = Rect::from_center_size(rect.center(), rect.size() * scale);
    let p = ui.painter();
    let fg = match face {
        Face::Primary => {
            p.rect_filled(bg, 7., BLUE);
            WHITE
        }
        Face::Selected => {
            p.rect_filled(bg, 7., PALE);
            BLUE
        }
        Face::Disabled => Color32::from_rgb(174, 184, 196),
        Face::Outline => {
            p.rect(bg, 7., WHITE, Stroke::new(1_f32, LINE));
            TEXT
        }
        Face::Plain => TEXT,
    };
    p.rect_filled(
        bg,
        7.,
        Color32::from_black_alpha((hover * 11. + down * 14.) as u8),
    );
    if r.has_focus() {
        p.rect_stroke(bg.expand(1.), 7., (1., BLUE));
    }
    let y = rect.center().y;
    if !icon.is_empty() {
        let x = if label.is_empty() {
            rect.center().x
        } else {
            rect.left() + 20.
        };
        p.text(
            pos2(x, y),
            Align2::CENTER_CENTER,
            icon,
            sym(18. * scale),
            fg,
        );
    }
    if !label.is_empty() {
        p.text(
            pos2(
                if icon.is_empty() {
                    rect.left() + 12.
                } else {
                    rect.left() + 37.
                },
                y,
            ),
            Align2::LEFT_CENTER,
            label,
            font,
            fg,
        );
    }
    if arrow {
        p.text(
            pos2(rect.right() - 16., y),
            Align2::CENTER_CENTER,
            CHEVRON_DOWN,
            sym(14.),
            fg,
        );
    }
    if face == Face::Disabled {
        r.on_hover_text(tip)
    } else {
        r.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(tip)
    }
}
fn separator(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(9., 24.), Sense::hover());
    ui.painter().vline(r.center().x, r.y_range(), (1., LINE));
}
fn popup(ui: &mut Ui, key: &str, r: &Response, content: impl FnOnce(&mut Ui)) {
    let id = Id::new(key);
    if r.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    egui::popup_below_widget(ui, id, r, PopupCloseBehavior::CloseOnClick, |ui| {
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            content(ui)
        });
    });
}

fn mode_label(mode: Mode) -> (&'static str, &'static str) {
    match mode {
        Mode::Rect => (SQUARE_DASHED, "矩形截图"),
        Mode::Free => (LASSO, "任意形状截图"),
        Mode::Window => (APP_WINDOW, "窗口截图"),
        Mode::Full => (MONITOR, "全屏截图"),
    }
}
const MODES: [Mode; 4] = [Mode::Rect, Mode::Free, Mode::Window, Mode::Full];
const DELAYS: [u8; 7] = [0, 1, 2, 3, 4, 5, 10];

fn delay_label(d: u8) -> String {
    if d == 0 {
        "无延迟".to_string()
    } else {
        format!("{d} 秒")
    }
}

fn toolbar(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.x = 4.;
    if button(ui, PLUS, "新建", "新建截图  Ctrl+N", Face::Primary).clicked() {
        app.action = Some(Action::New);
    }
    ui.add_space(3.);
    let (icon, label) = mode_label(app.prefs.mode);
    let r = button(
        ui,
        icon,
        &format!("{label}▾"),
        "截图模式  Alt+M",
        Face::Plain,
    );
    popup(ui, "modes", &r, |ui| {
        for mode in MODES {
            let (i, label) = mode_label(mode);
            if button(ui, i, label, label, face(mode == app.prefs.mode)).clicked() {
                app.prefs.mode = mode;
            }
        }
    });
    let delay = app.prefs.delay;
    let r = button(
        ui,
        if delay == 0 { TIMER_OFF } else { TIMER },
        &format!("{}▾", delay_label(delay)),
        "截图延迟  Alt+D",
        face(delay != 0),
    );
    popup(ui, "delays", &r, |ui| {
        for d in DELAYS {
            if button(
                ui,
                if d == 0 { TIMER_OFF } else { TIMER },
                &delay_label(d),
                "选择延迟时间",
                face(delay == d),
            )
            .clicked()
            {
                app.prefs.delay = d;
            }
        }
    });
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let r = button(ui, ELLIPSIS, "", "更多操作", Face::Plain);
        popup(ui, "more", &r, |ui| {
            let has = app.doc.is_some();
            for (icon, label, action, allow) in [
                (FOLDER_OPEN, "打开文件      Ctrl+O", Action::Open, true),
                (CLIPBOARD_PASTE, "粘贴图片      Ctrl+V", Action::Paste, true),
                (PRINTER, "打印             Ctrl+P", Action::Print, has),
                (PALETTE, "使用画图编辑", Action::OpenWith(true), has),
                (EXTERNAL_LINK, "打开方式", Action::OpenWith(false), has),
                (MAIL, "发送电子邮件", Action::Mail(false), has),
                (PAPERCLIP, "作为附件发送", Action::Mail(true), has),
            ] {
                if button(ui, icon, label, label, enabled(allow)).clicked() {
                    app.action = Some(action);
                }
            }
            ui.separator();
            if button(
                ui,
                CIRCLE_HELP,
                "使用帮助       F1",
                "使用帮助",
                Face::Plain,
            )
            .clicked()
            {
                app.help = true;
            }
            if button(ui, X, "退出", "退出帧羽", Face::Plain).clicked() {
                app.action = Some(Action::Quit);
            }
        });
        if button(ui, SETTINGS, "", "设置  Alt+O", Face::Plain).clicked() {
            app.draft = Some(app.prefs.clone());
        }
        separator(ui);
        if app.doc.is_some() {
            for (icon, tip, action) in [
                (SHARE_2, "共享  Ctrl+U", Action::Share),
                (COPY, "复制  Ctrl+C", Action::Copy),
                (SAVE, "另存为  Ctrl+S", Action::Save),
            ] {
                if button(ui, icon, "", tip, Face::Plain).clicked() {
                    app.action = Some(action);
                }
            }
        }
        let label = if app.doc.is_none() && ui.available_width() > 116. {
            "打开图片"
        } else {
            ""
        };
        if button(ui, FOLDER_OPEN, label, "打开图片  Ctrl+O", Face::Plain).clicked() {
            app.action = Some(Action::Open);
        }
    });
}

fn editor(doc: &mut Document, prefs: &mut Settings, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.x = 4.;
    if doc.tool == Tool::Crop {
        if button(
            ui,
            CHECK,
            "完成",
            "应用裁剪  Enter",
            if doc.can_crop() {
                Face::Primary
            } else {
                Face::Disabled
            },
        )
        .clicked()
        {
            doc.apply_crop();
        }
        if button(ui, X, "取消", "取消裁剪  Esc", Face::Plain).clicked() {
            doc.cancel_crop();
        }
        if prefs.show_hints {
            ui.add_space(14.);
            ui.label(RichText::new("拖出要保留的区域，按 Enter 确认").color(SUB));
        }
        return;
    }
    if button(ui, UNDO_2, "", "撤销  Ctrl+Z", enabled(doc.can_undo())).clicked() {
        doc.undo();
    }
    if button(ui, REDO_2, "", "重做  Ctrl+Y", enabled(doc.can_redo())).clicked() {
        doc.redo();
    }
    separator(ui);
    if button(
        ui,
        MOUSE_POINTER_CLICK,
        "",
        "触摸书写  Alt+T",
        face(prefs.touch),
    )
    .clicked()
    {
        prefs.touch = !prefs.touch;
    }
    if button(ui, HAND, "", "平移  空格拖动", face(doc.tool == Tool::Pan)).clicked() {
        doc.tool = Tool::Pan;
    }
    for (i, (tool, icon, label, tip)) in [
        (Tool::Pen, PEN_TOOL, "圆珠笔", "圆珠笔  Alt+B"),
        (Tool::Pencil, PENCIL, "铅笔", "铅笔  Alt+I"),
        (Tool::Marker, HIGHLIGHTER, "荧光笔", "荧光笔  Alt+H"),
    ]
    .into_iter()
    .enumerate()
    {
        let r = button(
            ui,
            icon,
            if ui.max_rect().width() > 825. {
                label
            } else {
                ""
            },
            tip,
            face(doc.tool == tool),
        );
        let b = &prefs.brushes[i];
        let line =
            Rect::from_center_size(pos2(r.rect.center().x, r.rect.bottom() - 3.), vec2(19., 3.));
        ui.painter()
            .rect_filled(line, 2., Color32::from_rgb(b.rgb[0], b.rgb[1], b.rgb[2]));
        if r.clicked() {
            doc.tool = tool;
        }
    }
    if button(
        ui,
        ERASER,
        "",
        "橡皮擦  Alt+E",
        face(doc.tool == Tool::Eraser),
    )
    .clicked()
    {
        doc.tool = Tool::Eraser;
    }
    separator(ui);
    if let Some(index) = [Tool::Pen, Tool::Pencil, Tool::Marker]
        .iter()
        .position(|&t| t == doc.tool)
    {
        let brush = &mut prefs.brushes[index];
        ui.color_edit_button_srgb(&mut brush.rgb)
            .on_hover_text("笔墨颜色");
        ui.spacing_mut().slider_width = if ui.max_rect().width() > 825. {
            68.
        } else {
            46.
        };
        ui.add(
            Slider::new(&mut brush.width, 1.0..=48.0)
                .integer()
                .suffix(" px"),
        )
        .on_hover_text("笔画粗细");
        let tip = if brush.square { "方头" } else { "圆头" };
        if button(
            ui,
            if brush.square { SQUARE_DASHED } else { CIRCLE },
            "",
            &format!("{tip} · 切换笔尖"),
            Face::Plain,
        )
        .clicked()
        {
            brush.square = !brush.square;
        }
        doc.width = brush.width;
        doc.square = brush.square;
        doc.color = brush.rgb;
    } else if doc.tool == Tool::Eraser
        && button(
            ui,
            TRASH_2,
            "擦除全部",
            "擦除所有标注",
            enabled(doc.has_ink()),
        )
        .clicked()
    {
        doc.clear_ink();
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if button(ui, CROP, "", "裁剪  Alt+R", Face::Plain).clicked() {
            doc.tool = Tool::Crop;
        }
        let r = button(
            ui,
            RULER,
            if ui.available_width() > 115. {
                "尺规▾"
            } else {
                ""
            },
            "直尺或量角器",
            face(doc.guide != Guide::None),
        );
        popup(ui, "guide", &r, |ui| {
            for (guide, icon, label) in [
                (Guide::Ruler, RULER, "直尺"),
                (Guide::Protractor, CIRCLE, "量角器"),
                (Guide::None, X, "隐藏尺规"),
            ] {
                if button(ui, icon, label, label, face(doc.guide == guide)).clicked() {
                    doc.guide = if guide == doc.guide {
                        Guide::None
                    } else {
                        guide
                    };
                }
            }
        });
    });
}

fn home(app: &mut App, ui: &mut Ui) {
    let rect = ui.available_rect_before_wrap();
    let mid = rect.center();
    let p = ui.painter();
    let center = mid - vec2(0., 54.);
    let r = Rect::from_center_size(center, vec2(126., 84.));
    let t = ui.ctx().animate_bool(
        Id::new("drop"),
        ui.input(|i| !i.raw.hovered_files.is_empty()),
    );
    if t > 0. {
        p.rect_filled(rect.shrink(14.), 10., PALE.gamma_multiply(t));
    }
    let p = ui.painter();
    for i in -7..=7 {
        for j in -3..=3 {
            let at = center + vec2(i as f32 * 20., j as f32 * 20.);
            let alpha = (1. - (at - center).length() / 170.).max(0.);
            p.circle_filled(
                at,
                1.4,
                Color32::from_rgb(183, 202, 234).gamma_multiply(alpha),
            );
        }
    }
    p.rect_filled(r, 5., PALE);
    let edge = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    p.extend(Shape::dashed_line(&edge, (1.5, BLUE), 5., 5.));
    for pt in &edge[..4] {
        p.rect(
            Rect::from_center_size(*pt, Vec2::splat(7.)),
            1.5,
            WHITE,
            (1.5, BLUE),
        );
    }
    p.text(center, Align2::CENTER_CENTER, IMAGE, sym(44.), BLUE);
    p.circle_filled(r.right_bottom(), 22., WHITE);
    p.circle_filled(r.right_bottom(), 19., BLUE);
    p.text(
        r.right_bottom(),
        Align2::CENTER_CENTER,
        SCISSORS,
        sym(20.),
        WHITE,
    );
    if !app.prefs.show_hints {
        return;
    }
    let tip = if t > 0. {
        "松开以打开图片"
    } else {
        "新建截图或拖入图片"
    };
    p.text(
        mid + vec2(0., 34.),
        Align2::CENTER_CENTER,
        tip,
        bold(21.),
        TEXT,
    );
    let keys = if app.shortcut_ready {
        app.prefs.active_hotkey()
    } else {
        "Ctrl+N"
    };
    let font = FontId::proportional(13.);
    let chips: Vec<_> = keys
        .split('+')
        .map(|k| p.layout_no_wrap(k.into(), font.clone(), SUB))
        .collect();
    let total: f32 = chips.iter().map(|g| g.size().x + 22.).sum();
    let mut x = mid.x - total / 2. + 3.;
    for g in chips {
        let w = g.size().x + 16.;
        let r = Rect::from_center_size(pos2(x + w / 2., mid.y + 79.), vec2(w, 26.));
        p.rect(r, 5., WHITE, (1., LINE));
        p.galley(r.center() - g.size() / 2., g, SUB);
        x += w + 6.;
    }
}

fn status(app: &mut App, ui: &mut Ui) {
    if let Some(doc) = app.doc.as_mut() {
        let (w, h) = doc.dimensions();
        ui.label(RichText::new(format!("{w} × {h} px")).size(13.).color(SUB));
        separator(ui);
        if !app.status.is_empty() {
            ui.label(RichText::new(&app.status).size(13.).color(BLUE));
        } else if app.prefs.show_hints {
            let hint = match doc.guide {
                Guide::None => "滚轮缩放，按住空格拖动",
                Guide::Ruler => "拖动直尺，滚轮旋转",
                Guide::Protractor => "滚轮旋转，Shift + 滚轮调节半径",
            };
            ui.label(RichText::new(hint).size(13.).color(SUB));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if button(ui, MAXIMIZE, "", "适应窗口  Ctrl+0", Face::Plain).clicked() {
                doc.fit();
            }
            if button(ui, PLUS, "", "放大  Ctrl++", Face::Plain).clicked() {
                doc.set_zoom(doc.zoom() * 1.25);
            }
            if ui
                .add_sized(
                    [62., 30.],
                    Button::new(format!("{:.0}%", doc.zoom() * 100.)).frame(false),
                )
                .on_hover_text("原始尺寸  Ctrl+1")
                .clicked()
            {
                doc.set_zoom(1.);
            }
            if button(ui, MINUS, "", "缩小  Ctrl+-", Face::Plain).clicked() {
                doc.set_zoom(doc.zoom() * 0.8);
            }
        });
    } else {
        if !app.child {
            let mut enabled = app.prefs.use_win_shift_s;
            if switch(ui, "Win+Shift+S 截图", &mut enabled).changed() {
                let mut prefs = app.prefs.clone();
                prefs.use_win_shift_s = enabled;
                if let Err(e) = app.configure(prefs) {
                    app.status = e;
                }
            }
            separator(ui);
        }
        if !app.status.is_empty() {
            ui.add_sized(
                [ui.available_width() - 123., 32.],
                Label::new(RichText::new(&app.status).size(13.).color(BLUE)).truncate(),
            )
            .on_hover_text(&app.status);
        } else if app.prefs.show_hints {
            ui.label(RichText::new("按 Esc 取消截图").size(13.).color(SUB));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if button(ui, KEYBOARD, "快捷键", "使用帮助  F1", Face::Plain).clicked() {
                app.help = true;
            }
        });
    }
}

fn keyboard(app: &mut App, ctx: &Context) {
    if ctx.wants_keyboard_input() && ctx.memory(|m| m.any_popup_open()) {
        return;
    }
    ctx.input(|i| {
        if let Some(path) = i.raw.dropped_files.iter().find_map(|f| f.path.clone()) {
            app.action = Some(Action::Load(path));
        }
        if i.key_pressed(Key::F1) {
            app.help = true;
        }
        if i.events.contains(&Event::Copy) {
            app.action = Some(Action::Copy);
        }
        for event in &i.events {
            let Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } = event
            else {
                continue;
            };
            if *key == Key::V && !pressed && modifiers.ctrl {
                app.action = Some(Action::Paste);
            }
            if !pressed {
                continue;
            }
            if modifiers.ctrl {
                match key {
                    Key::N => app.action = Some(Action::New),
                    Key::O => app.action = Some(Action::Open),
                    Key::S => app.action = Some(Action::Save),
                    Key::P => app.action = Some(Action::Print),
                    Key::U => app.action = Some(Action::Share),
                    Key::W => app.action = Some(Action::Close),
                    _ => {
                        if let Some(doc) = &mut app.doc {
                            match key {
                                Key::Z if !modifiers.shift => doc.undo(),
                                Key::Y | Key::Z => doc.redo(),
                                Key::Plus | Key::Equals => doc.set_zoom(doc.zoom() * 1.25),
                                Key::Minus => doc.set_zoom(doc.zoom() * 0.8),
                                Key::Num0 => doc.fit(),
                                Key::Num1 => doc.set_zoom(1.),
                                _ => {}
                            }
                        }
                    }
                }
            } else if modifiers.alt {
                match key {
                    Key::N => app.action = Some(Action::New),
                    Key::O => app.draft = Some(app.prefs.clone()),
                    Key::T => app.prefs.touch = !app.prefs.touch,
                    _ => {
                        if let Some(doc) = &mut app.doc {
                            match key {
                                Key::B => doc.tool = Tool::Pen,
                                Key::I => doc.tool = Tool::Pencil,
                                Key::H => doc.tool = Tool::Marker,
                                Key::E => doc.tool = Tool::Eraser,
                                Key::R => doc.tool = Tool::Crop,
                                Key::L => {
                                    doc.guide = if doc.guide == Guide::None {
                                        Guide::Ruler
                                    } else {
                                        Guide::None
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        if let Some(doc) = &mut app.doc
            && doc.tool == Tool::Crop
        {
            if i.key_pressed(Key::Enter) {
                doc.apply_crop();
            }
            if i.key_pressed(Key::Escape) {
                doc.cancel_crop();
            }
        }
    });
    for (key, name) in [(Key::M, "modes"), (Key::D, "delays")] {
        let id = Id::new(name);
        let trigger=ctx.input(|i| i.events.iter().any(|e| {
            matches!(e, Event::Key { key: k, modifiers, pressed: true, .. } if key == *k && modifiers.alt)
        }));
        if trigger {
            ctx.memory_mut(|m| m.toggle_popup(id));
        }
        if ctx.memory(|m| m.is_popup_open(id)) {
            let step = ctx.input(|i| {
                i.key_pressed(Key::ArrowDown) as isize - i.key_pressed(Key::ArrowUp) as isize
            });
            if step != 0 {
                if key == Key::M {
                    let n = MODES
                        .iter()
                        .position(|m| *m == app.prefs.mode)
                        .expect("known mode");
                    app.prefs.mode =
                        MODES[(n as isize + step).rem_euclid(MODES.len() as isize) as usize];
                } else if let Some(n) = DELAYS.iter().position(|d| *d == app.prefs.delay) {
                    app.prefs.delay =
                        DELAYS[(n as isize + step).rem_euclid(DELAYS.len() as isize) as usize];
                }
            }
            if ctx.input(|i| i.key_pressed(Key::Enter)) {
                ctx.memory_mut(|m| m.close_popup());
            }
        }
    }
}

// Adapted from egui_demo_lib's toggle_switch example.
fn switch(ui: &mut Ui, label: &str, on: &mut bool) -> Response {
    let text = ui
        .painter()
        .layout_no_wrap(label.into(), FontId::proportional(14.), TEXT);
    let (rect, mut r) = ui.allocate_exact_size(vec2(text.size().x + 54., 32.), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *on, label));
    let t = ui.ctx().animate_bool_responsive(r.id, *on);
    let pressed = ui
        .ctx()
        .animate_bool(r.id.with("press"), r.is_pointer_button_down_on());
    let center = rect.left_center() + vec2(22., 0.);
    let track = Rect::from_center_size(center, vec2(40., 22.) * (1. - 0.06 * pressed));
    let p = ui.painter();
    p.rect_filled(track, 11., Color32::from_rgb(126, 140, 158));
    p.rect_filled(track, 11., BLUE.gamma_multiply(t));
    if r.has_focus() {
        p.rect_stroke(track.expand(2.), 13., (1., BLUE));
    }
    let x = lerp(track.left() + 11. ..=track.right() - 11., t);
    p.circle_filled(pos2(x, center.y), 8. - pressed, WHITE);
    p.galley(
        pos2(rect.left() + 52., center.y - text.size().y / 2.),
        text,
        TEXT,
    );
    r.on_hover_cursor(CursorIcon::PointingHand)
}

fn settings(app: &mut App, ctx: &Context) {
    let Some(draft) = &mut app.draft else { return };
    let mut apply = false;
    let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
    let mut open = true;
    Window::new("设置")
        .id(Id::new("prefs"))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.set_width(454.);
            ui.spacing_mut().item_spacing = vec2(10., 5.);
            ScrollArea::vertical()
                .max_height((ctx.screen_rect().height() - 155.).max(165.))
                .show(ui, |ui| {
                    ui.set_min_width(430.);
                    ui.add_enabled_ui(!app.child, |ui| {
                        switch(ui, "关闭主窗口后在后台运行", &mut draft.tray)
                            .on_hover_text("单击托盘图标打开帧羽，右键可退出程序");
                        switch(ui, "使用 Win+Shift+S 截图", &mut draft.use_win_shift_s)
                            .on_hover_text("仅在帧羽运行时接管此组合键，关闭后恢复自定义快捷键");
                        ui.add_enabled_ui(!draft.use_win_shift_s, |ui| {
                            ui.horizontal(|ui| {
                                ui.label("自定义快捷键");
                                ui.add(TextEdit::singleline(&mut draft.hotkey).desired_width(145.));
                                if ui.button("PrtSc").clicked() {
                                    draft.hotkey = "PrtSc".into();
                                }
                                if ui.button("恢复默认").clicked() {
                                    draft.hotkey = Settings::default().hotkey;
                                }
                            });
                        });
                        ui.checkbox(&mut draft.multi, "保留当前图片，在新窗口中截图");
                    });
                    ui.separator();
                    ui.checkbox(&mut draft.auto_copy, "自动将截图复制到剪贴板");
                    ui.checkbox(&mut draft.copy_edits, "标注或裁剪后更新剪贴板");
                    ui.checkbox(&mut draft.prompt, "关闭或替换未保存的图片前询问");
                    ui.checkbox(&mut draft.dim, "取景时调暗选区以外的屏幕");
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut draft.border, "截图后保留选区边线");
                        ui.label("笔墨颜色");
                        ui.color_edit_button_srgb(&mut draft.ink);
                        ui.add_enabled(
                            draft.border,
                            DragValue::new(&mut draft.border_width)
                                .range(1..=12)
                                .suffix(" px"),
                        );
                    });
                    ui.checkbox(&mut draft.show_hints, "显示提示文字");
                    ui.checkbox(&mut draft.url, "在单个文件网页中附上可识别的浏览器网址");
                });
            ui.separator();
            ui.horizontal(|ui| {
                if button(ui, CHECK, "确定", "保存设置", Face::Primary).clicked() {
                    apply = true;
                }
                if button(ui, "", "取消", "取消修改", Face::Outline).clicked() {
                    cancel = true;
                }
            });
        });
    if apply {
        let new = draft.clone();
        if let Err(e) = app.configure(new) {
            rfd::MessageDialog::new()
                .set_title("全局快捷键")
                .set_description(e)
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
    } else if cancel || !open {
        app.draft = None;
    }
}

fn help(app: &mut App, ctx: &Context) {
    if !app.help {
        return;
    }
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        app.help = false;
        return;
    }
    Window::new("帧羽 · 使用帮助")
        .open(&mut app.help)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ScrollArea::vertical()
                .max_height(ctx.screen_rect().height() - 105.)
                .show(ui, |ui| {
                    ui.set_width(445.);
                    Grid::new("help").spacing(vec2(24., 10.)).show(ui, |ui| {
                        for (keys, desc) in [
                            ("Ctrl+N  /  Alt+N", "按当前模式截图"),
                            ("Alt+M  /  Alt+D", "选择模式或延迟，方向键切换"),
                            (
                                "1  /  2  /  3  /  4",
                                "取景时选择矩形、任意形状、窗口或全屏",
                            ),
                            ("Tab  /  Esc", "移动取景工具栏或取消截图"),
                            ("Shift + 方向键", "扩展选区，Ctrl 加速，Enter 确认"),
                            ("Alt+B  /  I  /  H  /  E", "圆珠笔、铅笔、荧光笔、橡皮擦"),
                            ("Alt+L  /  R  /  T", "直尺、裁剪、触摸书写"),
                            ("Ctrl+Z  /  Ctrl+Y", "撤销或重做"),
                            ("Ctrl+0  /  Ctrl+1", "适应窗口或查看原始尺寸"),
                            ("Ctrl+O  /  V  /  C", "打开、粘贴、复制"),
                            ("Ctrl+S  /  P  /  U", "另存为、打印、共享"),
                            ("Alt+O", "设置全局快捷键和截图选项"),
                        ] {
                            ui.label(RichText::new(keys).color(BLUE));
                            ui.label(desc);
                            ui.end_row();
                        }
                    });
                    ui.separator();
                    ui.label("在尺规上滚动滚轮可旋转，按住 Shift 滚动可调整量角器半径。");
                });
        });
}

fn save_prompt(app: &mut App, ctx: &Context) {
    let mut answer = None;
    Window::new("当前截图还未保存")
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.add_space(6.);
            ui.label("继续前是否保存当前截图？");
            ui.add_space(12.);
            ui.horizontal(|ui| {
                for (label, face, key, decision) in [
                    ("保存", Face::Primary, Key::Y, Decision::Save),
                    ("不保存", Face::Outline, Key::N, Decision::Discard),
                    ("取消", Face::Plain, Key::Escape, Decision::Cancel),
                ] {
                    if button(ui, "", label, label, face).clicked()
                        || ui.input(|i| i.modifiers.is_none() && i.key_pressed(key))
                    {
                        answer = Some(decision);
                    }
                }
            });
        });
    if let Some(decision) = answer {
        app.action = Some(Action::Resolve(decision));
    }
}

pub fn draw(app: &mut App, ctx: &Context) {
    let modal = app.draft.is_some() || app.help || app.confirming();
    if !modal {
        keyboard(app, ctx);
    }
    let loaded = ctx.animate_bool(Id::new("loaded"), app.doc.is_some());
    let bar = Frame::none()
        .fill(WHITE)
        .inner_margin(Margin::symmetric(14., 6.));
    TopBottomPanel::top("toolbar")
        .exact_height(if app.doc.is_some() { 105. } else { 50. })
        .frame(bar)
        .show(ctx, |ui| {
            if modal {
                ui.disable();
            }
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 38.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    toolbar(app, ui);
                },
            );
            if let Some(doc) = &mut app.doc {
                ui.separator();
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 38.),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.multiply_opacity(loaded);
                        editor(doc, &mut app.prefs, ui);
                    },
                );
                doc.touch_draw = app.prefs.touch;
            }
        });
    TopBottomPanel::bottom("status")
        .frame(
            Frame::none()
                .fill(WHITE)
                .inner_margin(Margin::symmetric(14., 2.)),
        )
        .show(ctx, |ui| {
            if modal {
                ui.disable();
            }
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 36.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    status(app, ui);
                },
            );
        });
    CentralPanel::default()
        .frame(Frame::none().fill(BG).stroke(Stroke::new(1_f32, LINE)))
        .show(ctx, |ui| {
            if modal {
                ui.disable();
            }
            if let Some(doc) = &mut app.doc {
                ui.multiply_opacity(loaded);
                doc.ui(ui);
            } else {
                home(app, ui);
            }
        });
    let opacity = ctx.animate_bool(Id::new("modal"), modal);
    if opacity > 0. {
        ctx.layer_painter(LayerId::new(Order::Background, Id::new("dim")))
            .rect_filled(
                ctx.screen_rect(),
                0.,
                Color32::from_black_alpha((opacity * 44.) as u8),
            );
    }
    settings(app, ctx);
    help(app, ctx);
    if app.confirming() {
        save_prompt(app, ctx);
    }
}
