use super::{alerts, with_app};
use crate::review::ActiveReviewInfo;
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, rc::Retained, runtime::AnyObject, sel,
};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem,
    NSVariableStatusItemLength,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString, NSURL, NSUserDefaults, ns_string};
use std::path::{Path, PathBuf};

pub fn status_title(active: bool, open: usize) -> String {
    if active {
        format!("◎ {open}")
    } else {
        "◎".into()
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct MenuActions;
    unsafe impl NSObjectProtocol for MenuActions {}
    impl MenuActions {
        #[unsafe(method(startReview:))]
        fn start(&self, _: &AnyObject) {
            if let Some(request) = alerts::review_request(self.mtm()) { with_app(|app| app.start_menu(request)); }
        }
        #[unsafe(method(showNotes:))]
        fn show_notes(&self, _: &AnyObject) { with_app(|app| app.show_notes()); }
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
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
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
                ns_string!("Start review…"),
                Some(sel!(startReview:)),
                empty,
            );
            start.setTarget(Some(&actions));
            let notes = menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("Show Notes in Finder"),
                Some(sel!(showNotes:)),
                empty,
            );
            notes.setTarget(Some(&actions));
            let end = menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("End review"),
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
