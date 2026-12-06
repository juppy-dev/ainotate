use super::{
    geometry::note_box_frame,
    view::{Label, color, rect, rounded},
};
use crate::{geom::Rect, store::note::Source};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
};
use objc2_app_kit::*;
use objc2_foundation::{
    NSDictionary, NSNotification, NSObjectProtocol, NSRange, NSRect, NSSize, NSString, NSURL,
    ns_string,
};
use std::cell::{Cell, RefCell};

const KEYS: &str = "↵ save · esc discard · ⌘↵ save & keep framing";

pub(super) struct Fields {
    field: Retained<NSTextField>,
    chips: RefCell<Vec<Label>>,
    hint: Label,
    crop: Cell<Rect>,
    bounds: Rect,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Fields]
    pub(super) struct NoteBox;
    unsafe impl NSObjectProtocol for NoteBox {}
    unsafe impl NSControlTextEditingDelegate for NoteBox {
        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, _: &NSNotification) {
            self.layout_box();
        }
    }
    unsafe impl NSTextFieldDelegate for NoteBox {}
    impl NoteBox {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }
        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            self.addCursorRect_cursor(self.visibleRect(), &NSCursor::arrowCursor());
        }
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _: &NSEvent) {
            // A click in the note's padding belongs to the editor, even over a selectable element.
            self.focus();
        }
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let b = self.bounds();
            let panel = rounded(rect(0.5, 0.5, b.size.width - 1., b.size.height - 1.), 9.);
            NSColor::whiteColor().setFill();
            panel.fill();
            color(0, 0, 0, 0.20).setStroke();
            panel.setLineWidth(1.);
            panel.stroke();
            let chips = self.ivars().chips.borrow();
            let mut x = 11.;
            let y = b.size.height - 48.;
            for (i, chip) in chips.iter().enumerate() {
                let remaining = b.size.width - 11. - x;
                let reserved = chips.get(i + 1).map_or(0., |next| (next.width() + 16.).min(remaining * 0.42));
                let width = (chip.width() + 10.).min(remaining - reserved);
                if width <= 10. {
                    break;
                }
                color(242, 242, 244, 1.).setFill();
                rounded(rect(x, y, width, 17.), 4.).fill();
                chip.draw(rect(x + 5., y + 1., width - 10., 15.));
                x += width + 6.;
            }
            self.ivars()
                .hint
                .draw(rect(11., b.size.height - 24., b.size.width - 22., 16.));
        }
    }
);

impl NoteBox {
    pub fn new(mtm: MainThreadMarker, bounds: Rect) -> Retained<Self> {
        let field = NSTextField::textFieldWithString(ns_string!(""), mtm);
        field.setEditable(true);
        field.setSelectable(true);
        field.setBordered(false);
        field.setBezeled(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        field.setFont(Some(&NSFont::systemFontOfSize(13.)));
        field.setTextColor(Some(&color(29, 29, 31, 1.)));
        field.setUsesSingleLineMode(false);
        field.setMaximumNumberOfLines(4);
        field.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
        if let Some(cell) = field.cell() {
            cell.setScrollable(false);
            cell.setWraps(true);
        }
        field.setPlaceholderString(Some(ns_string!("Add a note…")));
        field.setAccessibilityLabel(Some(ns_string!("Note")));
        let state = Fields {
            field,
            chips: RefCell::default(),
            hint: Label::new(KEYS, &color(99, 99, 102, 1.), false),
            crop: Cell::new(bounds),
            bounds,
        };
        let this = mtm.alloc::<Self>().set_ivars(state);
        let this: Retained<Self> = unsafe { msg_send![super(this),initWithFrame:NSRect::ZERO] };
        let field = &this.ivars().field;
        unsafe {
            field.setDelegate(Some(ProtocolObject::from_ref(&*this)));
        }
        this.setAppearance(
            NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua }).as_deref(),
        );
        let shadow = NSShadow::new();
        shadow.setShadowOffset(NSSize::new(0., -6.));
        shadow.setShadowBlurRadius(15.);
        shadow.setShadowColor(Some(&color(0, 0, 0, 0.35)));
        this.setWantsLayer(true);
        this.setShadow(Some(&shadow));
        this.addSubview(field);
        this.setHidden(true);
        this
    }
    pub fn open(&self, crop: Rect, source: Option<Source>, url: Option<&str>) {
        self.ivars().crop.set(crop);
        let mut names = Vec::new();
        let mut chips = Vec::new();
        let chip_color = color(96, 96, 101, 1.);
        if let Some(source) = source {
            let name = match source.line {
                Some(line) => format!("{}:{line}", source.file),
                None => source.file,
            };
            chips.push(Label::new(
                name.rsplit('/').next().unwrap_or(&name),
                &chip_color,
                true,
            ));
            names.push(name);
        }
        if let Some(url) = url.and_then(|s| NSURL::URLWithString(&NSString::from_str(s))) {
            let host = url.host().map(|h| h.to_string()).unwrap_or_default();
            let port = url
                .port()
                .map(|p| format!(":{}", p.intValue()))
                .unwrap_or_default();
            let path = url.path().map(|p| p.to_string()).unwrap_or_default();
            let location = format!("{host}{port}{}", if path.is_empty() { "/" } else { &path });
            chips.push(Label::new(&location, &chip_color, true));
            names.push(location);
        }
        self.setToolTip(Some(&NSString::from_str(&names.join(" · "))));
        self.ivars()
            .field
            .setAccessibilityHelp(Some(&NSString::from_str(&format!(
                "{} {KEYS}",
                names.join(" ")
            ))));
        *self.ivars().chips.borrow_mut() = chips;
        self.layout_box();
        self.setHidden(false);
        self.focus();
    }
    pub fn focus(&self) {
        let field = self.field();
        if field.currentEditor().is_none()
            && let Some(window) = self.window()
        {
            window.makeFirstResponder(Some(field));
            if let Some(editor) = field.currentEditor() {
                // Returning from a resize must allow typing on without replacing the draft.
                editor.setSelectedRange(NSRange::new(editor.string().length(), 0));
            }
        }
    }
    pub fn text(&self) -> String {
        let field = &self.ivars().field;
        field
            .currentEditor()
            .map(|editor| editor.string())
            .unwrap_or_else(|| field.stringValue())
            .to_string()
    }
    pub fn field(&self) -> &NSTextField {
        &self.ivars().field
    }
    pub fn clear(&self) {
        self.setHidden(true);
        self.ivars().field.setStringValue(ns_string!(""));
    }
    fn layout_box(&self) {
        let fields = self.ivars();
        let width = fields.bounds.width.min(322.);
        let text_width = (width - 22.).max(1.);
        let font = NSFont::systemFontOfSize(13.);
        let attrs =
            unsafe { NSDictionary::from_slices(&[NSFontAttributeName], &[&*font as &AnyObject]) };
        let measure = NSString::from_str(&format!("{}\u{200b}", self.text()));
        let measured = unsafe {
            measure.boundingRectWithSize_options_attributes_context(
                NSSize::new((text_width - 6.).max(1.), 10000.),
                NSStringDrawingOptions::UsesLineFragmentOrigin
                    | NSStringDrawingOptions::UsesFontLeading,
                Some(&attrs),
                None,
            )
        };
        let edit_h = (measured.size.height.ceil() + 3.).clamp(20., 66.);
        let height = edit_h
            + if fields.chips.borrow().is_empty() {
                40.
            } else {
                61.
            };
        let r = note_box_frame(fields.crop.get(), (width, height), fields.bounds);
        self.setFrame(rect(
            r.x - fields.bounds.x,
            r.y - fields.bounds.y,
            r.width,
            r.height,
        ));
        fields.field.setFrame(rect(9., 8., text_width + 4., edit_h));
        self.setNeedsDisplay(true);
    }
}
