use anyhow::{Context, Result};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView};
use std::io::Cursor;

pub struct EncodedPhoto {
    pub thumb_webp: Vec<u8>,
    pub full_webp: Vec<u8>,
}

/// Decodes an uploaded image, strips EXIF by re-encoding, and produces
/// a cover-cropped 800x800 Q85 JPEG thumbnail + a max-2400px Q85 JPEG full image.
pub fn process_photo_to_webp(raw_bytes: &[u8]) -> Result<EncodedPhoto> {
    let img = image::load_from_memory(raw_bytes).context("Unsupported or corrupt image")?;

    let thumb = make_square_thumb(&img, 800);
    let full = make_bounded_full(&img, 2400);

    Ok(EncodedPhoto {
        thumb_webp: encode_jpeg(&thumb, 85)?,
        full_webp: encode_jpeg(&full, 85)?,
    })
}

fn make_square_thumb(img: &DynamicImage, size: u32) -> DynamicImage {
    let (w, h) = img.dimensions();
    let side = w.min(h);
    let x = (w - side) / 2;
    let y = (h - side) / 2;
    img.crop_imm(x, y, side, side)
        .resize_exact(size, size, FilterType::Lanczos3)
}

fn make_bounded_full(img: &DynamicImage, max_edge: u32) -> DynamicImage {
    let (w, h) = img.dimensions();
    if w <= max_edge && h <= max_edge {
        img.clone()
    } else {
        img.resize(max_edge, max_edge, FilterType::Lanczos3)
    }
}

fn encode_jpeg(img: &DynamicImage, quality: u8) -> Result<Vec<u8>> {
    let rgb = img.to_rgb8();
    let mut buf = Cursor::new(Vec::new());
    let mut encoder = JpegEncoder::new_with_quality(&mut buf, quality);
    encoder
        .encode_image(&rgb)
        .context("Failed encoding JPEG")?;
    Ok(buf.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageFormat;

    #[test]
    fn converts_png_to_square_thumb_and_full_jpeg() {
        let img = DynamicImage::new_rgb8(1200, 800);
        let mut raw = Cursor::new(Vec::new());
        img.write_to(&mut raw, ImageFormat::Png).unwrap();

        let encoded = process_photo_to_webp(&raw.into_inner()).unwrap();
        let thumb = image::load_from_memory(&encoded.thumb_webp).unwrap();
        let full = image::load_from_memory(&encoded.full_webp).unwrap();
        assert_eq!(thumb.dimensions(), (800, 800));
        assert_eq!(full.dimensions(), (1200, 800));
        // JPEG magic bytes FF D8
        assert_eq!(&encoded.thumb_webp[..2], &[0xFF, 0xD8]);
    }
}
