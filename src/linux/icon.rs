//! A program's own icon, for when there's no logo.

use image::RgbaImage;
use popup::around;

pub fn of_program(path: &str) -> Option<RgbaImage> {
    let name = crate::sound::logo_of(path)?;
    let (wide, high, dots) = around::picture(&name, 64)?;
    RgbaImage::from_raw(wide, high, dots)
}
