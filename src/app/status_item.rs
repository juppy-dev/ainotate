use super::{alerts, browser, with_app};
use crate::review::ActiveReviewInfo;
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
    sel,
};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSApplicationDelegate, NSCellImagePosition, NSImage, NSMenu,
    NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{
    NSData, NSObject, NSObjectProtocol, NSString, NSURL, NSUserDefaults, ns_string,
};
use std::path::{Path, PathBuf};

/// The text beside the menu bar icon: the open-note count during a review.
pub fn status_title(active: bool, open: usize) -> String {
    if active {
        open.to_string()
    } else {
        String::new()
    }
}

const MENU_ICON: &[u8] = include_bytes!("../../assets/menubarTemplate.svg");

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct MenuActions;
    unsafe impl NSObjectProtocol for MenuActions {}
    unsafe impl NSApplicationDelegate for MenuActions {
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _: &NSApplication, _: bool) -> bool {
            with_app(|app| app.open_notes());
            true
        }
    }
    impl MenuActions {
        #[unsafe(method(startReview:))]
        fn start(&self, _: &AnyObject) {
            if let Some(request) = alerts::review_request(self.mtm()) { with_app(|app| app.start_menu(request)); }
        }
        #[unsafe(method(openNotes:))]
        fn open_notes(&self, _: &AnyObject) { with_app(|app| app.open_notes()); }
        #[unsafe(method(newWindow:))]
        fn new_window(&self, _: &AnyObject) { with_app(|app| app.new_window()); }
        #[unsafe(method(toggleLocalWindow:))]
        fn toggle_local_window(&self, item: &NSMenuItem) {
            let enabled = !browser::native_local_reviews();
            browser::set_native_local_reviews(enabled);
            item.setState(isize::from(enabled));
        }
        #[unsafe(method(showNotesInFinder:))]
        fn show_notes_in_finder(&self, _: &AnyObject) { with_app(|app| app.show_notes_in_finder()); }
        #[unsafe(method(endReview:))]
        fn end(&self, _: &AnyObject) { with_app(|app| app.end_review()); }
        #[unsafe(method(quit:))]
        fn quit(&self, _: &AnyObject) { NSApplication::sharedApplication(self.mtm()).terminate(None); }
    }
);

pub struct StatusItem {
    item: Retained<NSStatusItem>,
    header: Retained<NSMenuItem>,
    shortcuts: Retained<NSMenuItem>,
    end: Retained<NSMenuItem>,
    recent_key: Retained<NSString>,
    _actions: Retained<MenuActions>,
}

impl StatusItem {
    pub fn new(mtm: MainThreadMarker, inbox: &Path) -> Self {
        let actions: Retained<MenuActions> =
            unsafe { objc2::msg_send![mtm.alloc::<MenuActions>(), init] };
        let app = NSApplication::sharedApplication(mtm);
        app.setDelegate(Some(ProtocolObject::from_ref(&*actions)));
        set_application_menu(mtm, &app, &actions);
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        if let Some(button) = item.button(mtm) {
            let icon = NSImage::initWithData(mtm.alloc(), &NSData::with_bytes(MENU_ICON));
            if let Some(icon) = &icon {
                // A template image follows the menu bar's light, dark, and highlighted styles.
                icon.setTemplate(true);
            }
            button.setImage(icon.as_deref());
            button.setImagePosition(NSCellImagePosition::ImageLeft);
        }
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        let empty = ns_string!("");
        // The status item retains its menu; menu targets are weak and live alongside it.
        let (header, shortcuts, end) = unsafe {
            let header =
                menu.addItemWithTitle_action_keyEquivalent(ns_string!("No review"), None, empty);
            header.setEnabled(false);
            let shortcuts = menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("Select an area  ⌃⌥⇧⌘A     Full display  ⌃⌥⇧⌘S"),
                None,
                empty,
            );
            shortcuts.setEnabled(false);
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            let start = menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("Start Review"),
                Some(sel!(startReview:)),
                empty,
            );
            start.setTarget(Some(&actions));
            let window = menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("New Window"),
                Some(sel!(newWindow:)),
                ns_string!("n"),
            );
            window.setTarget(Some(&actions));
            let native = menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("Use Native Window for Local Reviews"),
                Some(sel!(toggleLocalWindow:)),
                empty,
            );
            native.setTarget(Some(&actions));
            native.setState(isize::from(browser::native_local_reviews()));
            native.setToolTip(Some(ns_string!(
                "Use WebKit for new localhost reviews. Hosted pages open in review Chrome."
            )));
            let open = menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("Open Notes"),
                Some(sel!(openNotes:)),
                ns_string!("l"),
            );
            open.setTarget(Some(&actions));
            let notes = menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("Show Notes in Finder"),
                Some(sel!(showNotesInFinder:)),
                empty,
            );
            notes.setTarget(Some(&actions));
            let end = menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("End Review"),
                Some(sel!(endReview:)),
                empty,
            );
            end.setTarget(Some(&actions));
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            let quit = menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("Quit ainotate"),
                Some(sel!(quit:)),
                ns_string!("q"),
            );
            quit.setTarget(Some(&actions));
            (header, shortcuts, end)
        };
        item.setMenu(Some(&menu));
        let status = Self {
            item,
            header,
            shortcuts,
            end,
            recent_key: NSString::from_str(&format!("lastNotesDirectory-{}", inbox.display())),
            _actions: actions,
        };
        status.update(mtm, None, 0);
        status
    }
    pub fn remember_notes(&self, dir: &Path) {
        if let Some(url) = NSURL::from_directory_path(dir) {
            NSUserDefaults::standardUserDefaults().setURL_forKey(Some(&url), &self.recent_key);
        }
    }
    pub fn last_notes(&self) -> Option<PathBuf> {
        NSUserDefaults::standardUserDefaults()
            .URLForKey(&self.recent_key)?
            .to_file_path()
    }
    pub fn update(&self, mtm: MainThreadMarker, review: Option<&ActiveReviewInfo>, open: usize) {
        let header = review
            .map(|r| {
                format!(
                    "Reviewing {} — {}",
                    r.url,
                    r.project_root
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                )
            })
            .unwrap_or_else(|| "No review".into());
        self.header.setTitle(&NSString::from_str(&header));
        self.shortcuts.setHidden(review.is_none());
        self.end.setEnabled(review.is_some());
        if let Some(button) = self.item.button(mtm) {
            button.setTitle(&NSString::from_str(&status_title(review.is_some(), open)));
            button.setToolTip(Some(&NSString::from_str(&format!("ainotate · {header}"))));
            let count = if open == 1 {
                "1 open note".into()
            } else {
                format!("{open} open notes")
            };
            let label = if review.is_some() {
                format!("ainotate, {count}. {header}")
            } else {
                "ainotate, no review".into()
            };
            button.setAccessibilityLabel(Some(&NSString::from_str(&label)));
        }
    }
}

fn set_application_menu(mtm: MainThreadMarker, app: &NSApplication, actions: &MenuActions) {
    let main = NSMenu::new(mtm);
    let submenu = |title: &NSString| {
        let item = NSMenuItem::new(mtm);
        let menu = NSMenu::initWithTitle(mtm.alloc(), title);
        item.setSubmenu(Some(&menu));
        main.addItem(&item);
        menu
    };
    unsafe {
        let application = submenu(ns_string!("ainotate"));
        application.addItemWithTitle_action_keyEquivalent(
            ns_string!("Quit ainotate"),
            Some(sel!(terminate:)),
            ns_string!("q"),
        );
        let file = submenu(ns_string!("File"));
        let new_window = file.addItemWithTitle_action_keyEquivalent(
            ns_string!("New Window"),
            Some(sel!(newWindow:)),
            ns_string!("n"),
        );
        new_window.setTarget(Some(actions));
        let edit = submenu(ns_string!("Edit"));
        for (title, action, key) in [
            (ns_string!("Undo"), sel!(undo:), ns_string!("z")),
            (ns_string!("Redo"), sel!(redo:), ns_string!("Z")),
            (ns_string!("Cut"), sel!(cut:), ns_string!("x")),
            (ns_string!("Copy"), sel!(copy:), ns_string!("c")),
            (ns_string!("Paste"), sel!(paste:), ns_string!("v")),
            (ns_string!("Select All"), sel!(selectAll:), ns_string!("a")),
        ] {
            edit.addItemWithTitle_action_keyEquivalent(title, Some(action), key);
        }
        let window = submenu(ns_string!("Window"));
        let notes = window.addItemWithTitle_action_keyEquivalent(
            ns_string!("Open Notes"),
            Some(sel!(openNotes:)),
            ns_string!("l"),
        );
        notes.setTarget(Some(actions));
        window.addItemWithTitle_action_keyEquivalent(
            ns_string!("Close Window"),
            Some(sel!(performClose:)),
            ns_string!("w"),
        );
    }
    app.setMainMenu(Some(&main));
}
