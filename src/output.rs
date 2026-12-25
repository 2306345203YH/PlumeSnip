use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, Rgb, RgbImage, RgbaImage, codecs::jpeg::JpegEncoder};
use std::io::{Cursor, Write};
use std::path::Path;
use tempfile::NamedTempFile;

mod print;
mod shell;

pub use print::print;
pub use shell::{mail, open_with, share, shutdown};

pub fn save(img: &RgbaImage, path: &Path) -> Result<(), String> {
    write_image(img, path, None)
}

pub fn save_with_url(img: &RgbaImage, path: &Path, url: &str) -> Result<(), String> {
    write_image(img, path, Some(url))
}

fn write_image(img: &RgbaImage, path: &Path, url: Option<&str>) -> Result<(), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .ok_or("请选择图片格式")?
        .to_ascii_lowercase();
    let parent = path.parent().ok_or("无效的保存路径")?;
    // Only replace an existing capture after the entire image has been written.
    let mut file = NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    let mut out = std::io::BufWriter::new(file.as_file_mut());
    match ext.as_str() {
        "png" => img.write_to(&mut out, ImageFormat::Png),
        "gif" => img.write_to(&mut out, ImageFormat::Gif),
        "bmp" => img.write_to(&mut out, ImageFormat::Bmp),
        "jpg" | "jpeg" => JpegEncoder::new_with_quality(&mut out, 95).encode_image(&on_white(img)),
        "mht" | "mhtml" => write_archive(&mut out, img, url),
        _ => return Err(format!("暂不支持 .{ext} 格式")),
    }
    .map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())?;
    drop(out);
    file.persist(path).map_err(|e| e.error.to_string())?;
    Ok(())
}

// JPEG and printer DCs cannot represent the transparent part of a free-form snip.
fn on_white(img: &RgbaImage) -> RgbImage {
    RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let [r, g, b, a] = img.get_pixel(x, y).0;
        Rgb([r, g, b].map(|c| 255 - (((255 - c) as u16 * a as u16 + 127) / 255) as u8))
    })
}

fn write_archive(
    out: &mut impl Write,
    img: &RgbaImage,
    url: Option<&str>,
) -> image::ImageResult<()> {
    let mut html = String::from(
        "<!doctype html><meta charset=\"utf-8\"><title>截图</title><img src=\"shot.png\" alt=\"截图\">",
    );
    if let Some(url) = url {
        let escaped = url
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        html.push_str(&format!("<p>{escaped}</p>"));
    }
    let mut png = Cursor::new(Vec::new());
    img.write_to(&mut png, ImageFormat::Png)?;
    out.write_all(
        b"MIME-Version: 1.0\r\nContent-Type: multipart/related; type=\"text/html\"; boundary=\"plumesnip-part\"\r\n\r\n",
    )?;
    for (mime, name, bytes) in [
        ("text/html; charset=utf-8", "shot.htm", html.as_bytes()),
        ("image/png", "shot.png", png.get_ref().as_slice()),
    ] {
        write!(
            out,
            "--plumesnip-part\r\nContent-Type: {mime}\r\nContent-Location: file:///shot/{name}\r\nContent-Transfer-Encoding: base64\r\n\r\n"
        )?;
        for line in STANDARD.encode(bytes).as_bytes().chunks(76) {
            out.write_all(line)?;
            out.write_all(b"\r\n")?;
        }
    }
    out.write_all(b"--plumesnip-part--\r\n")?;
    Ok(())
}

#[cfg(test)]
mod tests;
