use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::ProtocolObject, sel,
};
use objc2_app_kit::*;
use objc2_foundation::{
    NSNotification, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, ns_string,
};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
};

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

pub(super) struct ReviewRequest {
    pub url: String,
    pub project: Option<PathBuf>,
}

struct Fields {
    website: Retained<NSTextField>,
    destination: Retained<NSPopUpButton>,
    start: Retained<NSButton>,
    project: RefCell<Option<PathBuf>>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Fields]
    struct ReviewForm;
    unsafe impl NSObjectProtocol for ReviewForm {}
    unsafe impl NSControlTextEditingDelegate for ReviewForm {
        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, _: &NSNotification) {
            let fields = self.ivars();
            fields.start.setEnabled(!fields.website.stringValue().to_string().trim().is_empty());
        }
    }
    unsafe impl NSTextFieldDelegate for ReviewForm {}
    impl ReviewForm {
        #[unsafe(method(changeDestination:))]
        fn change_destination(&self, sender: &NSPopUpButton) {
            if sender.indexOfSelectedItem() == 0 {
                self.set_project(None);
                return;
            }
            if sender.indexOfSelectedItem() == 1 {
                return;
            }
            if let Some(path) = choose_folder(self.mtm()) {
                self.set_project(Some(path));
            } else {
                sender.selectItemAtIndex(isize::from(self.ivars().project.borrow().is_some()));
            }
        }
    }
);

pub(super) fn choose_folder(mtm: MainThreadMarker) -> Option<PathBuf> {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setTitle(Some(ns_string!("Choose a project folder")));
    panel.setPrompt(Some(ns_string!("Choose Folder")));
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setAllowsMultipleSelection(false);
    if panel.runModal() == NSModalResponseOK {
        return panel.URL()?.to_file_path();
    }
    None
}

impl ReviewForm {
    fn new(mtm: MainThreadMarker, start: Retained<NSButton>) -> Retained<Self> {
        let frame = |x, y, w, h| NSRect::new(NSPoint::new(x, y), NSSize::new(w, h));
        let website = NSTextField::initWithFrame(mtm.alloc(), frame(0., 65., 320., 24.));
        website.setUsesSingleLineMode(true);
        website.setPlaceholderString(Some(ns_string!("localhost:4321")));
        website.setAccessibilityLabel(Some(ns_string!("Website address")));
        let destination =
            NSPopUpButton::initWithFrame_pullsDown(mtm.alloc(), frame(-2., 5., 324., 26.), false);
        destination.setAccessibilityLabel(Some(ns_string!("Save notes in")));
        destination.addItemWithTitle(ns_string!("Inbox"));
        destination.addItemWithTitle(ns_string!("Project folder"));
        destination.itemAtIndex(1).unwrap().setHidden(true);
        destination
            .menu()
            .unwrap()
            .addItem(&NSMenuItem::separatorItem(mtm));
        destination.addItemWithTitle(ns_string!("Choose Project Folder…"));
        destination.selectItemAtIndex(0);
        start.setEnabled(false);
        let this = mtm.alloc::<Self>().set_ivars(Fields {
            website,
            destination,
            start,
            project: RefCell::default(),
        });
        let this: Retained<Self> =
            unsafe { msg_send![super(this),initWithFrame:frame(0., 0., 320., 112.)] };
        let fields = this.ivars();
        for (title, y) in [
            (ns_string!("Website address"), 92.),
            (ns_string!("Save notes in"), 33.),
        ] {
            let label = NSTextField::labelWithString(title, mtm);
            label.setFrame(frame(0., y, 320., 17.));
            this.addSubview(&label);
        }
        this.addSubview(&fields.website);
        this.addSubview(&fields.destination);
        unsafe {
            fields
                .website
                .setDelegate(Some(ProtocolObject::from_ref(&*this)));
            fields.website.setNextKeyView(Some(&fields.destination));
            fields.destination.setTarget(Some(&this));
            fields.destination.setAction(Some(sel!(changeDestination:)));
        }
        this
    }

    fn set_project(&self, path: Option<PathBuf>) {
        let popup = &self.ivars().destination;
        let item = popup.itemAtIndex(1).unwrap();
        if let Some(path) = &path {
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy();
            item.setTitle(&NSString::from_str(&name));
            popup.setToolTip(Some(&NSString::from_str(&path.to_string_lossy())));
        } else {
            popup.setToolTip(None);
        }
        item.setHidden(path.is_none());
        popup.selectItemAtIndex(isize::from(path.is_some()));
        *self.ivars().project.borrow_mut() = path;
    }

    fn request(&self) -> Option<ReviewRequest> {
        let url = self.ivars().website.stringValue().to_string();
        let url = url.trim();
        (!url.is_empty()).then(|| ReviewRequest {
            url: url.to_owned(),
            project: self.ivars().project.borrow().clone(),
        })
    }
}

pub(super) fn review_request(mtm: MainThreadMarker) -> Option<ReviewRequest> {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(ns_string!("Start a review"));
    alert.setInformativeText(ns_string!(""));
    let form = ReviewForm::new(mtm, alert.addButtonWithTitle(ns_string!("Start Review")));
    alert.addButtonWithTitle(ns_string!("Cancel"));
    alert.setAccessoryView(Some(&form));
    alert
        .window()
        .setInitialFirstResponder(Some(&form.ivars().website));
    NSApplication::sharedApplication(mtm).activate();
    if alert.runModal() == NSAlertFirstButtonReturn {
        return form.request();
    }
    None
}
