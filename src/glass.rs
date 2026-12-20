use slint::{Rgba8Pixel, SharedPixelBuffer};

pub fn round_corners(buffer: &mut SharedPixelBuffer<Rgba8Pixel>, radius: f32) {
    let width = buffer.width();
    let height = buffer.height();
    for (row, line) in buffer
        .make_mut_slice()
        .chunks_exact_mut(width as usize)
        .enumerate()
    {
        let y = row as f32 + 0.5;
        let dy = radius - y.min(height as f32 - y);
        if dy <= 0.0 {
            continue;
        }
        for (column, pixel) in line.iter_mut().enumerate() {
            let x = column as f32 + 0.5;
            let dx = radius - x.min(width as f32 - x);
            if dx > 0.0 {
                let coverage = (radius + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
                pixel.a = (f32::from(pixel.a) * coverage).round() as u8;
            }
        }
    }
}
