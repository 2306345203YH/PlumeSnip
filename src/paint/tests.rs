use super::*;
use image::Rgba;

fn sample() -> Document {
    Document::new(RgbaImage::from_pixel(100, 90, Rgba([255; 4])))
}

fn drag(d: &mut Document, points: &[Pos2]) {
    let map = RectTransform::identity(d.state.clip);
    d.press(points[0], map, false);
    for &p in &points[1..] {
        d.motion(p, map, d.state.clip);
    }
    d.release();
}

#[test]
fn single_click_and_square_nib() {
    let mut d = sample();
    d.width = 10.;
    drag(&mut d, &[pos2(50., 50.)]);
    assert_eq!(d.render()[(45, 45)], Rgba([255; 4]));
    d.square = true;
    drag(&mut d, &[pos2(50., 50.)]);
    assert_eq!(d.render()[(45, 45)], Rgba([224, 42, 48, 255]));
}

#[test]
fn marker_is_translucent_even_on_self_intersection() {
    let mut d = sample();
    d.tool = Tool::Marker;
    d.width = 10.;
    d.color = [255, 255, 0];
    drag(&mut d, &[pos2(10., 45.), pos2(90., 45.), pos2(50., 45.)]);
    let out = d.render();
    assert_eq!(out[(20, 45)], out[(70, 45)]);
    assert!((145..=148).contains(&out[(20, 45)][2]));
}

#[test]
fn fast_eraser_drag_is_one_undo_and_branch_uses_unique_revision() {
    let mut d = sample();
    drag(&mut d, &[pos2(10., 20.), pos2(90., 20.)]);
    drag(&mut d, &[pos2(10., 60.), pos2(90., 60.)]);
    let marked = d.render();
    let marked_id = d.revision();
    d.tool = Tool::Eraser;
    drag(&mut d, &[pos2(40., 3.), pos2(40., 40.), pos2(40., 80.)]);
    let erased_id = d.revision();
    assert_eq!(d.render(), d.original);
    d.undo();
    assert_eq!(d.revision(), marked_id);
    assert_eq!(d.render(), marked);
    d.clear_ink();
    assert_ne!(d.revision(), erased_id);
    assert!(!d.can_redo());
    d.undo();
    d.redo();
    assert!(!d.has_ink());
}

#[test]
fn nested_crops_keep_pixel_coordinates_and_pencil_grain() {
    let mut d = sample();
    d.tool = Tool::Pencil;
    d.width = 6.;
    drag(&mut d, &[pos2(1., 31.), pos2(99., 31.)]);
    let before = d.render();
    assert_ne!(before[(50, 31)], before[(51, 31)]);
    d.tool = Tool::Crop;
    drag(&mut d, &[pos2(80., 70.), pos2(7., 4.)]);
    d.apply_crop();
    assert_eq!(d.dimensions(), (73, 66));
    d.tool = Tool::Crop;
    drag(&mut d, &[pos2(9., 9.), pos2(40., 40.)]);
    d.apply_crop();
    assert_eq!(
        d.render(),
        imageops::crop_imm(&before, 9, 9, 31, 31).to_image()
    );
    d.undo();
    d.undo();
    assert_eq!(d.render(), before);
    d.undo();
    assert_eq!(d.revision(), 0);
}

#[test]
fn guide_projection_remains_on_rotated_line_or_circle() {
    let guide = Measure {
        center: pos2(30., 40.),
        angle: 30_f32.to_radians(),
        radius: 20.,
    };
    let axis = Vec2::angled(guide.angle);
    let edge = guide.center + axis.rot90() * 39.;
    let snap = guide.snap(Guide::Ruler, edge).unwrap();
    let result = snap.project(edge + axis * 15. - axis.rot90() * 12.);
    assert!(result.distance(edge + axis * 15.) < 0.01);
    let arc = guide
        .snap(Guide::Protractor, guide.center + axis * 22.)
        .unwrap();
    assert!((arc.project(pos2(70., 70.)).distance(guide.center) - 20.).abs() < 0.01);
    let mut points = vec![guide.center + Vec2::X * 20.];
    let map = RectTransform::identity(Rect::from_min_size(Pos2::ZERO, vec2(100., 100.)));
    arc.append(&mut points, guide.center + Vec2::Y * 23., map);
    assert!(points.len() > 3);
    assert!(
        points
            .iter()
            .all(|p| (p.distance(guide.center) - 20.).abs() < 0.01)
    );
    assert!(guide.snap(Guide::Ruler, guide.center).is_none());
}

#[test]
fn original_size_is_one_pixel_on_scaled_displays() {
    let mut d = sample();
    let view = Rect::from_min_size(Pos2::ZERO, vec2(300., 200.));
    let map = d.map(view, 2.);
    assert_eq!(map.to().size(), vec2(50., 45.));
    d.set_zoom(12.);
    d.pan = vec2(10000., 10000.);
    assert_eq!(d.map(view, 2.).to().min, Pos2::ZERO);
    d.fit();
    assert_eq!(d.map(view, 2.), map);
    assert_eq!(d.render(), d.original);
}

#[test]
fn oversized_images_shrink_only_the_preview() {
    let ctx = egui::Context::default();
    for (width, height) in [(8192, 64), (32, 16384)] {
        let mut d = Document::new(RgbaImage::from_pixel(
            width,
            height,
            Rgba([16, 24, 32, 127]),
        ));
        let (x, y) = (width - 12, height - 12);
        drag(&mut d, &[pos2(x as f32, y as f32)]);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(820., 520.))),
            max_texture_side: Some(2048),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| d.ui(ui));
        });
        let [w, h] = d.texture.as_ref().unwrap().size();
        assert_eq!(w.max(h), 2048);
        assert_eq!(w * height as usize, h * width as usize);
        let output = d.render();
        assert_eq!(output.dimensions(), (width, height));
        assert_eq!(output[(x, y)], Rgba([224, 42, 48, 255]));
        assert_eq!(output[(0, 0)], Rgba([16, 24, 32, 127]));
        d.undo();
        assert_eq!(d.render(), d.original);
    }
}

#[test]
fn egui_events_reach_canvas_without_a_desktop() {
    let mut d = sample();
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(300., 200.));
    let press = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    let start = pos2(110., 100.);
    let end = pos2(190., 100.);
    for events in [
        vec![Event::PointerMoved(start)],
        vec![press(start, true)],
        vec![Event::PointerMoved(end)],
        vec![press(end, false)],
    ] {
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| d.ui(ui));
        });
    }
    assert_eq!(d.revision(), 1);
    assert_eq!(d.render()[(50, 45)], Rgba([224, 42, 48, 255]));
}
