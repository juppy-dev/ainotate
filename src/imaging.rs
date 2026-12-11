use image::codecs::png::PngEncoder;
use image::imageops::{self, FilterType};
use image::{ExtendedColorType, ImageEncoder, Rgba, RgbaImage};

pub const MAX_AGENT_EDGE: u32 = 1568;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

pub struct PreparedImages {
    pub crop_png: Vec<u8>,
    pub context_png: Vec<u8>,
    pub viewport_png: Vec<u8>,
}

fn clamped_crop(rect: PixelRect, (width, height): (u32, u32)) -> PixelRect {
    let x = rect.x.min(width.saturating_sub(1));
    let y = rect.y.min(height.saturating_sub(1));
    PixelRect {
        x,
        y,
        w: rect.w.max(1).min(width - x),
        h: rect.h.max(1).min(height - y),
    }
}

pub fn crop(image: &RgbaImage, rect: PixelRect) -> RgbaImage {
    let PixelRect { x, y, w, h } = clamped_crop(rect, image.dimensions());
    if w == 0 || h == 0 {
        return RgbaImage::new(1, 1);
    }
    imageops::crop_imm(image, x, y, w, h).to_image()
}

pub fn fit_long_edge(image: &RgbaImage, max: u32) -> RgbaImage {
    let (width, height) = image.dimensions();
    let long_edge = width.max(height);
    if long_edge <= max {
        return image.clone();
    }
    if max == 0 || width == 0 || height == 0 {
        return RgbaImage::new(width.min(max), height.min(max));
    }
    let scaled = |edge: u32| {
        let numerator = u64::from(edge) * u64::from(max) + u64::from(long_edge / 2);
        ((numerator / u64::from(long_edge)) as u32).max(1)
    };
    imageops::resize(image, scaled(width), scaled(height), FilterType::Triangle)
}

pub fn outline(image: &mut RgbaImage, rect: PixelRect, stroke: u32, rgba: [u8; 4]) {
    let right = rect.x.saturating_add(rect.w).min(image.width());
    let bottom = rect.y.saturating_add(rect.h).min(image.height());
    if rect.x >= right || rect.y >= bottom || stroke == 0 {
        return;
    }

    let color = Rgba(rgba);
    let left_strip_end = rect.x.saturating_add(stroke).min(right);
    let right_strip_start = right.saturating_sub(stroke).max(left_strip_end);
    for y in rect.y..bottom {
        if y - rect.y < stroke || bottom - y <= stroke {
            for x in rect.x..right {
                image.put_pixel(x, y, color);
            }
        } else {
            for x in (rect.x..left_strip_end).chain(right_strip_start..right) {
                image.put_pixel(x, y, color);
            }
        }
    }
}

/// Encodes a nonempty RGBA image as PNG.
pub fn encode_png(image: &RgbaImage) -> Vec<u8> {
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )
        .expect("encode RGBA image as PNG");
    png
}

/// Prepares three PNGs from a nonempty viewport capture.
pub fn prepare(viewport: &RgbaImage, crop_px: PixelRect) -> PreparedImages {
    let rect = clamped_crop(crop_px, viewport.dimensions());
    prepare_selection(viewport, &crop(viewport, rect), Some(rect))
}

/// Rebuilds `crop.png` and `context.png` for a new selection inside a saved viewport.
pub fn recrop_images(viewport: &RgbaImage, crop_px: PixelRect) -> (Vec<u8>, Vec<u8>) {
    let rect = clamped_crop(crop_px, viewport.dimensions());
    selection_images(viewport, &crop(viewport, rect), Some(rect))
}

pub(crate) fn prepare_selection(
    viewport: &RgbaImage,
    selection: &RgbaImage,
    visible: Option<PixelRect>,
) -> PreparedImages {
    let (crop_png, context_png) = selection_images(viewport, selection, visible);
    PreparedImages {
        crop_png,
        context_png,
        viewport_png: encode_png(viewport),
    }
}

fn selection_images(
    viewport: &RgbaImage,
    selection: &RgbaImage,
    visible: Option<PixelRect>,
) -> (Vec<u8>, Vec<u8>) {
    let cropped = fit_long_edge(selection, MAX_AGENT_EDGE);
    let mut context = fit_long_edge(viewport, MAX_AGENT_EDGE);

    // Round outward so the outline still marks selections smaller than one context pixel.
    let scale_bounds = |start: u32, length: u32, source: u32, destination: u32| {
        let scale = |pixel| u64::from(pixel) * u64::from(destination);
        let source = u64::from(source);
        let left = (scale(start) / source) as u32;
        let right = scale(start + length).div_ceil(source) as u32;
        (left, right - left)
    };
    if let Some(rect) = visible {
        let (x, w) = scale_bounds(rect.x, rect.w, viewport.width(), context.width());
        let (y, h) = scale_bounds(rect.y, rect.h, viewport.height(), context.height());
        outline(
            &mut context,
            PixelRect { x, y, w, h },
            3,
            [10, 132, 255, 255],
        );
    }

    (encode_png(&cropped), encode_png(&context))
}
