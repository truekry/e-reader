//! Bounded image decoding for local chapter images.
//!
//! Dimensions are read from the header first; images with a side above
//! [`MAX_IMAGE_SIDE`], more than [`MAX_IMAGE_PIXELS`] pixels, or above the
//! GPU texture limit are rejected before any pixel buffer is allocated.

use std::io::Cursor;

use crate::model::ReaderError;

/// Render on the chapter worker. SVG references must never access the host filesystem.
pub(crate) fn svg_png(bytes: &[u8]) -> Result<Vec<u8>, ReaderError> {
    use resvg::{tiny_skia, usvg};
    let invalid = || ReaderError::invalid_image("SVG");
    if bytes.len() > 2 * 1024 * 1024 {
        return Err(invalid());
    }
    // Accept plain SVG only: nested gzip streams and DTD entities are not needed
    // for book illustrations and could bypass the input limit.
    let svg = std::str::from_utf8(bytes).map_err(|_| invalid())?;
    if svg.to_ascii_lowercase().contains("<!doctype") {
        return Err(invalid());
    }
    let mut resolvers = usvg::Resolvers::default();
    resolvers.image_href.resolve_string = Box::new(|_, _, _| None);
    resolvers.image_href.resolve_data = Box::new(|_, _, _, _| None);
    let options = usvg::Options {
        max_depth: 64,
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_str(svg, &options, &resolvers).map_err(|_| invalid())?;
    let size = tree.size().to_int_size();
    let (w, h) = (size.width(), size.height());
    if w > MAX_IMAGE_SIDE || h > MAX_IMAGE_SIDE || u64::from(w) * u64::from(h) > MAX_IMAGE_PIXELS {
        return Err(invalid());
    }
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or_else(invalid)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    let mut png = Vec::new();
    let mut rgba = pixmap.take();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha = pixel[3] as u16;
        if alpha > 0 && alpha < 255 {
            for value in &mut pixel[..3] {
                *value = ((*value as u16 * 255) / alpha) as u8;
            }
        }
    }
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut png),
        &rgba,
        w,
        h,
        image::ExtendedColorType::Rgba8,
    )
    .map_err(|_| invalid())?;
    Ok(png)
}

/// Maximum width/height of an accepted image in pixels.
pub(crate) const MAX_IMAGE_SIDE: u32 = 4096;
/// Maximum number of pixels of an accepted image.
pub(crate) const MAX_IMAGE_PIXELS: u64 = 8_000_000;

pub(crate) struct DecodedImage {
    pub width: u32,
    pub height: u32,
    /// RGBA8, unmultiplied, `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

/// Decode `bytes` as PNG/JPEG if it passes the size limits.
///
/// `max_side` is an additional limit (e.g. the GPU texture limit); the
/// effective side limit is `min(max_side, MAX_IMAGE_SIDE)`.
pub(crate) fn decode_image_limited(
    bytes: &[u8],
    max_side: u32,
) -> Result<DecodedImage, ReaderError> {
    let max_side = max_side.min(MAX_IMAGE_SIDE);
    if max_side == 0 {
        return Err(ReaderError::limit("image side"));
    }

    // 1. Read only the header dimensions; nothing is allocated for pixels yet.
    let probe = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| ReaderError::invalid_image("image"))?;
    let (width, height) = probe
        .into_dimensions()
        .map_err(|_| ReaderError::invalid_image("image"))?;
    if width == 0 || height == 0 {
        return Err(ReaderError::invalid_image("image"));
    }
    if width > max_side
        || height > max_side
        || u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS
    {
        return Err(ReaderError::limit(format!(
            "{MAX_IMAGE_SIDE} px / {MAX_IMAGE_PIXELS} pixels"
        )));
    }

    // 2. Decode with strict dimension and allocation limits as a second guard.
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(max_side);
    limits.max_image_height = Some(max_side);
    limits.max_alloc = Some(MAX_IMAGE_PIXELS * 4 + 4 * 1024 * 1024);
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| ReaderError::invalid_image("image"))?;
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|_| ReaderError::invalid_image("image"))?;
    let rgba = decoded.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w != width
        || h != height
        || w > max_side
        || h > max_side
        || u64::from(w) * u64::from(h) > MAX_IMAGE_PIXELS
    {
        return Err(ReaderError::invalid_image("image"));
    }

    Ok(DecodedImage {
        width: w,
        height: h,
        rgba: rgba.into_raw(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ErrorKind;
    use crate::sample::{sample_book, SAMPLE_IMAGE};

    #[test]
    fn local_svg_is_bounded() {
        let bytes = svg_png(br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="red"/></svg>"#).unwrap();
        assert_eq!(
            &decode_image_limited(&bytes, 4).unwrap().rgba[..4],
            &[255, 0, 0, 255]
        );
        assert!(svg_png(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="9000" height="9000"/>"#
        )
        .is_err());
        // External, data and recursive references never load or hang.
        let refs = br##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">
            <image href="file:///C:/Windows/win.ini" width="4" height="4"/>
            <image href="data:image/png;base64,AAAA" width="4" height="4"/>
            <use href="#loop" id="loop"/>
        </svg>"##;
        assert!(svg_png(refs).is_ok());
        let deep = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">{}{}</svg>"#,
            "<g>".repeat(80),
            "</g>".repeat(80)
        );
        assert!(svg_png(deep.as_bytes()).is_err());
        assert!(svg_png(b"<!DOCTYPE svg [<!ENTITY a 'x'>]><svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'/>").is_err());
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in bytes {
            crc ^= u32::from(b);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    /// Real sample PNG whose IHDR width/height are patched (CRC fixed up) so
    /// header probing reports the requested dimensions.
    fn png_with_dimensions(width: u32, height: u32) -> Vec<u8> {
        let book = sample_book();
        let mut bytes = book
            .resource(SAMPLE_IMAGE)
            .expect("sample image")
            .data
            .clone();
        bytes[16..20].copy_from_slice(&width.to_be_bytes());
        bytes[20..24].copy_from_slice(&height.to_be_bytes());
        let crc = crc32(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&crc.to_be_bytes());
        bytes
    }

    #[test]
    fn decodes_valid_sample_image() {
        let book = sample_book();
        let bytes = &book.resource(SAMPLE_IMAGE).expect("sample image").data;
        let decoded = decode_image_limited(bytes, 8192).expect("decode sample png");
        assert_eq!((decoded.width, decoded.height), (96, 48));
        assert_eq!(decoded.rgba.len(), 96 * 48 * 4);
    }

    #[test]
    fn rejects_side_above_limit_before_decode() {
        let err = decode_image_limited(&png_with_dimensions(5000, 10), 8192)
            .err()
            .unwrap();
        assert_eq!(err.kind, ErrorKind::LimitExceeded);
        let err = decode_image_limited(&png_with_dimensions(4097, 1), 8192)
            .err()
            .unwrap();
        assert_eq!(err.kind, ErrorKind::LimitExceeded);
        let err = decode_image_limited(&png_with_dimensions(1, 4097), 8192)
            .err()
            .unwrap();
        assert_eq!(err.kind, ErrorKind::LimitExceeded);
    }

    #[test]
    fn rejects_pixel_count_above_limit() {
        // Each side <= 4096, but 4096 * 2048 = 8_388_608 > 8_000_000.
        let err = decode_image_limited(&png_with_dimensions(4096, 2048), 8192)
            .err()
            .unwrap();
        assert_eq!(err.kind, ErrorKind::LimitExceeded);
        // 4000 * 2000 = 8_000_000 is exactly at the pixel limit, so the header
        // check passes; decoding then fails because the pixel data does not match.
        let err = decode_image_limited(&png_with_dimensions(4000, 2000), 8192)
            .err()
            .unwrap();
        assert_ne!(err.kind, ErrorKind::LimitExceeded);
    }

    #[test]
    fn rejects_side_above_gpu_texture_limit() {
        let book = sample_book();
        let bytes = &book.resource(SAMPLE_IMAGE).expect("sample image").data;
        let err = decode_image_limited(bytes, 32).err().unwrap();
        assert_eq!(err.kind, ErrorKind::LimitExceeded);
    }

    #[test]
    fn rejects_garbage_and_truncated_data() {
        assert!(decode_image_limited(b"not an image", 4096).is_err());
        assert!(decode_image_limited(&[], 4096).is_err());
        let book = sample_book();
        let bytes = &book.resource(SAMPLE_IMAGE).expect("sample image").data;
        let truncated = &bytes[..bytes.len() / 2];
        assert!(decode_image_limited(truncated, 4096).is_err());
    }
}
