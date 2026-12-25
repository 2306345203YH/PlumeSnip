//! Image-space editing, using egui's Painting demo approach to transform input
//! and retaining the original pixels so crops, erasure and ink are reversible.
mod guide;
mod ink;
#[cfg(test)]
mod tests;

use eframe::egui::{
    self, Align2, Color32, ColorImage, CursorIcon, Event, FontId, Key, Painter, PointerButton,
    Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui, Vec2, emath::RectTransform, pos2, vec2,
};
use guide::{Measure, Snap};
use image::{RgbaImage, imageops};
use ink::Ink;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Pencil,
    Marker,
    Eraser,
    Crop,
    Pan,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guide {
    None,
    Ruler,
    Protractor,
}

#[derive(Clone)]
struct Version {
    id: u64,
    clip: Rect,
    strokes: Vec<Arc<Ink>>,
}

#[derive(Default)]
enum Drag {
    #[default]
    Idle,
    Pan,
    MoveGuide,
    Draw(Ink, Snap),
    Erase {
        started: bool,
    },
    Select(Pos2),
    MoveCrop,
}

pub struct Document {
    pub tool: Tool,
    pub color: [u8; 3],
    pub width: f32,
    pub square: bool,
    pub guide: Guide,
    pub touch_draw: bool,
    original: RgbaImage,
    texture: Option<TextureHandle>,
    state: Version,
    past: Vec<Version>,
    future: Vec<Version>,
    sequence: u64,
    drag: Drag,
    last: Pos2,
    crop: Option<Rect>,
    measure: Measure,
    zoom: f32,
    auto_fit: bool,
    pan: Vec2,
}

impl Document {
    pub fn new(image: RgbaImage) -> Self {
        let size = vec2(image.width() as f32, image.height() as f32);
        assert!(size.x > 0. && size.y > 0.);
        Self {
            tool: Tool::Pen,
            color: [224, 42, 48],
            width: 3.,
            square: false,
            guide: Guide::None,
            touch_draw: true,
            original: image,
            texture: None,
            state: Version {
                id: 0,
                clip: Rect::from_min_size(Pos2::ZERO, size),
                strokes: Vec::new(),
            },
            past: Vec::new(),
            future: Vec::new(),
            sequence: 0,
            drag: Drag::Idle,
            last: Pos2::ZERO,
            crop: None,
            measure: Measure::default(),
            zoom: 1.,
            auto_fit: true,
            pan: Vec2::ZERO,
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (
            self.state.clip.width() as u32,
            self.state.clip.height() as u32,
        )
    }

    pub fn revision(&self) -> u64 {
        self.state.id
    }
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
    pub fn has_ink(&self) -> bool {
        !self.state.strokes.is_empty()
    }
    pub fn can_crop(&self) -> bool {
        self.crop
            .is_some_and(|r| r.is_positive() && r != self.state.clip)
    }

    fn edit(&mut self) {
        self.sequence += 1;
        self.past.push(self.state.clone());
        self.state.id = self.sequence;
        self.future.clear();
        self.texture = None;
    }

    fn restore(&mut self, state: Version) -> Version {
        self.texture = None;
        self.crop = None;
        self.drag = Drag::Idle;
        if self.state.clip != state.clip {
            self.fit();
        }
        std::mem::replace(&mut self.state, state)
    }

    pub fn undo(&mut self) {
        if let Some(previous) = self.past.pop() {
            let current = self.restore(previous);
            self.future.push(current);
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.future.pop() {
            let current = self.restore(next);
            self.past.push(current);
        }
    }

    pub fn clear_ink(&mut self) {
        if self.has_ink() {
            self.edit();
            self.state.strokes.clear();
        }
    }

    pub fn apply_crop(&mut self) {
        if self.can_crop() {
            self.edit();
            self.state.clip = self.crop.take().expect("crop selected");
            self.fit();
            self.cancel_crop();
        }
    }

    pub fn cancel_crop(&mut self) {
        self.crop = None;
        self.drag = Drag::Idle;
        self.tool = Tool::Pen;
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn set_zoom(&mut self, scale: f32) {
        self.auto_fit = false;
        self.zoom = scale.clamp(0.01, 32.);
    }

    pub fn fit(&mut self) {
        self.auto_fit = true;
        self.pan = Vec2::ZERO;
    }

    pub fn render(&self) -> RgbaImage {
        let clip = self.state.clip;
        let (w, h) = self.dimensions();
        let mut image =
            imageops::crop_imm(&self.original, clip.left() as u32, clip.top() as u32, w, h)
                .to_image();
        for stroke in &self.state.strokes {
            stroke.composite(&mut image, clip);
        }
        image
    }

    fn map(&mut self, view: Rect, dpi: f32) -> RectTransform {
        let clip = self.state.clip;
        if self.auto_fit {
            let available = (view.size() - Vec2::splat(36.)).max(Vec2::splat(1.));
            self.zoom = ((available / clip.size()).min_elem() * dpi).min(1.);
        }
        let size = clip.size() * (self.zoom / dpi);
        let limit = ((size - view.size()) * 0.5).max(Vec2::ZERO);
        self.pan = self.pan.clamp(-limit, limit);
        let origin = ((view.center() + self.pan - size * 0.5).to_vec2() * dpi).round() / dpi;
        RectTransform::from_to(clip, Rect::from_min_size(origin.to_pos2(), size))
    }

    fn effective_guide(&self) -> Guide {
        if self.tool == Tool::Crop {
            Guide::None
        } else {
            self.guide
        }
    }

    fn press(&mut self, p: Pos2, map: RectTransform, pan: bool) {
        self.last = p;
        if pan || self.tool == Tool::Pan {
            self.drag = Drag::Pan;
            return;
        }
        let Some(snap) = self.measure.snap(self.effective_guide(), p) else {
            self.drag = Drag::MoveGuide;
            return;
        };
        let inv = map.inverse();
        if self.tool == Tool::Crop {
            if let Some(r) = self.crop {
                let corners = [
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                ];
                for (i, corner) in corners.iter().enumerate() {
                    if (map * *corner).distance(p) < 14. {
                        self.drag = Drag::Select(corners[(i + 2) % 4]);
                        return;
                    }
                }
                if r.contains(inv * p) {
                    self.drag = Drag::MoveCrop;
                    return;
                }
            }
            self.crop = None;
            self.drag = Drag::Select(inv.transform_pos_clamped(p).round());
        } else if map.to().contains(p) {
            if self.tool == Tool::Eraser {
                self.drag = Drag::Erase { started: false };
                self.erase(inv * p, inv * p, 8. / map.scale().x, false);
            } else {
                self.drag = Drag::Draw(
                    Ink {
                        tool: self.tool,
                        color: self.color,
                        width: self.width,
                        square: self.square,
                        points: vec![inv * snap.project(p)],
                    },
                    snap,
                );
            }
        }
    }

    fn erase(&mut self, a: Pos2, b: Pos2, radius: f32, started: bool) {
        let hit = |s: &Arc<Ink>| s.hit(a, b, radius);
        if !started {
            if !self.state.strokes.iter().any(hit) {
                return;
            }
            self.edit();
            self.drag = Drag::Erase { started: true };
        }
        let previous = self.state.strokes.len();
        self.state.strokes.retain(|s| !hit(s));
        if previous != self.state.strokes.len() {
            self.texture = None;
            // Multiple erasures in one gesture have one undo step, but live
            // clipboard updates still need to see every change.
            if started {
                self.sequence += 1;
                self.state.id = self.sequence;
            }
        }
    }

    fn motion(&mut self, p: Pos2, map: RectTransform, view: Rect) {
        let prev = std::mem::replace(&mut self.last, p);
        let delta = p - prev;
        let inv = map.inverse();
        match &mut self.drag {
            Drag::Idle => (),
            Drag::Pan => self.pan += delta,
            Drag::MoveGuide => self.measure.move_by(delta, view),
            Drag::Draw(stroke, snap) => snap.append(&mut stroke.points, p, inv),
            Drag::Erase { started } => {
                let started = *started;
                self.erase(inv * prev, inv * p, 8. / map.scale().x, started);
            }
            Drag::Select(anchor) => {
                let r = Rect::from_two_pos(*anchor, inv.transform_pos_clamped(p).round());
                self.crop = r.is_positive().then_some(r);
            }
            Drag::MoveCrop => {
                let r = self.crop.expect("moving a crop");
                let clip = self.state.clip;
                let delta = (inv.transform_pos(p).round() - inv.transform_pos(prev).round())
                    .clamp(clip.min - r.min, clip.max - r.max);
                self.crop = Some(r.translate(delta));
            }
        }
    }

    fn release(&mut self) {
        if let Drag::Draw(stroke, _) = std::mem::take(&mut self.drag) {
            self.edit();
            self.state.strokes.push(Arc::new(stroke));
        }
    }

    fn zoom_at(&mut self, offset: Vec2, ratio: f32) {
        let old = self.zoom;
        self.set_zoom(old * ratio);
        self.pan = offset + (self.pan - offset) * (self.zoom / old);
    }

    fn input(&mut self, response: &egui::Response, input: &egui::InputState, map: RectTransform) {
        let view = response.rect;
        let guide = self.effective_guide();
        if let Some(t) = input.multi_touch().filter(|t| view.contains(t.start_pos)) {
            self.drag = Drag::Idle;
            if guide != Guide::None {
                self.measure.move_by(t.translation_delta, view);
                self.measure.angle += t.rotation_delta;
                if guide == Guide::Protractor {
                    self.measure.resize(t.zoom_delta);
                }
            } else {
                self.zoom_at(t.start_pos - view.center(), t.zoom_delta);
                self.pan += t.translation_delta;
            }
            return;
        }
        let can_begin = response.hovered() || response.drag_started() || response.drag_stopped();
        let pan = input.key_down(Key::Space)
            || (!self.touch_draw && input.any_touches() && self.tool != Tool::Crop);
        for event in &input.events {
            match *event {
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    ..
                } if matches!(button, PointerButton::Primary | PointerButton::Middle) => {
                    if pressed && can_begin && view.contains(pos) {
                        self.press(pos, map, pan || button == PointerButton::Middle);
                    } else if !pressed {
                        self.motion(pos, map, view);
                        self.release();
                    }
                }
                Event::PointerMoved(p) => self.motion(p, map, view),
                Event::WindowFocused(false) => self.release(),
                Event::MouseWheel {
                    delta,
                    modifiers,
                    unit,
                    ..
                } if response.hovered() && matches!(self.drag, Drag::Idle) => {
                    let steps = (delta.x + delta.y)
                        / if unit == egui::MouseWheelUnit::Point {
                            36.
                        } else {
                            1.
                        };
                    let Some(p) = input.pointer.hover_pos() else {
                        continue;
                    };
                    if !matches!(self.measure.snap(guide, p), Some(Snap::Free)) {
                        if guide == Guide::Protractor && modifiers.shift {
                            self.measure.resize(1.08_f32.powf(steps));
                        } else {
                            self.measure.angle -= steps.to_radians();
                        }
                    } else {
                        self.zoom_at(p - view.center(), 1.15_f32.powf(steps));
                    }
                }
                _ => (),
            }
        }
    }

    fn texture(&mut self, ui: &Ui) -> egui::TextureId {
        if let Some(texture) = &self.texture {
            return texture.id();
        }
        let limit = ui.input(|i| i.max_texture_side) as u32;
        let mut image = self.render();
        if image.width().max(image.height()) > limit {
            image = image::DynamicImage::ImageRgba8(image)
                .thumbnail(limit, limit)
                .into_rgba8();
        }
        let size = [image.width() as usize, image.height() as usize];
        let pixels = ColorImage::from_rgba_unmultiplied(size, &image);
        let texture = ui
            .ctx()
            .load_texture("snip", pixels, TextureOptions::LINEAR);
        self.texture.insert(texture).id()
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        let (response, painter) =
            ui.allocate_painter(ui.available_size_before_wrap(), Sense::drag());
        let view = response.rect;
        if !view.is_positive() {
            return;
        }
        if self.tool != Tool::Crop {
            self.crop = None;
            if matches!(self.drag, Drag::Select(_) | Drag::MoveCrop) {
                self.drag = Drag::Idle;
            }
        }
        self.measure.locate(view);
        let dpi = ui.ctx().pixels_per_point();
        let map = self.map(view, dpi);
        if response.enabled() {
            ui.input(|i| self.input(&response, i, map));
        }
        let map = self.map(view, dpi);
        let image = *map.to();
        painter.rect_stroke(
            image.expand(1.),
            1.,
            (1., ui.visuals().widgets.noninteractive.bg_stroke.color),
        );
        painter.image(
            self.texture(ui),
            image,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        if let Drag::Draw(stroke, _) = &self.drag {
            stroke.preview(&painter.with_clip_rect(image), map);
        }
        if let Some(selection) = self.crop {
            draw_crop(&painter, image, map.transform_rect(selection), selection);
        }
        let guide = self.effective_guide();
        for kind in [Guide::Protractor, Guide::Ruler] {
            let fade = ui.ctx().animate_bool_with_time(
                response.id.with(kind as u8),
                guide == kind,
                ui.style().animation_time.min(0.18),
            );
            if fade > 0. {
                let mut layer = painter.clone();
                layer.multiply_opacity(fade);
                self.measure.draw(kind, &layer);
            }
        }
        if let Some(p) = response.hover_pos() {
            let icon = if matches!(self.drag, Drag::MoveGuide | Drag::Pan) {
                CursorIcon::Grabbing
            } else if self.tool == Tool::Pan || self.measure.snap(guide, p).is_none() {
                CursorIcon::Grab
            } else if self.tool == Tool::Eraser && image.contains(p) {
                painter.circle_stroke(p, 8., (2., Color32::WHITE));
                painter.circle_stroke(p, 8., (1., Color32::BLACK));
                CursorIcon::None
            } else if image.contains(p) || self.tool == Tool::Crop {
                CursorIcon::Crosshair
            } else {
                CursorIcon::Default
            };
            ui.ctx().set_cursor_icon(icon);
        }
    }
}

fn draw_crop(painter: &Painter, image: Rect, crop: Rect, pixels: Rect) {
    let blue = Color32::from_rgb(0, 98, 211);
    for r in [
        Rect::from_min_max(image.min, pos2(image.right(), crop.top())),
        Rect::from_min_max(pos2(image.left(), crop.bottom()), image.max),
        Rect::from_min_max(pos2(image.left(), crop.top()), crop.left_bottom()),
        Rect::from_min_max(crop.right_top(), pos2(image.right(), crop.bottom())),
    ] {
        painter.rect_filled(r, 0., Color32::from_black_alpha(129));
    }
    painter.rect_stroke(crop, 0., (2., blue));
    for p in [
        crop.left_top(),
        crop.right_top(),
        crop.left_bottom(),
        crop.right_bottom(),
    ] {
        painter.circle(p, 5., Color32::WHITE, (2., blue));
    }
    let c = crop.center_top() - vec2(0., 18.);
    let y = if c.y - 12. < painter.clip_rect().top() {
        c.y + 36.
    } else {
        c.y
    };
    let center = pos2(c.x, y);
    painter.rect_filled(Rect::from_center_size(center, vec2(122., 24.)), 5., blue);
    painter.text(
        center,
        Align2::CENTER_CENTER,
        format!("{} × {}", pixels.width(), pixels.height()),
        FontId::proportional(13.),
        Color32::WHITE,
    );
}
