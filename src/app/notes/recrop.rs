use super::super::overlay::{
    geometry::{ResizeHandle, drag_rect},
    view::{color, rect, resize_cursor, rounded},
};
use crate::{geom::Rect, imaging::PixelRect, recrop::to_pixels};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained};
use objc2_app_kit::*;
use objc2_foundation::{NSObjectProtocol, NSRect, NSString, ns_string};
use std::cell::Cell;

/// The largest area the saved viewport takes up in the sheet, in points.
const MAX_VIEW: (f64, f64) = (720., 450.);

#[derive(Clone, Copy)]
enum Drag {
    New((f64, f64)),
    Resize(ResizeHandle, Rect, (f64, f64)),
}

struct Fields {
    image: Retained<NSImage>,
    pixels: (u32, u32),
    /// Points per image pixel.
    scale: f64,
    selection: Cell<Rect>,
    drag: Cell<Option<Drag>>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Fields]
    struct CropView;
    unsafe impl NSObjectProtocol for CropView {}
    impl CropView {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }
        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _: Option<&NSEvent>) -> bool {
            true
        }
        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            self.addCursorRect_cursor(self.bounds(), &NSCursor::crosshairCursor());
            for handle in ResizeHandle::ALL {
                let r = handle.hit_rect(self.ivars().selection.get());
                self.addCursorRect_cursor(rect(r.x, r.y, r.width, r.height), &resize_cursor(handle));
            }
        }
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let f = self.ivars();
            let bounds = self.bounds();
            unsafe {
                f.image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                    bounds,
                    NSRect::ZERO,
                    NSCompositingOperation::Copy,
                    1.,
                    true,
                    None,
                );
            }
            let s = f.selection.get();
            let hole = rect(s.x, s.y, s.width, s.height);
            let mask = NSBezierPath::bezierPathWithRect(bounds);
            mask.setWindingRule(NSWindingRule::EvenOdd);
            mask.appendBezierPath(&NSBezierPath::bezierPathWithRect(hole));
            color(0, 0, 0, 0.45).setFill();
            mask.fill();
            let outline = NSBezierPath::bezierPathWithRect(hole);
            color(10, 132, 255, 1.).setStroke();
            outline.setLineWidth(1.5);
            outline.stroke();
            NSColor::whiteColor().setFill();
            color(0, 90, 190, 1.).setStroke();
            for handle in ResizeHandle::ALL {
                let (x, y) = handle.center(s);
                let grip = rounded(rect(x - 3., y - 3., 6., 6.), 1.5);
                grip.fill();
                grip.stroke();
            }
        }
        #[unsafe(method(mouseDown:))]
        fn down(&self, event: &NSEvent) {
            let p = self.point(event);
            let f = self.ivars();
            let selection = f.selection.get();
            f.drag.set(Some(match ResizeHandle::at(selection, p) {
                Some(handle) => Drag::Resize(handle, selection, p),
                None => Drag::New(p),
            }));
        }
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self, event: &NSEvent) {
            let p = self.point(event);
            let f = self.ivars();
            let bounds = self.area();
            let next = match f.drag.get() {
                Some(Drag::New(start)) => drag_rect(start, p, bounds),
                Some(Drag::Resize(handle, start, from)) => {
                    Some(handle.resize(start, (p.0 - from.0, p.1 - from.1), bounds))
                }
                None => None,
            };
            if let Some(next) = next {
                f.selection.set(next);
                self.setNeedsDisplay(true);
            }
        }
        #[unsafe(method(mouseUp:))]
        fn up(&self, _: &NSEvent) {
            self.ivars().drag.set(None);
            if let Some(window) = self.window() {
                window.invalidateCursorRectsForView(self);
            }
        }
    }
);

impl CropView {
    fn new(
        mtm: MainThreadMarker,
        image: Retained<NSImage>,
        pixels: (u32, u32),
        current: PixelRect,
    ) -> Retained<Self> {
        let scale = (MAX_VIEW.0 / f64::from(pixels.0))
            .min(MAX_VIEW.1 / f64::from(pixels.1))
            .min(1.);
        let selection = Rect {
            x: f64::from(current.x) * scale,
            y: f64::from(current.y) * scale,
            width: f64::from(current.w) * scale,
            height: f64::from(current.h) * scale,
        };
        let this = mtm.alloc::<Self>().set_ivars(Fields {
            image,
            pixels,
            scale,
            selection: Cell::new(selection),
            drag: Cell::new(None),
        });
        let frame = rect(
            0.,
            0.,
            f64::from(pixels.0) * scale,
            f64::from(pixels.1) * scale,
        );
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    fn point(&self, event: &NSEvent) -> (f64, f64) {
        let p = self.convertPoint_fromView(event.locationInWindow(), None);
        (p.x, p.y)
    }

    fn area(&self) -> Rect {
        let size = self.bounds().size;
        Rect {
            x: 0.,
            y: 0.,
            width: size.width,
            height: size.height,
        }
    }

    fn selection_px(&self) -> PixelRect {
        let f = self.ivars();
        to_pixels(f.selection.get(), 1. / f.scale, f.pixels)
    }
}

/// Asks for a new selection over a note's saved viewport, in `viewport.png` pixels.
pub(super) fn ask(
    mtm: MainThreadMarker,
    id: u32,
    image: Retained<NSImage>,
    pixels: (u32, u32),
    current: PixelRect,
) -> Option<PixelRect> {
    let view = CropView::new(mtm, image, pixels, current);
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&format!("Re-crop note {id}")));
    alert.setInformativeText(ns_string!(
        "Drag to select a new area, or drag the edges and corners. The comment stays the same."
    ));
    alert.addButtonWithTitle(ns_string!("Save Crop"));
    alert.addButtonWithTitle(ns_string!("Cancel"));
    alert.setAccessoryView(Some(&view));
    (alert.runModal() == NSAlertFirstButtonReturn).then(|| view.selection_px())
}
