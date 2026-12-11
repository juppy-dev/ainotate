//! Converts a note's saved selection between viewport units and `viewport.png` pixels.

use crate::{
    geom::Rect,
    imaging::{MAX_AGENT_EDGE, PixelRect},
    store::note::Viewport,
};

/// Pixels per viewport unit in `viewport.png`, when the note says.
///
/// Page notes record the device pixel ratio. Other notes keep `crop.png` at capture scale
/// unless it was shrunk for agents, so its size against the crop gives the display scale.
pub fn pixels_per_unit(
    viewport: Option<&Viewport>,
    crop: Rect,
    crop_png: (u32, u32),
) -> Option<f64> {
    if let Some(viewport) = viewport {
        return Some(viewport.dpr);
    }
    if crop_png.0.max(crop_png.1) >= MAX_AGENT_EDGE || crop.width <= 0. {
        return None;
    }
    // Capture rounds selections outward to whole pixels; display scales come in quarter steps.
    let ratio = f64::from(crop_png.0) / crop.width;
    Some(((ratio * 4.).round() / 4.).max(0.25))
}

/// Rounds a selection outward to pixels inside an image of `size`, keeping at least one pixel.
pub fn to_pixels(crop: Rect, scale: f64, size: (u32, u32)) -> PixelRect {
    let axis = |start: f64, length: f64, limit: u32| {
        let first = ((start * scale).floor().max(0.) as u32).min(limit.saturating_sub(1));
        let end = (((start + length) * scale).ceil().max(0.) as u32).clamp(first + 1, limit.max(1));
        (first, end - first)
    };
    let (x, w) = axis(crop.x, crop.width, size.0);
    let (y, h) = axis(crop.y, crop.height, size.1);
    PixelRect { x, y, w, h }
}

pub fn to_units(px: PixelRect, scale: f64) -> Rect {
    Rect {
        x: f64::from(px.x) / scale,
        y: f64::from(px.y) / scale,
        width: f64::from(px.w) / scale,
        height: f64::from(px.h) / scale,
    }
}
