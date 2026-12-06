use slint::{Color, Image, Rgba8Pixel, SharedPixelBuffer};

pub fn glass_image(
    (width, height): (u32, u32),
    [highlight, surface, base]: [Color; 3],
    stop: f32,
    radius: f32,
) -> Image {
    // Slint's software renderer paints gradient fills without clipping rounded corners.
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    for (y, row) in buffer
        .make_mut_slice()
        .chunks_exact_mut(width as usize)
        .enumerate()
    {
        let position = y as f32 / (height - 1) as f32;
        let color = if position < stop {
            surface.mix(&highlight, position / stop)
        } else {
            base.mix(&surface, (position - stop) / (1.0 - stop))
        };
        row.fill(Rgba8Pixel::new(
            color.red(),
            color.green(),
            color.blue(),
            color.alpha(),
        ));
    }
    round_corners(&mut buffer, radius);
    Image::from_rgba8(buffer)
}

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
