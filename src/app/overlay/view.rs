use super::{Overlay, with_overlay};
use crate::geom::Rect;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::AnyObject,
};
use objc2_app_kit::*;
use objc2_foundation::{NSDictionary, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use std::{cell::RefCell, rc::Rc};

pub(super) fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

pub(super) fn color(r: u8, g: u8, b: u8, a: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(r as f64 / 255., g as f64 / 255., b as f64 / 255., a)
}

pub(super) fn rounded(r: NSRect, radius: f64) -> Retained<NSBezierPath> {
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, radius, radius)
}

pub(super) struct Label {
    text: Retained<NSString>,
    attrs: Retained<NSDictionary<NSString, AnyObject>>,
}
impl Label {
    pub fn new(s: &str, fg: &NSColor, mono: bool) -> Self {
        let font = if mono {
            NSFont::monospacedSystemFontOfSize_weight(11., 0.)
        } else {
            NSFont::systemFontOfSize(11.)
        };
        let style = NSMutableParagraphStyle::new();
        style.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        let attrs = unsafe {
            NSDictionary::from_slices(
                &[
                    NSFontAttributeName,
                    NSForegroundColorAttributeName,
                    NSParagraphStyleAttributeName,
                ],
                &[
                    &*font as &AnyObject,
                    fg as &AnyObject,
                    &*style as &AnyObject,
                ],
            )
        };
        Self {
            text: NSString::from_str(s),
            attrs,
        }
    }
    pub fn width(&self) -> f64 {
        unsafe { self.text.sizeWithAttributes(Some(&self.attrs)) }
            .width
            .ceil()
    }
    pub fn draw(&self, r: NSRect) {
        unsafe { self.text.drawInRect_withAttributes(r, Some(&self.attrs)) }
    }
}

pub(super) struct Drawing {
    image: Retained<NSImage>,
    bounds: Rect,
    selection: RefCell<Option<(Rect, String)>>,
    hint: Label,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Drawing]
    pub(super) struct Canvas;
    unsafe impl NSObjectProtocol for Canvas {}
    impl Canvas {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_focus(&self) -> bool {
            true
        }
        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _: Option<&NSEvent>) -> bool {
            true
        }
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let state = self.ivars();
            let bounds = self.bounds();
            unsafe {
                state
                    .image
                    .drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                        bounds,
                        NSRect::ZERO,
                        NSCompositingOperation::Copy,
                        1.,
                        true,
                        None,
                    );
            }
            let mask = NSBezierPath::bezierPathWithRect(bounds);
            mask.setWindingRule(NSWindingRule::EvenOdd);
            let selection = state.selection.borrow();
            let hole = selection.as_ref().map(|(r, s)| {
                let r = rect(
                    r.x - state.bounds.x,
                    r.y - state.bounds.y,
                    r.width,
                    r.height,
                );
                let path = rounded(r, 2.);
                mask.appendBezierPath(&path);
                (r, path, s)
            });
            color(0, 0, 0, 0.45).setFill();
            mask.fill();
            if let Some((r, path, s)) = hole {
                color(10, 132, 255, 1.).setStroke();
                path.setLineWidth(1.5);
                path.stroke();
                let label = Label::new(s, &NSColor::whiteColor(), true);
                let width = (label.width() + 10.).min(bounds.size.width);
                let x = r.origin.x.clamp(0., bounds.size.width - width);
                let y = (r.origin.y - 18.).max(0.);
                color(0, 102, 214, 1.).setFill();
                rounded(rect(x, y, width, 17.), 3.).fill();
                label.draw(rect(x + 5., y + 1., width - 10., 15.));
            }
            let width = (state.hint.width() + 24.).min(bounds.size.width);
            let x = (bounds.size.width - width) / 2.;
            let y = bounds.size.height - 39.;
            color(30, 30, 32, 0.88).setFill();
            rounded(rect(x, y, width, 25.), 12.5).fill();
            state.hint.draw(rect(x + 12., y + 5., width - 24., 16.));
        }
        #[unsafe(method(mouseMoved:))]
        fn moved(&self, event: &NSEvent) {
            self.pointer(event, Overlay::moved);
        }
        #[unsafe(method(mouseDown:))]
        fn down(&self, event: &NSEvent) {
            self.pointer(event, Overlay::down);
        }
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self, event: &NSEvent) {
            self.pointer(event, Overlay::dragged);
        }
        #[unsafe(method(mouseUp:))]
        fn up(&self, event: &NSEvent) {
            self.pointer(event, Overlay::up);
        }
    }
);

impl Canvas {
    pub(super) fn new(
        mtm: MainThreadMarker,
        bounds: Rect,
        image: Retained<NSImage>,
        page: bool,
    ) -> Retained<Self> {
        let hint = if page {
            "drag region · click element · ↑↓ parent/child · 1 2 3 size · space viewport · esc cancel"
        } else {
            "drag region · 1 2 3 size · space window · esc cancel"
        };
        let state = Drawing {
            image,
            bounds,
            selection: RefCell::default(),
            hint: Label::new(hint, &color(229, 229, 234, 1.), false),
        };
        let this = mtm.alloc::<Self>().set_ivars(state);
        unsafe { msg_send![super(this),initWithFrame:rect(0.,0.,bounds.width,bounds.height)] }
    }
    pub fn selection(&self, crop: Option<Rect>, selector: Option<&str>) {
        let next = crop.map(|r| {
            let size = format!("{:.0}×{:.0}", r.width, r.height);
            let label = match selector {
                Some(selector) => format!("{selector} · {size}"),
                None => size,
            };
            (r, label)
        });
        let state = self.ivars();
        let mut selection = state.selection.borrow_mut();
        if *selection == next {
            return;
        }
        // Only the old and new holes and their labels change over the frozen display.
        for (area, _) in selection.iter().chain(next.iter()) {
            let x = area.x - state.bounds.x;
            let y = area.y - state.bounds.y;
            self.setNeedsDisplayInRect(rect(x - 2., y - 2., area.width + 4., area.height + 4.));
            self.setNeedsDisplayInRect(rect(0., (y - 18.).max(0.) - 1., state.bounds.width, 19.));
        }
        *selection = next;
    }
    fn pointer(&self, event: &NSEvent, f: fn(&Rc<Overlay>, (f64, f64))) {
        let p = self.convertPoint_fromView(event.locationInWindow(), None);
        let bounds = self.ivars().bounds;
        with_overlay(|o| f(o, (bounds.x + p.x, bounds.y + p.y)));
    }
}
