use crate::geom::Rect;

pub const MIN_DRAG_PT: f64 = 4.;
pub const PRESETS_PT: [(f64, f64); 3] = [(320., 200.), (640., 400.), (1024., 640.)];
pub const NOTE_GAP_PT: f64 = 8.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum ResizeHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

impl ResizeHandle {
    pub(in crate::app) const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Right,
        Self::BottomRight,
        Self::Bottom,
        Self::BottomLeft,
        Self::Left,
    ];

    fn axes(self) -> (i8, i8) {
        match self {
            Self::TopLeft => (-1, -1),
            Self::Top => (0, -1),
            Self::TopRight => (1, -1),
            Self::Right => (1, 0),
            Self::BottomRight => (1, 1),
            Self::Bottom => (0, 1),
            Self::BottomLeft => (-1, 1),
            Self::Left => (-1, 0),
        }
    }

    pub(in crate::app) fn center(self, r: Rect) -> (f64, f64) {
        let (x, y) = self.axes();
        (
            r.x + f64::from(x + 1) * r.width / 2.,
            r.y + f64::from(y + 1) * r.height / 2.,
        )
    }

    pub(in crate::app) fn hit_rect(self, r: Rect) -> Rect {
        fn span(start: f64, length: f64, direction: i8) -> (f64, f64) {
            const REACH: f64 = 8.;
            let inset = REACH.min(length / 3.);
            match direction {
                -1 => (start - REACH, REACH + inset),
                1 => (start + length - inset, REACH + inset),
                _ => (start + inset, length - 2. * inset),
            }
        }
        let (horizontal, vertical) = self.axes();
        let (x, width) = span(r.x, r.width, horizontal);
        let (y, height) = span(r.y, r.height, vertical);
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    pub(in crate::app) fn at(crop: Rect, pointer: (f64, f64)) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|h| h.hit_rect(crop).contains(pointer))
    }

    pub(in crate::app) fn resize(self, crop: Rect, delta: (f64, f64), bounds: Rect) -> Rect {
        fn axis(
            start: f64,
            length: f64,
            delta: f64,
            direction: i8,
            low: f64,
            high: f64,
        ) -> (f64, f64) {
            // A snapped element may already be narrower than a four-point manual crop.
            let minimum = MIN_DRAG_PT.min(length);
            match direction {
                -1 => {
                    let step = delta.clamp(low - start, length - minimum);
                    (start + step, length - step)
                }
                1 => (
                    start,
                    length + delta.clamp(minimum - length, (high - start - length).max(0.)),
                ),
                _ => (start, length),
            }
        }
        let (horizontal, vertical) = self.axes();
        let (x, width) = axis(
            crop.x,
            crop.width,
            delta.0,
            horizontal,
            bounds.x,
            bounds.x + bounds.width,
        );
        let (y, height) = axis(
            crop.y,
            crop.height,
            delta.1,
            vertical,
            bounds.y,
            bounds.y + bounds.height,
        );
        Rect {
            x,
            y,
            width,
            height,
        }
    }
}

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
    let above = crop.y - height - NOTE_GAP_PT;
    let right = crop.x + crop.width + NOTE_GAP_PT;
    let left = crop.x - width - NOTE_GAP_PT;
    let (x, y) = if below + height <= bounds.y + bounds.height {
        (crop.x, below)
    } else if above >= bounds.y {
        (crop.x, above)
    } else if right + width <= bounds.x + bounds.width {
        (right, crop.y)
    } else if left >= bounds.x {
        (left, crop.y)
    } else {
        // A display-sized preset must leave its perimeter available for resizing.
        (crop.x + 2. * NOTE_GAP_PT, crop.y + 2. * NOTE_GAP_PT)
    };
    Rect {
        x: x.clamp(bounds.x, bounds.x + bounds.width - width),
        y: y.clamp(bounds.y, bounds.y + bounds.height - height),
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISPLAY: Rect = Rect {
        x: -1600.,
        y: -240.,
        width: 1600.,
        height: 1000.,
    };

    #[test]
    fn every_preset_resizes_from_eight_handles_on_an_offset_display() {
        use ResizeHandle::*;
        for size in PRESETS_PT {
            let crop = preset_rect((-800., 260.), size, DISPLAY);
            for (handle, dx, dy, dw, dh) in [
                (TopLeft, 24., -17., -24., 17.),
                (Top, 0., -17., 0., 17.),
                (TopRight, 0., -17., 24., 17.),
                (Right, 0., 0., 24., 0.),
                (BottomRight, 0., 0., 24., -17.),
                (Bottom, 0., 0., 0., -17.),
                (BottomLeft, 24., 0., -24., -17.),
                (Left, 24., 0., -24., 0.),
            ] {
                assert_eq!(ResizeHandle::at(crop, handle.center(crop)), Some(handle));
                assert_eq!(
                    handle.resize(crop, (24., -17.), DISPLAY),
                    Rect {
                        x: crop.x + dx,
                        y: crop.y + dy,
                        width: crop.width + dw,
                        height: crop.height + dh,
                    }
                );
            }
            assert_eq!(ResizeHandle::at(crop, (-800., 260.)), None);
            let edge = (crop.x + 5., crop.y + crop.height / 3.);
            assert_eq!(ResizeHandle::at(crop, edge), Some(Left));
            assert_eq!(Left.resize(crop, (0., 0.), DISPLAY), crop);
        }
    }

    #[test]
    fn resizing_stops_at_the_display_or_opposite_edge() {
        let crop = preset_rect((-800., 260.), PRESETS_PT[0], DISPLAY);
        let expanded = ResizeHandle::TopLeft.resize(crop, (-5000., -5000.), DISPLAY);
        assert_eq!((expanded.x, expanded.y), (DISPLAY.x, DISPLAY.y));
        assert_eq!(
            (expanded.x + expanded.width, expanded.y + expanded.height),
            (crop.x + crop.width, crop.y + crop.height)
        );
        let shrunk = ResizeHandle::BottomRight.resize(crop, (-5000., -5000.), DISPLAY);
        assert_eq!(
            shrunk,
            Rect {
                width: MIN_DRAG_PT,
                height: MIN_DRAG_PT,
                ..crop
            }
        );
        let wide = ResizeHandle::BottomRight.resize(crop, (5000., 5000.), DISPLAY);
        assert_eq!((wide.x + wide.width, wide.y + wide.height), (0., 760.));
        let thin = Rect { width: 1., ..crop };
        assert_eq!(ResizeHandle::Left.resize(thin, (100., 0.), DISPLAY), thin);
    }

    #[test]
    fn note_leaves_the_largest_presets_handles_reachable() {
        let display = Rect {
            width: 800.,
            height: 500.,
            ..DISPLAY
        };
        let crop = preset_rect((display.x, display.y), PRESETS_PT[2], display);
        let note = note_box_frame(crop, (322., 81.), display);
        for handle in ResizeHandle::ALL {
            assert!(!note.intersects(&handle.hit_rect(crop)));
        }
    }
}
