//! The account's photo before it goes up: what the server will take (PNG, JPEG or WebP, at most 8 MB), and the preview
//! of what will be kept: the picture's centre square.

use eframe::egui::ColorImage;
use image::{ImageFormat, ImageReader, Limits};

/// What a photo may weigh (the server's `PHOTO_MAX`).
pub const MAX: usize = 8 << 20;
/// The side of the preview.
const SIDE: u32 = 256;

pub const TOO_BIG: &str = "La foto pesa más de 8 MB. Elige una más liviana.";
pub const NOT_IMAGE: &str = "Esa imagen no se puede usar: tiene que ser PNG, JPEG o WebP.";
pub const UNREADABLE: &str = "Esa imagen no se puede leer. Puede estar dañada.";
/// The server doesn't have it yet.
pub const NOT_YET: &str = "Cambiar la foto todavía no está disponible en este servidor.";

/// The picture's centre square as it will look, or why it can't be used, said for a person.
pub fn preview(bytes: &[u8]) -> Result<ColorImage, &'static str> {
    if bytes.len() > MAX {
        return Err(TOO_BIG);
    }
    let format = image::guess_format(bytes).map_err(|_| NOT_IMAGE)?;
    if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP) {
        return Err(NOT_IMAGE);
    }
    let mut reader = ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    limits.max_alloc = Some(512 << 20);
    reader.limits(limits);
    let img = reader.decode().map_err(|_| UNREADABLE)?;
    let side = img.width().min(img.height());
    if side == 0 {
        return Err(UNREADABLE);
    }
    let square = img
        .crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side)
        .resize_exact(SIDE, SIDE, image::imageops::FilterType::Triangle)
        .to_rgba8();
    Ok(ColorImage::from_rgba_unmultiplied([SIDE as usize, SIDE as usize], &square))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(vec![]);
        image::RgbImage::new(w, h).write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_picture_becomes_its_square() {
        assert_eq!(preview(&png(400, 90)).unwrap().size, [256, 256]);
    }

    #[test]
    fn what_cant_be_used_says_why() {
        assert_eq!(preview(b"hola").unwrap_err(), NOT_IMAGE);
        assert_eq!(preview(b"GIF89a\x01\x00\x01\x00").unwrap_err(), NOT_IMAGE);
        assert_eq!(preview(&png(40, 40)[..30]).unwrap_err(), UNREADABLE);
        assert_eq!(preview(&vec![0u8; MAX + 1]).unwrap_err(), TOO_BIG);
        for s in [TOO_BIG, NOT_IMAGE, UNREADABLE, NOT_YET] {
            assert!(!s.contains('—') && !s.contains('–'), "{s}");
        }
    }
}
