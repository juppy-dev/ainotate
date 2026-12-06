use crate::geom::Rect;

pub const MIN_DRAG_PT: f64 = 4.;
pub const PRESETS_PT: [(f64, f64); 3] = [(320., 200.), (640., 400.), (1024., 640.)];
pub const NOTE_GAP_PT: f64 = 8.;

pub fn preset_rect(center: (f64, f64), size: (f64, f64), bounds: Rect) -> Rect {
    let width = size.0.min(bounds.width);
    let height = size.1.min(bounds.height);
    Rect {
        x: (center.0 - width / 2.).clamp(bounds.x, bounds.x + bounds.width - width),
        y: (center.1 - height / 2.).clamp(bounds.y, bounds.y + bounds.height - height),
        width,
        height,
    }
}

pub fn drag_rect(a: (f64, f64), b: (f64, f64), bounds: Rect) -> Option<Rect> {
    let x = a.0.min(b.0).max(bounds.x);
    let y = a.1.min(b.1).max(bounds.y);
    let width = a.0.max(b.0).min(bounds.x + bounds.width) - x;
    let height = a.1.max(b.1).min(bounds.y + bounds.height) - y;
    (width >= MIN_DRAG_PT && height >= MIN_DRAG_PT).then_some(Rect {
        x,
        y,
        width,
        height,
    })
}

pub fn note_box_frame(crop: Rect, size: (f64, f64), bounds: Rect) -> Rect {
    let width = size.0.min(bounds.width);
    let height = size.1.min(bounds.height);
    let below = crop.y + crop.height + NOTE_GAP_PT;
    let y = if below + height <= bounds.y + bounds.height {
        below
    } else {
        crop.y - height - NOTE_GAP_PT
    };
    Rect {
        x: crop.x.clamp(bounds.x, bounds.x + bounds.width - width),
        y: y.clamp(bounds.y, bounds.y + bounds.height - height),
        width,
        height,
    }
}
