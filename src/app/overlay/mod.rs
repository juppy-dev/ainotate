pub mod geometry;
mod note_box;
mod view;

use super::{
    App, alerts,
    freeze::{Frozen, Hit, selected_hit},
    hotkeys::HotkeyAction,
    on_main, with_app,
};
use crate::{chrome::context, geom::Rect, review::ActiveReviewInfo, store::note::Kind};
use geometry::{PRESETS_PT, ResizeHandle, drag_rect, preset_rect};
use note_box::NoteBox;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained};
use objc2_app_kit::*;
use objc2_foundation::{NSObjectProtocol, NSRect};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Instant,
};
use view::{Canvas, Phase, rect};

type Point = (f64, f64);

define_class!(
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    struct FreezeWindow;
    unsafe impl NSObjectProtocol for FreezeWindow {}
    impl FreezeWindow {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }
        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn constrain(&self, r: NSRect, _: Option<&NSScreen>) -> NSRect {
            r
        }
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            if event.r#type() == NSEventType::KeyDown && handle_key(event) {
                return;
            }
            unsafe {
                let _: () = msg_send![super(self),sendEvent:event];
            }
        }
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key(&self, event: &NSEvent) -> bool {
            handle_key(event) || unsafe { msg_send![super(self),performKeyEquivalent:event] }
        }
    }
);

fn handle_key(event: &NSEvent) -> bool {
    let mut handled = false;
    with_overlay(|o| handled = o.key(event));
    handled
}

fn with_overlay(f: impl FnOnce(&Rc<Overlay>)) {
    with_app(|app| {
        let overlay = app.overlay.borrow().clone();
        if let Some(o) = overlay {
            f(&o);
        }
    });
}

pub(super) fn screen_top(mtm: MainThreadMarker) -> Option<f64> {
    NSScreen::screens(mtm)
        .firstObject()
        .map(|s| s.frame().size.height)
}

#[derive(Clone, Copy)]
enum Lookup {
    Pointer(Point, bool),
    Parent(i64),
}

#[derive(Clone, Copy)]
enum AfterClick {
    Edit,
    Save { keep: bool },
}

#[derive(Clone, Copy)]
struct Drag {
    start: Point,
    resize: Option<(ResizeHandle, Rect)>,
}

impl Drag {
    fn area(self, pointer: Point, bounds: Rect) -> Option<Rect> {
        match self.resize {
            Some((handle, original)) => Some(handle.resize(
                original,
                (pointer.0 - self.start.0, pointer.1 - self.start.1),
                bounds,
            )),
            None => drag_rect(self.start, pointer, bounds),
        }
    }
}

pub(super) struct Overlay {
    window: Retained<FreezeWindow>,
    canvas: Retained<Canvas>,
    note: Retained<NoteBox>,
    frozen: Arc<Frozen>,
    session: Arc<ActiveReviewInfo>,
    screen_kind: Cell<bool>,
    cursor: Cell<Point>,
    hover_point: Cell<Option<Point>>,
    after_click: Cell<Option<AfterClick>>,
    drag: Cell<Option<Drag>>,
    crop: Cell<Option<Rect>>,
    hover: RefCell<Option<Hit>>,
    children: RefCell<Vec<Hit>>,
    sequence: Cell<u64>,
    looking: Cell<bool>,
    pending: Cell<Option<Lookup>>,
    saving: Cell<bool>,
    trace: bool,
    pointer_started: Cell<Option<Instant>>,
}

impl Overlay {
    pub(super) fn new(
        mtm: MainThreadMarker,
        frozen: Frozen,
        session: Arc<ActiveReviewInfo>,
        action: HotkeyAction,
        cursor: Point,
        top: f64,
    ) -> Rc<Self> {
        let bounds = frozen.frame.bounds_pt;
        let frame = rect(
            bounds.x,
            top - bounds.y - bounds.height,
            bounds.width,
            bounds.height,
        );
        let window: Retained<FreezeWindow> = unsafe {
            msg_send![mtm.alloc::<FreezeWindow>(),initWithContentRect:frame,styleMask:NSWindowStyleMask::Borderless,backing:NSBackingStoreType::Buffered,defer:false]
        };
        unsafe {
            window.setReleasedWhenClosed(false);
        }
        window.setLevel(NSScreenSaverWindowLevel);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        window.setAcceptsMouseMovedEvents(true);
        window.setHasShadow(false);
        let canvas = Canvas::new(
            mtm,
            bounds,
            frozen.frame.ns_image(mtm),
            frozen.page.is_some(),
        );
        let note = NoteBox::new(mtm, bounds);
        canvas.addSubview(&note);
        window.setContentView(Some(&canvas));
        window.setFrame_display(frame, false);
        let hover = frozen.page.as_ref().and_then(|p| p.keydown.clone());
        Rc::new(Self {
            window,
            canvas,
            note,
            frozen: Arc::new(frozen),
            session,
            screen_kind: Cell::new(action == HotkeyAction::FullScreen),
            cursor: Cell::new(cursor),
            hover_point: Cell::new(Some(cursor)),
            after_click: Cell::default(),
            drag: Cell::default(),
            crop: Cell::default(),
            hover: RefCell::new(hover),
            children: RefCell::default(),
            sequence: Cell::default(),
            looking: Cell::default(),
            pending: Cell::default(),
            saving: Cell::default(),
            trace: std::env::var("AINOTATE_TRACE").as_deref() == Ok("1"),
            pointer_started: Cell::default(),
        })
    }
    pub(super) fn show(self: &Rc<Self>, mtm: MainThreadMarker) {
        NSApplication::sharedApplication(mtm).activate();
        self.window.makeKeyAndOrderFront(None);
        self.window.makeFirstResponder(Some(&self.canvas));
        if self.screen_kind.get() {
            self.choose(self.frozen.frame.bounds_pt, None);
        } else {
            self.redraw();
        }
        self.window.displayIfNeeded();
        if self.trace {
            eprintln!("freeze_ms={}", self.frozen.t0.elapsed().as_millis());
        }
    }
    pub(super) fn close(&self) {
        self.window.orderOut(None);
        self.window.close();
    }
    fn redraw(&self) {
        let hover = self.hover.borrow();
        self.canvas.selection(
            self.crop
                .get()
                .or_else(|| hover.as_ref().and_then(|h| self.clip(h.screen))),
            hover.as_ref().map(|h| h.target.selector.as_str()),
        );
    }
    fn clip(&self, r: Rect) -> Option<Rect> {
        let b = self.frozen.frame.bounds_pt;
        let x = r.x.max(b.x);
        let y = r.y.max(b.y);
        let width = (r.x + r.width).min(b.x + b.width) - x;
        let height = (r.y + r.height).min(b.y + b.height) - y;
        (width > 0. && height > 0.).then_some(Rect {
            x,
            y,
            width,
            height,
        })
    }
    fn invalidate(&self) {
        self.sequence.set(self.sequence.get().wrapping_add(1));
        self.pending.take();
    }
    fn lookup(self: &Rc<Self>, request: Lookup) {
        if self.frozen.page.is_none() {
            return;
        }
        self.invalidate();
        if self.looking.replace(true) {
            self.pending.set(Some(request));
            return;
        }
        let seq = self.sequence.get();
        let frozen = self.frozen.clone();
        with_app(|app| {
            app.runtime.spawn(async move {
                let page = frozen.page.as_ref().unwrap();
                let hit = match request {
                    Lookup::Pointer(p, _) => page.hit_at(p).await,
                    Lookup::Parent(node) => {
                        match context::parent_element(&page.chrome.cdp, &page.session, node).await {
                            Ok(Some(parent)) => page.hit(parent).await,
                            _ => None,
                        }
                    }
                };
                on_main(move |app| {
                    let overlay = app.overlay.borrow().clone();
                    let Some(o) = overlay
                        .filter(|o| Arc::ptr_eq(&o.frozen, &frozen) && app.current(&o.session))
                    else {
                        return;
                    };
                    o.looking.set(false);
                    if o.sequence.get() == seq {
                        o.apply_hit(request, hit);
                    }
                    if let Some(next) = o.pending.take() {
                        o.lookup(next);
                    }
                });
            });
        });
    }
    fn trace_pointer(&self, action: &str) {
        if let Some(started) = self.pointer_started.take() {
            self.window.displayIfNeeded();
            eprintln!(
                "snap_ms={:.3} action={action}",
                started.elapsed().as_secs_f64() * 1000.
            );
        }
    }
    fn apply_hit(self: &Rc<Self>, request: Lookup, hit: Option<Hit>) {
        match request {
            Lookup::Parent(_) => {
                let Some(hit) = hit else { return };
                if let Some(child) = self.hover.borrow_mut().replace(hit.clone()) {
                    self.children.borrow_mut().push(child);
                }
                if self.crop.get().is_some() {
                    self.choose(hit.screen, Some(hit));
                } else {
                    self.redraw();
                }
            }
            Lookup::Pointer(p, true) => {
                let action = self.after_click.take();
                self.hover_point.set(Some(p));
                if let Some(hit) = hit {
                    self.choose(hit.screen, Some(hit));
                    self.trace_pointer("click");
                    if let Some(AfterClick::Save { keep }) = action {
                        self.save(keep);
                    }
                } else if self.crop.get().is_some() {
                    self.note.focus();
                }
            }
            Lookup::Pointer(p, false) => {
                self.hover_point.set(Some(p));
                *self.hover.borrow_mut() = hit;
                self.redraw();
                if self.hover.borrow().is_some() {
                    self.trace_pointer("move");
                }
            }
        }
    }
    fn moved(self: &Rc<Self>, p: Point) {
        if self.cursor.replace(p) == p
            || self.crop.get().is_some()
            || self.after_click.get().is_some()
            || self.drag.get().is_some()
            || self.saving.get()
        {
            return;
        }
        self.pointer_started.set(self.trace.then(Instant::now));
        self.children.borrow_mut().clear();
        self.lookup(Lookup::Pointer(p, false));
    }
    fn down(self: &Rc<Self>, p: Point) {
        if self.saving.get() {
            return;
        }
        if self.screen_kind.get() {
            self.note.focus();
            return;
        }
        self.children.borrow_mut().clear();
        self.after_click.take();
        let resize = self
            .crop
            .get()
            .and_then(|r| ResizeHandle::at(r, p).map(|handle| (handle, r)));
        self.drag.set(Some(Drag { start: p, resize }));
        self.cursor.set(p);
        self.invalidate();
    }
    fn dragged(self: &Rc<Self>, p: Point) {
        let Some(drag) = self.drag.get() else { return };
        if let Some(r) = drag.area(p, self.frozen.frame.bounds_pt) {
            self.canvas.selection(Some(r), None);
        } else {
            self.redraw();
        }
    }
    fn up(self: &Rc<Self>, p: Point) {
        let Some(drag) = self.drag.take() else { return };
        self.cursor.set(p);
        if let Some(r) = drag.area(p, self.frozen.frame.bounds_pt) {
            let hit = drag
                .resize
                .and_then(|_| self.hover.borrow().clone())
                .filter(|h| h.screen.intersects(&r));
            self.choose(r, hit);
            return;
        }
        self.redraw();
        self.pointer_started.set(self.trace.then(Instant::now));
        let hit = self.hover.borrow().clone();
        if let Some(hit) = hit.filter(|h| self.hover_point.get() == Some(p) && h.screen.contains(p))
        {
            self.choose(hit.screen, Some(hit));
            self.trace_pointer("click");
        } else if self.frozen.page.is_some() {
            self.after_click.set(Some(AfterClick::Edit));
            self.lookup(Lookup::Pointer(p, true));
        } else if self.crop.get().is_some() {
            self.note.focus();
        }
    }
    fn choose(&self, r: Rect, hit: Option<Hit>) {
        let Some(crop) = self.clip(r) else { return };
        self.invalidate();
        self.crop.set(Some(crop));
        let page = self.frozen.page.as_ref();
        self.after_click.take();
        let target = selected_hit(
            page.and_then(|p| p.keydown.as_ref()),
            hit.as_ref(),
            crop,
            self.screen_kind.get(),
        );
        let source = target
            .and_then(|h| h.source.clone())
            .map(|s| context::relativize_source(s, &self.session.project_root));
        *self.hover.borrow_mut() = hit;
        self.canvas.set_phase(if self.screen_kind.get() {
            Phase::FullDisplay
        } else {
            Phase::Adjusting
        });
        self.redraw();
        self.note
            .open(crop, source, page.map(|p| p.metrics.url.as_str()));
    }
    fn reset(&self) {
        self.invalidate();
        self.window.makeFirstResponder(Some(&self.canvas));
        self.note.clear();
        self.pointer_started.take();
        self.hover_point.take();
        self.after_click.take();
        self.drag.take();
        self.crop.take();
        self.hover.borrow_mut().take();
        self.children.borrow_mut().clear();
        self.screen_kind.set(false);
        self.canvas.set_phase(Phase::Framing);
        self.redraw();
    }
    fn key(self: &Rc<Self>, event: &NSEvent) -> bool {
        let code = event.keyCode();
        let flags = event.modifierFlags();
        if self.saving.get() {
            return true;
        }
        if code == 53 {
            with_app(App::close_overlay);
            return true;
        }
        if self.drag.get().is_some() {
            return true;
        }
        if self.after_click.get().is_some() {
            if matches!(code, 36 | 76) && !flags.contains(NSEventModifierFlags::Option) {
                self.after_click.set(Some(AfterClick::Save {
                    keep: flags.contains(NSEventModifierFlags::Command),
                }));
                return true;
            }
            if matches!(code, 125 | 126) {
                return true;
            }
        }
        if self.crop.get().is_some() {
            if matches!(code, 36 | 76) && !flags.contains(NSEventModifierFlags::Option) {
                if !event.isARepeat() {
                    self.save(flags.contains(NSEventModifierFlags::Command));
                }
                return true;
            }
            if flags.contains(NSEventModifierFlags::Command)
                && let Some(editor) = self.note.field().currentEditor()
            {
                match event
                    .charactersIgnoringModifiers()
                    .map(|s| s.to_string())
                    .as_deref()
                {
                    Some("a") => unsafe { editor.selectAll(None) },
                    Some("c") => unsafe { editor.copy(None) },
                    Some("v") => unsafe { editor.paste(None) },
                    Some("x") => unsafe { editor.cut(None) },
                    _ => return false,
                }
                return true;
            }
            if !matches!(code, 125 | 126) || !self.note.text().is_empty() {
                return false;
            }
        }
        match code {
            126 => {
                let node = self.hover.borrow().as_ref().map(|h| h.node);
                if let Some(id) = node {
                    self.lookup(Lookup::Parent(id));
                }
            }
            125 => {
                self.invalidate();
                let child = self.children.borrow_mut().pop();
                if let Some(hit) = child {
                    if self.crop.get().is_some() {
                        self.choose(hit.screen, Some(hit));
                    } else {
                        *self.hover.borrow_mut() = Some(hit);
                        self.redraw();
                    }
                }
            }
            18..=20 => {
                self.choose(
                    preset_rect(
                        self.cursor.get(),
                        PRESETS_PT[(code - 18) as usize],
                        self.frozen.frame.bounds_pt,
                    ),
                    None,
                );
            }
            49 => {
                self.choose(self.frozen.viewport_rect(), None);
            }
            _ => return false,
        }
        true
    }
    fn save(self: &Rc<Self>, keep: bool) {
        let Some(crop) = self.crop.get() else { return };
        let text = self.note.text();
        let kind = if self.screen_kind.get() {
            Kind::Screen
        } else {
            Kind::Annotate
        };
        let hit = self.hover.borrow().clone();
        self.invalidate();
        self.saving.set(true);
        let frozen = self.frozen.clone();
        let session = self.session.clone();
        with_app(|app| {
            let manager = app.manager.clone();
            app.runtime.spawn_blocking(move || {
                let result = frozen
                    .prepare_note(kind, crop, hit.as_ref(), text, &session.project_root)
                    .and_then(|note| Ok(manager.create_if_current(&session, note)?));
                on_main(move |app| {
                    let overlay = app.overlay.borrow().clone();
                    let Some(o) = overlay
                        .filter(|o| Arc::ptr_eq(&o.frozen, &frozen) && app.current(&session))
                    else {
                        return;
                    };
                    o.saving.set(false);
                    match result {
                        Ok(Some(_)) => {
                            app.refresh_status();
                            if keep {
                                o.reset();
                                o.lookup(Lookup::Pointer(o.cursor.get(), false));
                            } else {
                                app.close_overlay();
                            }
                        }
                        Ok(None) => app.close_overlay(),
                        Err(error) => {
                            o.window.orderOut(None);
                            alerts::message(app.mtm, "Couldn’t save note", &error.to_string());
                            if app.current(&session) {
                                o.window.makeKeyAndOrderFront(None);
                                o.window.makeFirstResponder(Some(o.note.field()));
                            }
                        }
                    }
                });
            });
        });
    }
}
