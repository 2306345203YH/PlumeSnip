use super::Tool;
use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, emath::RectTransform};
use image::{Pixel, Rgba, RgbaImage};
use tiny_skia::{FillRule, LineCap, LineJoin, Mask, Path, PathBuilder, Stroke, Transform};

pub(super) struct Ink {
    pub tool: Tool,
    pub color: [u8; 3],
    pub width: f32,
    pub square: bool,
    pub points: Vec<Pos2>,
}

impl Ink {
    fn opacity(&self, x: u32, y: u32) -> u8 {
        match self.tool {
            Tool::Marker => 108,
            Tool::Pencil => {
                // Keep the same grain in original pixel coordinates across crops.
                let seed = x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663);
                75 + (seed.wrapping_mul(2654435761) >> 25) as u8
            }
            _ => 255,
        }
    }

    fn path(&self) -> Path {
        let p = self.points[0];
        if self.points.len() == 1 {
            let r = self.width * 0.5;
            return if self.square {
                PathBuilder::from_rect(
                    tiny_skia::Rect::from_xywh(p.x - r, p.y - r, self.width, self.width)
                        .expect("positive brush width"),
                )
            } else {
                PathBuilder::from_circle(p.x, p.y, r).expect("positive brush radius")
            };
        }
        let mut path = PathBuilder::new();
        path.move_to(p.x, p.y);
        for point in &self.points[1..] {
            path.line_to(point.x, point.y);
        }
        let style = Stroke {
            width: self.width,
            line_cap: if self.square {
                LineCap::Square
            } else {
                LineCap::Round
            },
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        path.finish()
            .expect("nonempty path")
            .stroke(&style, 1.0)
            .expect("valid stroke")
    }

    pub fn composite(&self, target: &mut RgbaImage, clip: Rect) {
        let path = self.path();
        let bounds = path.bounds();
        let left = clip.left().max(bounds.left().floor());
        let top = clip.top().max(bounds.top().floor());
        let w = (clip.right().min(bounds.right().ceil()) - left) as u32;
        let h = (clip.bottom().min(bounds.bottom().ceil()) - top) as u32;
        if w == 0 || h == 0 {
            return;
        }
        // One mask per gesture prevents the highlighter darkening its own intersections.
        let mut mask = Mask::new(w, h).expect("positive clipped dimensions");
        mask.fill_path(
            &path,
            FillRule::Winding,
            true,
            Transform::from_translate(-left, -top),
        );
        let [r, g, b] = self.color;
        for (index, &coverage) in mask.data().iter().enumerate() {
            if coverage == 0 {
                continue;
            }
            let x = left as u32 + index as u32 % w;
            let y = top as u32 + index as u32 / w;
            let alpha = (u16::from(coverage) * u16::from(self.opacity(x, y)) / 255) as u8;
            target
                .get_pixel_mut(x - clip.left() as u32, y - clip.top() as u32)
                .blend(&Rgba([r, g, b, alpha]));
        }
    }

    pub fn preview(&self, painter: &Painter, map: RectTransform) {
        let [r, g, b] = self.color;
        let color = Color32::from_rgba_unmultiplied(r, g, b, self.opacity(1, 1));
        let width = self.width * map.scale().x;
        if self.points.len() == 1 {
            let p = map * self.points[0];
            if self.square {
                painter.rect_filled(
                    Rect::from_center_size(p, eframe::egui::Vec2::splat(width)),
                    0.,
                    color,
                );
            } else {
                painter.circle_filled(p, width * 0.5, color);
            }
        } else {
            let points = self.points.iter().map(|p| map * *p).collect();
            painter.add(Shape::line(points, (width, color)));
        }
    }

    pub fn hit(&self, a: Pos2, b: Pos2, radius: f32) -> bool {
        let threshold = (radius + self.width * 0.5).powi(2);
        let near = |p: Pos2, s: Pos2, e: Pos2| {
            let v = e - s;
            let t = (p - s).dot(v) / v.length_sq().max(f32::EPSILON);
            p.distance_sq(s + v * t.clamp(0., 1.)) <= threshold
        };
        near(self.points[0], a, b)
            || self.points.windows(2).any(|pair| {
                let (c, d) = (pair[0], pair[1]);
                let n = (b - a).rot90();
                let m = (d - c).rot90();
                let crosses = n.dot(c - a) * n.dot(d - a) < 0. && m.dot(a - c) * m.dot(b - c) < 0.;
                crosses || near(d, a, b) || near(a, c, d) || near(b, c, d)
            })
    }
}
