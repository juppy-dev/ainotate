mod detail;
mod recrop;

use super::{App, alerts, on_main, webkit::LocalPage, with_app};
use crate::{
    imaging::recrop_images,
    recrop::{pixels_per_unit, to_pixels, to_units},
    store::{
        NoteFiles, NoteStore, StoreError,
        note::{Note, Status},
    },
};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
    sel,
};
use objc2_app_kit::*;
use objc2_foundation::{
    NSArray, NSFileManager, NSIndexSet, NSNotification, NSObject, NSObjectProtocol, NSPoint,
    NSRect, NSSize, NSString, NSURL, ns_string,
};
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    sync::Arc,
};

type Entry = (Note, NoteFiles);
type Mask = NSAutoresizingMaskOptions;
const SIDEBAR: f64 = 284.;
const STATUSES: [Status; 4] = [
    Status::Open,
    Status::Reopened,
    Status::Resolved,
    Status::Closed,
];

fn frame(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

fn tab(status: &Status) -> isize {
    match status {
        Status::Open | Status::Reopened => 0,
        Status::Resolved => 1,
        Status::Closed => 2,
    }
}

fn move_to_trash(path: &Path) -> std::io::Result<()> {
    let url = NSURL::from_directory_path(path)
        .ok_or_else(|| std::io::Error::other(format!("Invalid note folder {}", path.display())))?;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|error| std::io::Error::other(error.localizedDescription().to_string()))
}

fn project_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

pub(super) struct Fields {
    window: Retained<NSWindow>,
    notes_view: Retained<NSView>,
    back: Retained<NSButton>,
    page: RefCell<Option<Retained<LocalPage>>>,
    project: Retained<NSPopUpButton>,
    tabs: Retained<NSSegmentedControl>,
    table: Retained<NSTableView>,
    detail: Retained<NSScrollView>,
    actions: Retained<NSView>,
    places: RefCell<Vec<PathBuf>>,
    last_folder: RefCell<Option<PathBuf>>,
    root: RefCell<PathBuf>,
    store: RefCell<Option<Arc<NoteStore>>>,
    entries: RefCell<Vec<Entry>>,
    visible: RefCell<Vec<usize>>,
    generation: Cell<u64>,
    context: Cell<bool>,
    selecting: Cell<bool>,
    selected: Cell<Option<u32>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Fields]
    pub(super) struct NotesWindow;
    unsafe impl NSObjectProtocol for NotesWindow {}
    unsafe impl NSWindowDelegate for NotesWindow {
        #[unsafe(method(windowDidBecomeKey:))]
        fn became_key(&self, _: &NSNotification) { self.refresh(); }
        #[unsafe(method(windowWillClose:))]
        fn will_close(&self, _: &NSNotification) {
            self.show_in_dock(false);
            let f = self.ivars();
            f.generation.set(f.generation.get().wrapping_add(1));
            f.selecting.set(true);
            f.visible.borrow_mut().clear();
            f.entries.borrow_mut().clear();
            f.store.borrow_mut().take();
            f.table.reloadData();
            f.detail.setDocumentView(None);
            f.selecting.set(false);
        }
    }
    unsafe impl NSTableViewDataSource for NotesWindow {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn row_count(&self, _: &NSTableView) -> isize { self.ivars().visible.borrow().len() as isize }
    }
    unsafe impl NSControlTextEditingDelegate for NotesWindow {}
    unsafe impl NSTableViewDelegate for NotesWindow {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn row(&self, _: &NSTableView, _: Option<&NSTableColumn>, row: isize) -> Option<Retained<NSView>> {
            self.cell_for_row(row)
        }
        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _: &NSNotification) {
            if !self.ivars().selecting.get() { self.show_selection(); }
        }
    }
    impl NotesWindow {
        #[unsafe(method(showPage:))]
        fn show_page(&self, _: &AnyObject) { self.display_page(); }
        #[unsafe(method(changeTab:))]
        fn change_tab(&self, _: &AnyObject) { self.filter(); }
        #[unsafe(method(changeProject:))]
        fn change_project(&self, sender: &NSPopUpButton) {
            let index = sender.indexOfSelectedItem() as usize;
            let project = self.ivars().places.borrow().get(index).cloned();
            let root = self.ivars().root.borrow().clone();
            // Restore the picker before the modal opens so Cancel keeps its previous location.
            self.update_places(&root);
            if let Some(path) = project.or_else(|| alerts::choose_folder(self.mtm())) {
                self.switch_to(path);
            }
        }
        #[unsafe(method(changeImage:))]
        fn change_image(&self, _: &AnyObject) {
            let context = &self.ivars().context;
            context.set(!context.get());
            self.render_detail();
        }
        #[unsafe(method(editNote:))]
        fn edit_note(&self, _: &AnyObject) {
            let Some((store, note)) = self.action_note() else { return };
            if let Some(text) = detail::input(self.mtm(), "Edit note", "Save", &note.text, false)
                && text != note.text {
                self.write(store, move |s| s.edit_text(note.front.id, &note.text, &text));
            }
        }
        #[unsafe(method(recropNote:))]
        fn recrop_note(&self, _: &AnyObject) {
            let (Some((store, note)), Some(files)) = (self.action_note(), self.action_files()) else {
                return;
            };
            let mtm = self.mtm();
            let sizes = image::image_dimensions(&files.viewport)
                .and_then(|viewport| Ok((viewport, image::image_dimensions(&files.crop)?)));
            let path = NSString::from_str(&files.viewport.to_string_lossy());
            let (Ok((size, crop_size)), Some(picture)) =
                (sizes, NSImage::initWithContentsOfFile(mtm.alloc(), &path))
            else {
                alerts::message(mtm, "Couldn’t re-crop note", "Its saved screenshot can’t be read.");
                return;
            };
            // Only page notes record their scale. Elsewhere this display's scale only places the
            // starting outline and the saved crop's points; the new images come from pixels.
            let scale = pixels_per_unit(note.front.viewport.as_ref(), note.front.crop, crop_size)
                .unwrap_or_else(|| NSScreen::mainScreen(mtm).map_or(1., |s| s.backingScaleFactor()));
            let id = note.front.id;
            let current = to_pixels(note.front.crop, scale, size);
            if let Some(px) = recrop::ask(mtm, id, picture, size, current)
                && px != current
            {
                self.write(store, move |s| {
                    let viewport = image::open(&files.viewport)
                        .map_err(std::io::Error::other)?
                        .to_rgba8();
                    let (crop_png, context_png) = recrop_images(&viewport, px);
                    s.recrop(id, to_units(px, scale), &crop_png, &context_png)
                });
            }
        }
        #[unsafe(method(deleteNote:))]
        fn delete_note(&self, _: &AnyObject) {
            let Some((store, note)) = self.action_note() else { return };
            let id = note.front.id;
            if detail::confirm_delete(self.mtm(), id) {
                self.write(store, move |s| s.delete(id, move_to_trash));
            }
        }
        #[unsafe(method(closeNote:))]
        fn close_note(&self, _: &AnyObject) {
            if let Some((store, note)) = self.action_note() {
                self.write(store, move |s| s.close(note.front.id));
            }
        }
        #[unsafe(method(reopenNote:))]
        fn reopen_note(&self, _: &AnyObject) {
            let Some((store, note)) = self.action_note() else { return };
            if let Some(text) = detail::input(self.mtm(), "What still needs fixing?", "Reopen Note", "", true) {
                self.write(store, move |s| s.reopen(note.front.id, &text));
            }
        }
    }
);

impl NotesWindow {
    fn cell_for_row(&self, row: isize) -> Option<Retained<NSView>> {
        let index = *self
            .ivars()
            .visible
            .borrow()
            .get(usize::try_from(row).ok()?)?;
        let entries = self.ivars().entries.borrow();
        let (note, files) = entries.get(index)?;
        Some(detail::row(self.mtm(), note, files))
    }

    pub(super) fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let (w, h) = (916., 558.);
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                mtm.alloc(),
                frame(0., 0., w, h),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Resizable
                    | NSWindowStyleMask::Miniaturizable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe {
            window.setReleasedWhenClosed(false);
        }
        window.setTitle(ns_string!("Notes"));
        window.setContentMinSize(NSSize::new(740., 380.));
        window.center();
        window.setFrameAutosaveName(ns_string!("ainotate Notes"));
        let content = window.contentView().unwrap();
        let NSSize {
            width: w,
            height: h,
        } = content.bounds().size;
        let root = NSView::initWithFrame(mtm.alloc(), content.bounds());
        root.setAutoresizingMask(Mask::ViewWidthSizable | Mask::ViewHeightSizable);
        content.addSubview(&root);

        let project = NSPopUpButton::initWithFrame_pullsDown(
            mtm.alloc(),
            frame(12., h - 39., SIDEBAR - 24., 28.),
            false,
        );
        project.setAutoresizingMask(Mask::ViewMinYMargin);
        project.setAccessibilityLabel(Some(ns_string!("Notes location")));
        root.addSubview(&project);

        let titles = NSArray::from_slice(&[
            ns_string!("Open"),
            ns_string!("To verify"),
            ns_string!("Closed"),
        ]);
        let tabs = unsafe {
            NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                &titles,
                NSSegmentSwitchTracking::SelectOne,
                None,
                None,
                mtm,
            )
        };
        tabs.setSelectedSegment(0);
        tabs.sizeToFit();
        tabs.setFrameOrigin(NSPoint::new(SIDEBAR + 21., h - 39.));
        tabs.setAutoresizingMask(Mask::ViewMinYMargin);
        tabs.setAccessibilityLabel(Some(ns_string!("Note status")));
        root.addSubview(&tabs);

        let back = unsafe {
            NSButton::buttonWithTitle_target_action(
                ns_string!("Back to Page"),
                None,
                Some(sel!(showPage:)),
                mtm,
            )
        };
        back.sizeToFit();
        back.setFrameOrigin(NSPoint::new(w - back.frame().size.width - 12., h - 39.));
        back.setAutoresizingMask(Mask::ViewMinXMargin | Mask::ViewMinYMargin);
        back.setHidden(true);
        root.addSubview(&back);

        let header = NSBox::initWithFrame(mtm.alloc(), frame(0., h - 50., w, 1.));
        header.setBoxType(NSBoxType::Separator);
        header.setAutoresizingMask(Mask::ViewWidthSizable | Mask::ViewMinYMargin);
        root.addSubview(&header);
        let divider = NSBox::initWithFrame(mtm.alloc(), frame(SIDEBAR, 0., 1., h - 50.));
        divider.setBoxType(NSBoxType::Separator);
        divider.setAutoresizingMask(Mask::ViewHeightSizable);
        root.addSubview(&divider);

        let list = NSScrollView::initWithFrame(mtm.alloc(), frame(0., 0., SIDEBAR, h - 50.));
        list.setHasVerticalScroller(true);
        list.setAutohidesScrollers(true);
        list.setAutoresizingMask(Mask::ViewHeightSizable);
        let table = NSTableView::initWithFrame(mtm.alloc(), list.bounds());
        table.setStyle(NSTableViewStyle::Inset);
        table.setHeaderView(None);
        table.setAllowsEmptySelection(false);
        table.setRowHeight(56.);
        table.setIntercellSpacing(NSSize::new(0., 2.));
        table.setAccessibilityLabel(Some(ns_string!("Saved notes")));
        let column = NSTableColumn::initWithIdentifier(mtm.alloc(), ns_string!("note"));
        column.setWidth(SIDEBAR - 20.);
        table.addTableColumn(&column);
        table.setColumnAutoresizingStyle(
            NSTableViewColumnAutoresizingStyle::LastColumnOnlyAutoresizingStyle,
        );
        list.setDocumentView(Some(&table));
        root.addSubview(&list);

        let detail = NSScrollView::initWithFrame(
            mtm.alloc(),
            frame(SIDEBAR + 1., 0., w - SIDEBAR - 1., h - 50.),
        );
        detail.setHasVerticalScroller(true);
        detail.setAutohidesScrollers(true);
        detail.setAutoresizingMask(Mask::ViewHeightSizable | Mask::ViewWidthSizable);
        detail.setAccessibilityLabel(Some(ns_string!("Note details")));
        root.addSubview(&detail);
        let actions =
            NSView::initWithFrame(mtm.alloc(), frame(SIDEBAR + 1., 0., w - SIDEBAR - 1., 46.));
        actions.setAutoresizingMask(Mask::ViewWidthSizable);
        actions.setHidden(true);
        root.addSubview(&actions);
        let this = mtm.alloc::<Self>().set_ivars(Fields {
            window,
            notes_view: root,
            back,
            page: RefCell::default(),
            project,
            tabs,
            table,
            detail,
            actions,
            places: Default::default(),
            last_folder: Default::default(),
            root: Default::default(),
            store: Default::default(),
            entries: Default::default(),
            visible: Default::default(),
            generation: Cell::new(0),
            context: Cell::new(false),
            selecting: Cell::new(false),
            selected: Cell::new(None),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let f = this.ivars();
        unsafe {
            f.back.setTarget(Some(&this));
            f.project.setTarget(Some(&this));
            f.project.setAction(Some(sel!(changeProject:)));
            f.tabs.setTarget(Some(&this));
            f.tabs.setAction(Some(sel!(changeTab:)));
            f.table.setDelegate(Some(ProtocolObject::from_ref(&*this)));
            f.table
                .setDataSource(Some(ProtocolObject::from_ref(&*this)));
        }
        f.window.setDelegate(Some(ProtocolObject::from_ref(&*this)));
        f.window.setInitialFirstResponder(Some(&f.table));
        this
    }

    pub(super) fn open(&self, app: &App) {
        let f = self.ivars();
        let from_page = f.notes_view.isHidden();
        if let Some(page) = self.page() {
            page.setHidden(true);
        }
        f.notes_view.setHidden(false);
        f.window.setTitle(ns_string!("Notes"));
        if from_page || !f.window.isVisible() {
            let preferred = app
                .manager
                .active_store()
                .map(|s| s.root().to_owned())
                .or_else(|| {
                    (!f.root.borrow().as_os_str().is_empty()).then(|| f.root.borrow().clone())
                })
                .or_else(|| app.last_notes_project())
                .unwrap_or_else(|| app.inbox.clone());
            self.switch_to(preferred);
            f.window.makeFirstResponder(Some(&f.table));
        }
        self.show_in_dock(true);
        NSApplication::sharedApplication(self.mtm()).activate();
        f.window.makeKeyAndOrderFront(None);
    }

    pub(super) fn page(&self) -> Option<Retained<LocalPage>> {
        self.ivars().page.borrow().clone()
    }

    fn ensure_page(&self) -> Retained<LocalPage> {
        let f = self.ivars();
        let content = f.window.contentView().unwrap();
        let page = f
            .page
            .borrow_mut()
            .get_or_insert_with(|| {
                let page = LocalPage::new(self.mtm(), content.bounds());
                content.addSubview(&page);
                page
            })
            .clone();
        f.back.setHidden(false);
        page
    }

    pub(super) fn open_page(&self, url: &NSURL) {
        self.ensure_page().load(url);
        self.display_page();
    }

    /// Shows the review page, asking for an address when no review has opened one in it yet.
    pub(super) fn show_review_page(&self, attached: bool) {
        let page = self.ensure_page();
        if !attached {
            page.prompt();
        }
        self.display_page();
    }

    fn display_page(&self) {
        let Some(page) = self.page() else { return };
        let f = self.ivars();
        f.notes_view.setHidden(true);
        page.setHidden(false);
        f.window.setTitle(ns_string!("Review"));
        self.show_in_dock(true);
        NSApplication::sharedApplication(self.mtm()).activate();
        f.window.makeKeyAndOrderFront(None);
        page.focus();
    }

    /// ainotate lives in the menu bar and joins the Dock only while this window is open.
    fn show_in_dock(&self, shown: bool) {
        let policy = if shown {
            NSApplicationActivationPolicy::Regular
        } else {
            NSApplicationActivationPolicy::Accessory
        };
        NSApplication::sharedApplication(self.mtm()).setActivationPolicy(policy);
    }

    pub(super) fn remove_page(&self) {
        let f = self.ivars();
        if let Some(page) = f.page.take() {
            page.detach();
        }
        f.back.setHidden(true);
        if f.notes_view.isHidden() {
            f.window.orderOut(None);
            self.show_in_dock(false);
            f.notes_view.setHidden(false);
            f.window.setTitle(ns_string!("Notes"));
        } else if f.window.isVisible() {
            self.update_places(&f.root.borrow());
        }
    }

    fn update_places(&self, root: &Path) {
        let f = self.ivars();
        with_app(|app| {
            let mut places = vec![app.inbox.clone()];
            for path in [
                app.manager.active_store().map(|s| s.root().to_owned()),
                app.last_notes_project(),
                f.last_folder.borrow().clone(),
                Some(root.to_owned()),
            ]
            .into_iter()
            .flatten()
            {
                if !places.contains(&path) {
                    places.push(path);
                }
            }
            f.project.removeAllItems();
            for (i, path) in places.iter().enumerate() {
                let name = project_name(path);
                let title = if i == 0 {
                    "Inbox".into()
                } else if name == "Inbox"
                    || name == "Choose Project Folder…"
                    || places[1..]
                        .iter()
                        .filter(|p| project_name(p) == name)
                        .count()
                        > 1
                {
                    path.display().to_string()
                } else {
                    name
                };
                f.project.addItemWithTitle(&NSString::from_str(&title));
                if let Some(item) = f.project.lastItem() {
                    item.setToolTip(Some(&NSString::from_str(&path.to_string_lossy())));
                }
            }
            f.project
                .addItemWithTitle(ns_string!("Choose Project Folder…"));
            if let Some(index) = places.iter().position(|p| p == root) {
                f.project.selectItemAtIndex(index as isize);
            }
            f.project
                .setToolTip(Some(&NSString::from_str(&root.to_string_lossy())));
            *f.places.borrow_mut() = places;
        });
    }

    fn switch_to(&self, path: PathBuf) {
        let f = self.ivars();
        if path != *f.root.borrow() {
            f.root.replace(path.clone());
            f.store.borrow_mut().take();
            f.entries.borrow_mut().clear();
            f.selected.set(None);
            f.tabs.setSelectedSegment(0);
            self.filter();
        }
        self.update_places(&path);
        self.load();
    }

    pub(super) fn refresh(&self) {
        if self.ivars().window.isVisible() && !self.ivars().notes_view.isHidden() {
            self.load();
        }
    }

    pub(super) fn refresh_project(&self, project: &Path) {
        if self.ivars().root.borrow().as_path() == project {
            self.refresh();
        }
    }

    fn load(&self) {
        let f = self.ivars();
        let generation = f.generation.get().wrapping_add(1);
        f.generation.set(generation);
        let root = f.root.borrow().clone();
        if root.as_os_str().is_empty() {
            return;
        }
        with_app(|app| {
            let manager = app.manager.clone();
            app.runtime.spawn_blocking(move || {
                let result = manager
                    .store_for(&root)
                    .map_err(|e| e.message)
                    .and_then(|store| {
                        let entries = store.entries(&STATUSES).map_err(|e| e.to_string())?;
                        Ok((store, entries))
                    });
                on_main(move |app| {
                    let Some(window) = app.notes.get() else {
                        return;
                    };
                    let f = window.ivars();
                    if f.generation.get() != generation {
                        return;
                    }
                    match result {
                        Ok((store, entries)) => {
                            let root = store.root().to_owned();
                            let already_loaded = f.store.replace(Some(store)).is_some();
                            f.root.replace(root.clone());
                            if root != app.inbox {
                                f.last_folder.replace(Some(root.clone()));
                            }
                            window.update_places(&root);
                            if already_loaded && *f.entries.borrow() == entries {
                                return;
                            }
                            f.entries.replace(entries);
                            window.filter();
                        }
                        Err(message) => {
                            f.store.borrow_mut().take();
                            f.entries.borrow_mut().clear();
                            window.filter();
                            detail::empty(window, "Couldn’t read notes", &message);
                        }
                    }
                });
            });
        });
    }

    fn filter(&self) {
        let f = self.ivars();
        let filter = f.tabs.selectedSegment();
        let entries = f.entries.borrow();
        let visible: Vec<_> = entries
            .iter()
            .enumerate()
            .filter(|(_, (n, _))| tab(&n.front.status) == filter)
            .map(|(i, _)| i)
            .collect();
        let row = visible
            .iter()
            .position(|i| Some(entries[*i].0.front.id) == f.selected.get())
            .unwrap_or(0);
        let has_rows = !visible.is_empty();
        f.visible.replace(visible);
        drop(entries);
        f.selecting.set(true);
        f.table.reloadData();
        if has_rows {
            f.table
                .selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
            f.table.scrollRowToVisible(row as isize);
        }
        f.selecting.set(false);
        self.show_selection();
    }

    fn selected_index(&self) -> Option<usize> {
        let f = self.ivars();
        let row = usize::try_from(f.table.selectedRow()).ok()?;
        f.visible.borrow().get(row).copied()
    }

    fn show_selection(&self) {
        let f = self.ivars();
        let id = self
            .selected_index()
            .map(|i| f.entries.borrow()[i].0.front.id);
        if f.selected.replace(id) != id {
            f.context.set(false);
        }
        self.render_detail();
    }

    fn render_detail(&self) {
        let f = self.ivars();
        if let Some(i) = self.selected_index() {
            let entries = f.entries.borrow();
            detail::actions(self, Some(&entries[i].0.front.status));
            detail::show(self, &entries[i].0, &entries[i].1);
        } else {
            detail::actions(self, None);
            let (title, body) = match f.tabs.selectedSegment() {
                1 => (
                    "No notes to verify",
                    "Agent fixes appear here when they’re ready to check.",
                ),
                2 => ("No closed notes", "Notes you’ve verified appear here."),
                _ => (
                    "No open notes",
                    "Capture a note during a review, or choose another project.",
                ),
            };
            detail::empty(self, title, body);
        }
    }

    fn action_note(&self) -> Option<(Arc<NoteStore>, Note)> {
        let f = self.ivars();
        let id = self.selected_index()?;
        Some((f.store.borrow().clone()?, f.entries.borrow()[id].0.clone()))
    }

    fn action_files(&self) -> Option<NoteFiles> {
        let id = self.selected_index()?;
        Some(self.ivars().entries.borrow()[id].1.clone())
    }

    fn write(
        &self,
        store: Arc<NoteStore>,
        edit: impl FnOnce(&NoteStore) -> Result<(), StoreError> + Send + 'static,
    ) {
        with_app(|app| {
            app.runtime.spawn_blocking(move || {
                let result = edit(&store);
                on_main(move |app| {
                    app.notes_changed(store.root());
                    if let Err(error) = result {
                        alerts::message(app.mtm, "Couldn’t update note", &error.to_string());
                    }
                });
            });
        });
    }
}
