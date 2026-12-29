//! Still images. Animated PNG/WebP and multipage formats go to the specialist worker.
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Write};
use std::path::Path;

use image::codecs::{
    ico::{IcoEncoder, IcoFrame},
    jpeg::JpegEncoder,
    png::PngDecoder,
    pnm::{PnmEncoder, PnmSubtype, SampleEncoding},
    webp::WebPDecoder,
};
use image::imageops::{self, FilterType::Lanczos3};
use image::metadata::Orientation;
use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageError, ImageFormat, ImageReader,
    ImageResult, Limits, Rgb, RgbImage, RgbaImage,
};
use serde_json::Value;

const MAX_PIXELS: u64 = 120_000_000;
const INVALID: &str = "Не вдалося прочитати зображення. Перевірте його формат і вміст.";
const LARGE: &str = "Зображення завелике для обробки.";
const WRITE_ERROR: &str = "Неможливо створити файл. Змініть папку збереження.";

fn input_format(src: &Path) -> Option<ImageFormat> {
    Some(
        match src.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" | "jfif" | "jpe" => ImageFormat::Jpeg,
            "png" => ImageFormat::Png,
            "webp" => ImageFormat::WebP,
            "bmp" => ImageFormat::Bmp,
            "ico" => ImageFormat::Ico,
            "tga" => ImageFormat::Tga,
            "ppm" | "pgm" | "pbm" | "pnm" => ImageFormat::Pnm,
            "qoi" => ImageFormat::Qoi,
            _ => return None,
        },
    )
}

fn output_format(target: &str) -> Option<ImageFormat> {
    match target {
        "jpg" | "png" | "gif" | "bmp" | "tiff" | "ico" | "tga" | "ppm" | "pgm" | "pbm" | "qoi" => {
            ImageFormat::from_extension(target)
        }
        _ => None,
    }
}

fn is_still(src: &Path, format: ImageFormat) -> ImageResult<bool> {
    let file = || File::open(src).map(BufReader::new);
    match format {
        ImageFormat::Png => Ok(!PngDecoder::with_limits(file()?, Limits::default())?.is_apng()?),
        ImageFormat::WebP => Ok(!WebPDecoder::new(file()?)?.has_animation()),
        _ => Ok(true),
    }
}

pub fn supported(src: &Path, target: &str) -> bool {
    output_format(target).is_some()
        && input_format(src).is_some_and(|format| is_still(src, format).unwrap_or(false))
}

fn write_error(err: io::Error) -> String {
    match err.kind() {
        io::ErrorKind::StorageFull => "На диску немає вільного місця.",
        _ => WRITE_ERROR,
    }
    .into()
}

// A white matte is required by JPEG and other opaque output formats.
fn flatten(img: RgbaImage) -> RgbImage {
    RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let [r, g, b, a] = img.get_pixel(x, y).0;
        let alpha = u16::from(a);
        Rgb([r, g, b].map(|v| ((u16::from(v) * alpha + 255 * (255 - alpha) + 127) / 255) as u8))
    })
}

fn resize(mut img: DynamicImage, w: u32, h: u32) -> DynamicImage {
    if (img.width(), img.height()) == (w, h) {
        return img;
    }
    // Filter premultiplied colors to keep hidden RGB values out of translucent edges.
    if let Some(rgba) = img.as_mut_rgba8() {
        for p in rgba.pixels_mut() {
            let a = u16::from(p[3]);
            for v in &mut p.0[..3] {
                *v = ((u16::from(*v) * a + 127) / 255) as u8;
            }
        }
    }
    let mut result = img.resize_exact(w, h, Lanczos3);
    if let Some(rgba) = result.as_mut_rgba8() {
        for p in rgba.pixels_mut() {
            let a = u16::from(p[3]);
            if a != 0 {
                for v in &mut p.0[..3] {
                    *v = ((u16::from(*v) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
    }
    result
}

fn write_icon(img: DynamicImage, out: &mut BufWriter<File>) -> ImageResult<()> {
    let ratio = 256.0 / f64::from(img.width().max(img.height()));
    let fit = |n: u32| (f64::from(n) * ratio).round().max(1.0) as u32;
    let (w, h) = (fit(img.width()), fit(img.height()));
    let scaled = resize(img, w, h).into_rgba8();
    let mut square = RgbaImage::new(256, 256);
    imageops::replace(
        &mut square,
        &scaled,
        (256 - w) as i64 / 2,
        (256 - h) as i64 / 2,
    );
    let square = DynamicImage::ImageRgba8(square);
    let mut frames = Vec::new();
    for size in [16, 24, 32, 48, 64, 128, 256] {
        let frame = resize(square.clone(), size, size);
        frames.push(IcoFrame::as_png(
            frame.as_bytes(),
            size,
            size,
            ExtendedColorType::Rgba8,
        )?);
    }
    IcoEncoder::new(out).encode_images(&frames)
}

fn encode(
    img: DynamicImage,
    out: &mut BufWriter<File>,
    format: ImageFormat,
    target: &str,
    quality: u8,
) -> ImageResult<()> {
    match format {
        ImageFormat::Jpeg => img.write_with_encoder(JpegEncoder::new_with_quality(out, quality)),
        ImageFormat::Ico => write_icon(img, out),
        ImageFormat::Pnm => {
            let binary = SampleEncoding::Binary;
            let encoder = PnmEncoder::new(out);
            if target == "ppm" {
                return img.write_with_encoder(encoder.with_subtype(PnmSubtype::Pixmap(binary)));
            }
            let mut gray = img.into_luma8();
            let subtype = if target == "pbm" {
                // imageops::dither visits a horizontal neighbor, even on a one-pixel row.
                if gray.width() > 1 {
                    imageops::dither(&mut gray, &imageops::BiLevel);
                }
                for v in gray.as_mut() {
                    *v = u8::from(*v >= 128);
                }
                PnmSubtype::Bitmap(binary)
            } else {
                PnmSubtype::Graymap(binary)
            };
            gray.write_with_encoder(encoder.with_subtype(subtype))
        }
        _ => img.write_to(out, format),
    }
}

pub fn convert(
    src: &Path,
    dst: &Path,
    target: &str,
    options: &Value,
    progress: &mut dyn FnMut(u8),
) -> Result<String, String> {
    let input = input_format(src).ok_or(INVALID)?;
    let output = output_format(target).ok_or("Для цього файлу формат недоступний.")?;
    let mut reader = ImageReader::open(src).map_err(|_| "Немає доступу до вхідного файлу.")?;
    reader.set_format(input);
    let mut decoder = reader.into_decoder().map_err(|_| INVALID)?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 {
        return Err(INVALID.into());
    }
    if u64::from(w) * u64::from(h) > MAX_PIXELS || decoder.total_bytes() > 512 << 20 {
        return Err(LARGE.into());
    }
    let scale = options["scale"].as_u64().unwrap_or(100).clamp(25, 200);
    let scaled = |n: u32| {
        (f64::from(n) * scale as f64 / 100.)
            .round_ties_even()
            .max(1.) as u32
    };
    if u64::from(scaled(w)) * u64::from(scaled(h)) > MAX_PIXELS {
        return Err("Після масштабування зображення завелике.".into());
    }
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder).map_err(|_| INVALID)?;
    progress(35);
    img.apply_orientation(orientation);
    let img = if img.color().has_alpha() {
        if matches!(
            output,
            ImageFormat::Jpeg | ImageFormat::Bmp | ImageFormat::Pnm
        ) {
            DynamicImage::ImageRgb8(flatten(img.into_rgba8()))
        } else {
            DynamicImage::ImageRgba8(img.into_rgba8())
        }
    } else {
        DynamicImage::ImageRgb8(img.into_rgb8())
    };
    let (w, h) = (scaled(img.width()), scaled(img.height()));
    let img = resize(img, w, h);
    progress(65);
    let quality = options["quality"].as_u64().unwrap_or(90).clamp(10, 100) as u8;
    let mut out = BufWriter::new(File::create_new(dst).map_err(write_error)?);
    let result = encode(img, &mut out, output, target, quality)
        .and_then(|()| out.flush().map_err(ImageError::IoError));
    drop(out);
    if let Err(err) = result {
        let _ = fs::remove_file(dst);
        return Err(match err {
            ImageError::IoError(e) => write_error(e),
            ImageError::Limits(_) => LARGE.into(),
            _ => "Не вдалося зберегти зображення у вибраному форматі.".into(),
        });
    }
    progress(99);
    Ok(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageEncoder, Rgba};
    use serde_json::json;
    use std::path::PathBuf;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("ferro-pictures-{}-{name}", std::process::id()))
    }

    #[test]
    fn animation_and_specialist_formats_are_delegated() {
        for ext in ["gif", "apng", "tif", "tiff", "heic", "svg", "nef"] {
            assert!(!supported(&temp(&format!("in.{ext}")), "png"));
        }
        for target in ["webp", "heic", "avif", "pdf", "mp4"] {
            assert!(!supported(&temp("in.jpg"), target));
        }
        // An animation can have an ordinary .png extension.
        let path = temp("animated.png");
        let mut png = Vec::new();
        RgbImage::new(3, 2)
            .write_to(&mut io::Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        // acTL: one frame, infinite plays, CRC.
        png.splice(33..33, *b"\0\0\0\x08acTL\0\0\0\x01\0\0\0\0\xb4\x2d\xe9\xa0");
        fs::write(&path, png).unwrap();
        assert!(!supported(&path, "tiff"));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn applies_exif_rotation_and_matches_even_rounding() {
        let src = temp("обертання.JPG");
        let dst = temp("rotated.png");
        let mut data = Vec::new();
        let mut encoder = JpegEncoder::new(&mut data);
        let exif = b"II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        encoder.set_exif_metadata(exif.to_vec()).unwrap();
        encoder.encode_image(&RgbImage::new(205, 80)).unwrap();
        fs::write(&src, data).unwrap();
        assert!(supported(&src, "png"));
        convert(&src, &dst, "png", &json!({"scale":50}), &mut |_| {}).unwrap();
        assert_eq!(image::image_dimensions(&dst).unwrap(), (40, 102));
        fs::remove_file(src).unwrap();
        fs::remove_file(dst).unwrap();
    }

    #[test]
    fn still_outputs_are_decodable_and_respect_transparency() {
        let src = temp("in.png");
        let mut rgba = RgbaImage::from_pixel(11, 5, Rgba([230, 123, 19, 0]));
        rgba.put_pixel(2, 1, Rgba([0, 128, 255, 128]));
        rgba.save(&src).unwrap();
        for target in [
            "jpg", "gif", "bmp", "tiff", "ico", "tga", "ppm", "pgm", "pbm", "qoi",
        ] {
            let dst = temp(&format!("out.{target}"));
            assert!(supported(&src, target));
            convert(&src, &dst, target, &Value::Null, &mut |_| {}).unwrap();
            let im = image::open(&dst).unwrap().into_rgba8();
            if target == "ico" {
                assert_eq!(im.dimensions(), (256, 256));
                assert_eq!(im.get_pixel(0, 0)[3], 0);
            } else {
                assert_eq!(im.dimensions(), (11, 5));
                if matches!(target, "bmp" | "ppm") {
                    assert_eq!(im.get_pixel(0, 0).0, [255; 4]);
                    assert_eq!(im.get_pixel(2, 1).0, [127, 191, 255, 255]);
                } else if matches!(target, "tga" | "tiff" | "qoi") {
                    assert_eq!(im, rgba);
                }
            }
            fs::remove_file(dst).unwrap();
        }
        fs::remove_file(src).unwrap();
    }

    #[test]
    fn honors_jpeg_quality_and_never_overwrites() {
        let src = temp("quality.png");
        RgbImage::from_fn(128, 128, |x, y| Rgb([x as u8, y as u8, (x * y) as u8]))
            .save(&src)
            .unwrap();
        let mut sizes = Vec::new();
        for quality in [25, 95] {
            let dst = temp(&format!("q{quality}.jpg"));
            convert(&src, &dst, "jpg", &json!({"quality":quality}), &mut |_| {}).unwrap();
            let bytes = fs::read(&dst).unwrap();
            sizes.push(bytes.len());
            assert!(convert(&src, &dst, "jpg", &Value::Null, &mut |_| {}).is_err());
            assert_eq!(fs::read(&dst).unwrap(), bytes);
            fs::remove_file(dst).unwrap();
        }
        assert!(sizes[1] > sizes[0]);
        fs::remove_file(src).unwrap();
    }
}
