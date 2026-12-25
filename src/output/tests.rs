use super::*;
use image::Rgba;
use std::fs;

fn snippet() -> RgbaImage {
    RgbaImage::from_fn(32, 24, |x, y| {
        if x < y {
            Rgba([0, 0, 0, 0])
        } else {
            Rgba([32, 96, 240, 255])
        }
    })
}

#[test]
fn raster_exports_round_trip() {
    let folder = tempfile::tempdir().unwrap();
    let img = snippet();
    for ext in ["PNG", "gif", "bmp", "jpg", "jpeg"] {
        let path = folder.path().join(format!("截图 01.{ext}"));
        save(&img, &path).unwrap();
        let decoded = image::open(&path).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), img.dimensions());
        if ext.starts_with('j') {
            assert!(decoded.get_pixel(0, 23).0[..3].iter().all(|c| *c > 245));
            assert!(decoded.get_pixel(31, 0).0[2] > 225);
        } else {
            assert_eq!(decoded.get_pixel(0, 23).0[3], 0, "{ext}");
            assert_eq!(decoded.get_pixel(31, 0), img.get_pixel(31, 0), "{ext}");
        }
    }
}

#[test]
fn mht_contains_only_requested_source_and_embedded_png() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("截图.mht");
    let img = snippet();
    for url in [None, Some("https://example.org/?a=1&b=<script>")] {
        match url {
            None => save(&img, &path).unwrap(),
            Some(source) => save_with_url(&img, &path, source).unwrap(),
        }
        let archive = fs::read_to_string(&path).unwrap();
        assert!(archive.ends_with("--plumesnip-part--\r\n"));
        let parts: Vec<_> = archive.split("--plumesnip-part").collect();
        assert_eq!(parts.len(), 4);
        let decode = |part: &str| {
            let body = part.split_once("\r\n\r\n").unwrap().1;
            assert!(body.lines().all(|line| line.len() <= 76));
            STANDARD.decode(body.replace("\r\n", "")).unwrap()
        };
        let html = String::from_utf8(decode(parts[1])).unwrap();
        assert!(html.contains("src=\"shot.png\""));
        assert!(parts[2].contains("Content-Location: file:///shot/shot.png"));
        assert_eq!(
            html.contains("example.org/?a=1&amp;b=&lt;script&gt;"),
            url.is_some()
        );
        assert!(!html.contains("<script>"));
        assert_eq!(
            image::load_from_memory(&decode(parts[2]))
                .unwrap()
                .to_rgba8(),
            img
        );
    }
}

#[test]
fn failed_export_preserves_existing_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("已有文件.txt");
    fs::write(&path, "original").unwrap();
    assert!(save(&snippet(), &path).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "original");
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}
