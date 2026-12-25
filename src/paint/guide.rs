use super::Guide;
use eframe::egui::{
    Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Vec2, emath::RectTransform, vec2,
};

const HALF: f32 = 39.;

#[derive(Clone, Copy)]
pub(super) enum Snap {
    Free,
    Line { origin: Pos2, axis: Vec2 },
    Arc { center: Pos2, radius: f32 },
}

impl Snap {
    pub fn project(self, p: Pos2) -> Pos2 {
        match self {
            Self::Free => p,
            Self::Line { origin, axis } => origin + axis * (p - origin).dot(axis),
            Self::Arc { center, radius } => center + (p - center).normalized() * radius,
        }
    }

    pub fn append(self, points: &mut Vec<Pos2>, p: Pos2, inv: RectTransform) {
        let start = *points.last().expect("stroke has start point");
        let end = inv * self.project(p);
        if start.distance(end) < 0.1 {
            return;
        }
        // Fill gaps between pointer samples with an arc instead of a chord.
        if let Self::Arc { center, radius } = self {
            if p == center {
                return;
            }
            let center = inv * center;
            let radius = radius * inv.scale().x;
            let angle = (start - center).angle();
            let sweep = eframe::egui::emath::normalized_angle((end - center).angle() - angle);
            let count = (sweep.abs() * radius.sqrt()).ceil() as usize;
            for step in 1..count {
                let theta = angle + sweep * step as f32 / count as f32;
                points.push(center + Vec2::angled(theta) * radius);
            }
        }
        points.push(end);
    }
}

pub(super) struct Measure {
    pub center: Pos2,
    pub angle: f32,
    pub radius: f32,
}

impl Default for Measure {
    fn default() -> Self {
        Self {
            center: Pos2::ZERO,
            angle: 0.,
            radius: 130.,
        }
    }
}

impl Measure {
    pub fn locate(&mut self, view: Rect) {
        if !view.contains(self.center) {
            self.center = view.center();
        }
    }

    pub fn move_by(&mut self, delta: Vec2, view: Rect) {
        self.center = view.clamp(self.center + delta);
    }

    pub fn resize(&mut self, factor: f32) {
        self.radius = (self.radius * factor).clamp(72., 900.);
    }

    // A press inside moves the guide. A press on either rim locks that edge
    // for the entire stroke, even if the pointer moves away from the rim.
    pub fn snap(&self, kind: Guide, p: Pos2) -> Option<Snap> {
        let axis = Vec2::angled(self.angle);
        let normal = axis.rot90();
        let d = p - self.center;
        let offset = d.dot(normal);
        let distance = match kind {
            Guide::None => return Some(Snap::Free),
            Guide::Ruler => offset.abs() - HALF,
            Guide::Protractor => d.length() - self.radius,
        };
        if distance < -7. {
            None
        } else if distance > 16. {
            Some(Snap::Free)
        } else if kind == Guide::Ruler {
            Some(Snap::Line {
                origin: self.center + normal * HALF * offset.signum(),
                axis,
            })
        } else {
            Some(Snap::Arc {
                center: self.center,
                radius: self.radius,
            })
        }
    }

    pub fn draw(&self, kind: Guide, painter: &Painter) {
        let dark = Color32::from_rgb(28, 55, 89);
        let slate = Color32::from_rgb(94, 120, 148);
        let fill = Color32::from_rgba_unmultiplied(241, 247, 255, 199);
        let c = self.center;
        let axis = Vec2::angled(self.angle);
        let n = axis.rot90();
        match kind {
            Guide::None => return,
            Guide::Ruler => {
                let count = (painter.clip_rect().size().length() / 8.).ceil() as i32;
                let end = axis * count as f32 * 8.;
                let span = n * HALF;
                painter.add(Shape::convex_polygon(
                    vec![
                        c - end + span,
                        c + end + span,
                        c + end - span,
                        c - end - span,
                    ],
                    fill,
                    (1., slate),
                ));
                for i in -count..=count {
                    let h = if i % 10 == 0 {
                        16.
                    } else if i % 5 == 0 {
                        11.
                    } else {
                        6.
                    };
                    let p = c + axis * i as f32 * 8.;
                    for side in [1., -1.] {
                        painter.line_segment(
                            [p + span * side, p + n * (HALF - h) * side],
                            (1., slate),
                        );
                    }
                }
            }
            Guide::Protractor => {
                painter.circle(c, self.radius, fill, (1., slate));
                for deg in (0..360).step_by(2) {
                    let dir = Vec2::angled(self.angle - (deg as f32).to_radians());
                    let p = c + dir * self.radius;
                    let h = if deg % 10 == 0 { 12. } else { 5. };
                    painter.line_segment([p, p - dir * h], (1., slate));
                    if deg % 30 == 0 {
                        painter.text(
                            p - dir * 26.,
                            Align2::CENTER_CENTER,
                            deg.to_string(),
                            FontId::proportional(11.),
                            dark,
                        );
                    }
                }
                let end = axis * self.radius;
                painter.line_segment([c - end, c + end], (1., slate));
                painter.line_segment([c, c + end], (2., Color32::from_rgb(0, 98, 211)));
            }
        }
        painter.rect_filled(Rect::from_center_size(c, vec2(56., 26.)), 13., dark);
        painter.text(
            c,
            Align2::CENTER_CENTER,
            format!(
                "{}°",
                (-self.angle.to_degrees().round() as i32).rem_euclid(360)
            ),
            FontId::proportional(13.),
            Color32::WHITE,
        );
    }
}
