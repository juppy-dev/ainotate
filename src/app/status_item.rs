use super::{alerts, with_app};
use crate::review::ActiveReviewInfo;
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, rc::Retained, runtime::AnyObject, sel,
};
use objc2_app_kit::{
    NSApplication, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString, ns_string};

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
            if let Some(url) = alerts::review_url(self.mtm()) { with_app(|app| app.start_menu(url)); }
        }
        #[unsafe(method(endReview:))]
        fn end(&self, _: &AnyObject) { with_app(|app| app.end_review()); }
        #[unsafe(method(quit:))]
        fn quit(&self, _: &AnyObject) { NSApplication::sharedApplication(self.mtm()).terminate(None); }
    }
);

pub struct StatusItem {
    item: Retained<NSStatusItem>,
    header: Retained<NSMenuItem>,
    end: Retained<NSMenuItem>,
    _actions: Retained<MenuActions>,
}

impl StatusItem {
    pub fn new(mtm: MainThreadMarker) -> Self {
        let actions: Retained<MenuActions> =
            unsafe { objc2::msg_send![mtm.alloc::<MenuActions>(), init] };
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        let empty = ns_string!("");
        // The status item retains its menu; menu targets are weak and live alongside it.
        let (header, end) = unsafe {
            let header =
                menu.addItemWithTitle_action_keyEquivalent(ns_string!("No review"), None, empty);
            header.setEnabled(false);
            let start = menu.addItemWithTitle_action_keyEquivalent(
                ns_string!("Start review…"),
                Some(sel!(startReview:)),
                empty,
            );
            start.setTarget(Some(&actions));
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
            (header, end)
        };
        item.setMenu(Some(&menu));
        let status = Self {
            item,
            header,
            end,
            _actions: actions,
        };
        status.update(mtm, None, 0);
        status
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
        self.end.setEnabled(review.is_some());
        if let Some(button) = self.item.button(mtm) {
            button.setTitle(&NSString::from_str(&status_title(review.is_some(), open)));
            button.setToolTip(Some(&NSString::from_str(&format!("ainotate · {header}"))));
        }
    }
}
