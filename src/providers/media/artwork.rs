use std::sync::mpsc::Sender;

use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapBounds, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat,
    BitmapTransform, ColorManagementMode, ExifOrientationMode, PixelDataProvider,
};
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties as Properties;
use windows::Storage::Streams::IRandomAccessStreamWithContentType;
use windows::core::AgileReference;

use super::{Cancel, Message, Pixels};

const SIDE: u32 = 64;
const MAX_STREAM_BYTES: u64 = 8 * 1024 * 1024;
const MAX_SOURCE_PIXELS: u64 = 4 * 1024 * 1024;

pub(super) fn open(properties: &Properties, id: u64, sender: &Sender<Message>) -> Option<Cancel> {
    let operation = properties.Thumbnail().ok()?.OpenReadAsync().ok()?;
    let events = sender.clone();
    operation
        .when(move |result| {
            let stream = result.and_then(|stream| AgileReference::new(&stream));
            let _ = events.send(Message::ArtworkOpened(id, stream));
        })
        .ok()?;
    Some(Box::new(move || {
        let _ = operation.Cancel();
    }))
}

pub(super) fn decoder(
    stream: &IRandomAccessStreamWithContentType,
    id: u64,
    sender: &Sender<Message>,
) -> Option<Cancel> {
    let size = stream.Size().ok()?;
    if size == 0 || size > MAX_STREAM_BYTES {
        return None;
    }
    let operation = BitmapDecoder::CreateAsync(stream).ok()?;
    let events = sender.clone();
    operation
        .when(move |result| {
            let _ = events.send(Message::ArtworkDecoder(id, result));
        })
        .ok()?;
    Some(Box::new(move || {
        let _ = operation.Cancel();
    }))
}

pub(super) fn pixels(decoder: &BitmapDecoder, id: u64, sender: &Sender<Message>) -> Option<Cancel> {
    let width = decoder.PixelWidth().ok()?;
    let height = decoder.PixelHeight().ok()?;
    let short_side = width.min(height);
    if short_side == 0
        || u64::from(width) * u64::from(height) > MAX_SOURCE_PIXELS
        || width.max(height) / short_side > 16
    {
        return None;
    }
    let scaled_width = (u64::from(width) * u64::from(SIDE) / u64::from(short_side)) as u32;
    let scaled_height = (u64::from(height) * u64::from(SIDE) / u64::from(short_side)) as u32;
    let transform = BitmapTransform::new().ok()?;
    transform.SetScaledWidth(scaled_width).ok()?;
    transform.SetScaledHeight(scaled_height).ok()?;
    transform
        .SetInterpolationMode(BitmapInterpolationMode::Fant)
        .ok()?;
    transform
        .SetBounds(BitmapBounds {
            X: (scaled_width - SIDE) / 2,
            Y: (scaled_height - SIDE) / 2,
            Width: SIDE,
            Height: SIDE,
        })
        .ok()?;

    let operation = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Rgba8,
            BitmapAlphaMode::Straight,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .ok()?;
    let events = sender.clone();
    operation
        .when(move |result| {
            let _ = events.send(Message::ArtworkPixels(id, result));
        })
        .ok()?;
    Some(Box::new(move || {
        let _ = operation.Cancel();
    }))
}

pub(super) fn finish(pixels: PixelDataProvider) -> Option<Pixels> {
    let rgba = pixels.DetachPixelData().ok()?;
    (rgba.len() == (SIDE * SIDE * 4) as usize).then(|| Pixels {
        width: SIDE,
        height: SIDE,
        rgba: rgba.to_vec(),
        premultiplied: false,
    })
}
