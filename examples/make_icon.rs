//! Draws the app's icon: three sliders on a dark tile. Writes assets/icon.png and assets/icon.ico.
use image::{ImageFormat, Rgba, RgbaImage};
use std::io::Cursor;

/// How high each slider is, and where its knob is.
const THREE: [(f32, f32); 3] = [(0.29, 0.62), (0.5, 0.36), (0.71, 0.7)];
/// Small ones only have room for two.
const TWO: [(f32, f32); 2] = [(0.34, 0.66), (0.67, 0.36)];

fn draw(size: usize) -> RgbaImage {
    let small = size <= 24;
    let (sliders, half, knob, edge): (&[(f32, f32)], _, _, _) = if small { (&TWO, 0.055, 0.135, 0.16) } else { (&THREE, 0.026, 0.078, 0.2) };
    RgbaImage::from_fn(size as u32, size as u32, |px, py| {
        let mut sum = [0f32; 4];
        for i in 0..64 {
            let (x, y) = ((px as f32 + (i % 8) as f32 / 8.0 + 0.0625) / size as f32, (py as f32 + (i / 8) as f32 / 8.0 + 0.0625) / size as f32);
            let r = 0.225;
            let (dx, dy) = (((x - 0.5).abs() - 0.5 + r).max(0.0), ((y - 0.5).abs() - 0.5 + r).max(0.0));
            if dx.hypot(dy) > r {
                continue;
            }
            let mut colour = [0, 1, 2].map(|c| [43.0, 47.0, 51.0][c] * (1.0 - y) + [23.0, 25.0, 27.0][c] * y);
            for (line, at) in sliders {
                let along = x.clamp(edge, 1.0 - edge);
                if (x - along).hypot(y - line) <= half {
                    colour = if x < *at { [75.0, 143.0, 245.0] } else { [82.0, 87.0, 92.0] };
                }
                if (x - at).hypot(y - line) <= knob {
                    colour = [246.0; 3];
                }
            }
            (0..3).for_each(|c| sum[c] += colour[c]);
            sum[3] += 1.0;
        }
        let whole = |c: usize| if sum[3] > 0.0 { (sum[c] / sum[3]).round() as u8 } else { 0 };
        Rgba([whole(0), whole(1), whole(2), (sum[3] * 255.0 / 64.0) as u8])
    })
}

fn main() {
    draw(256).save("assets/icon.png").unwrap();
    let sizes = [16usize, 24, 32, 48, 64, 128, 256];
    let pictures: Vec<Vec<u8>> = sizes.iter().map(|s| { let mut to = Cursor::new(Vec::new()); draw(*s).write_to(&mut to, ImageFormat::Png).unwrap(); to.into_inner() }).collect();
    let mut file = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut at = 6 + 16 * sizes.len();
    for (size, data) in sizes.iter().zip(&pictures) {
        file.extend([*size as u8, *size as u8, 0, 0, 1, 0, 32, 0]);
        file.extend((data.len() as u32).to_le_bytes());
        file.extend((at as u32).to_le_bytes());
        at += data.len();
    }
    pictures.iter().for_each(|p| file.extend(p));
    std::fs::write("assets/icon.ico", file).unwrap();
}
