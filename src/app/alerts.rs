use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication, NSTextField};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, ns_string};
use std::path::Path;

pub fn message(mtm: MainThreadMarker, title: &str, body: &str) {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(body));
    alert.addButtonWithTitle(ns_string!("OK"));
    NSApplication::sharedApplication(mtm).activate();
    alert.runModal();
}

pub fn confirm_switch(mtm: MainThreadMarker, active: &Path, requested: &Path) -> bool {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(ns_string!("Start a different review?"));
    alert.setInformativeText(&NSString::from_str(&format!(
        "End the review of {} and save new notes in {}?",
        active.display(),
        requested.display()
    )));
    alert.addButtonWithTitle(ns_string!("Switch Review"));
    alert.addButtonWithTitle(ns_string!("Cancel"));
    NSApplication::sharedApplication(mtm).activate();
    alert.runModal() == NSAlertFirstButtonReturn
}

pub fn review_url(mtm: MainThreadMarker) -> Option<String> {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(ns_string!("Start review"));
    alert.setInformativeText(ns_string!(
        "Enter the website address. Notes from this review go to your inbox."
    ));
    let field = NSTextField::initWithFrame(
        mtm.alloc(),
        NSRect::new(NSPoint::ZERO, NSSize::new(320., 26.)),
    );
    field.setPlaceholderString(Some(ns_string!("localhost:4321")));
    alert.setAccessoryView(Some(&field));
    alert.window().setInitialFirstResponder(Some(&field));
    alert.addButtonWithTitle(ns_string!("Start Review"));
    alert.addButtonWithTitle(ns_string!("Cancel"));
    NSApplication::sharedApplication(mtm).activate();
    if alert.runModal() != NSAlertFirstButtonReturn {
        return None;
    }
    let text = field.stringValue().to_string();
    let url = text.trim();
    (!url.is_empty()).then(|| url.to_owned())
}
