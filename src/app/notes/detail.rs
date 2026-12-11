use super::{Mask, NotesWindow, frame};
use crate::store::{
    NoteFiles,
    note::{Note, Source, Status},
};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained, runtime::Sel, sel,
};
use objc2_app_kit::*;
use objc2_foundation::{NSObjectProtocol, NSPoint, NSSize, NSString, NSURL, ns_string};
use std::path::Path;

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    struct Document;
    unsafe impl NSObjectProtocol for Document {}
    impl Document {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool { true }
    }
);

fn image(path: &Path) -> Option<Retained<NSImage>> {
    let url = NSURL::from_file_path(path)?;
    NSImage::initWithContentsOfURL(NSImage::alloc(), &url)
}

fn source_label(source: &Source, full: bool) -> String {
    let path = Path::new(&source.file);
    let file = if full {
        &source.file
    } else {
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&source.file)
    };
    match source.line {
        Some(line) => format!("{file}:{line}"),
        None => file.to_string(),
    }
}

pub(super) fn row(mtm: MainThreadMarker, note: &Note, files: &NoteFiles) -> Retained<NSView> {
    let cell = NSTableCellView::initWithFrame(mtm.alloc(), frame(0., 0., 254., 56.));
    let preview = NSImageView::initWithFrame(mtm.alloc(), frame(5., 7., 50., 42.));
    preview.setImage(image(&files.crop).as_deref());
    preview.setImageScaling(NSImageScaling::ScaleProportionallyDown);
    preview.setAccessibilityElement(false);
    cell.addSubview(&preview);
    let title = note
        .text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("Image note");
    let text = NSTextField::wrappingLabelWithString(&NSString::from_str(title), mtm);
    text.setUsesSingleLineMode(false);
    text.setMaximumNumberOfLines(2);
    text.setFrame(frame(65., 18., 185., 35.));
    text.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
    text.setToolTip(Some(&NSString::from_str(title)));
    text.setAutoresizingMask(Mask::ViewWidthSizable);
    cell.addSubview(&text);
    let mut subtitle = format!("#{}", note.front.id);
    if let Some(source) = &note.front.source {
        subtitle.push_str("  ·  ");
        subtitle.push_str(&source_label(source, false));
    } else if let Some(context) = note.front.url.as_ref().or(note.front.app.as_ref()) {
        subtitle.push_str("  ·  ");
        subtitle.push_str(context);
    }
    let sub = NSTextField::labelWithString(&NSString::from_str(&subtitle), mtm);
    sub.setTextColor(Some(&NSColor::secondaryLabelColor()));
    sub.setFont(Some(&NSFont::systemFontOfSize(11.)));
    sub.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    sub.setFrame(frame(65., 2., 185., 16.));
    sub.setAutoresizingMask(Mask::ViewWidthSizable);
    cell.addSubview(&sub);
    cell.setAccessibilityLabel(Some(&NSString::from_str(&format!("{title}, {subtitle}"))));
    unsafe {
        cell.setTextField(Some(&text));
        cell.setImageView(Some(&preview));
    }
    Retained::into_super(cell)
}

fn stack(mtm: MainThreadMarker, vertical: bool) -> Retained<NSStackView> {
    let view = NSStackView::new(mtm);
    let (orientation, alignment) = if vertical {
        (
            NSUserInterfaceLayoutOrientation::Vertical,
            NSLayoutAttribute::Leading,
        )
    } else {
        (
            NSUserInterfaceLayoutOrientation::Horizontal,
            NSLayoutAttribute::CenterY,
        )
    };
    view.setOrientation(orientation);
    view.setAlignment(alignment);
    view.setDistribution(NSStackViewDistribution::Fill);
    view.setSpacing(if vertical { 10. } else { 8. });
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view
}

fn fill(stack: &NSStackView, view: &NSView) {
    stack.addArrangedSubview(view);
    view.widthAnchor()
        .constraintEqualToAnchor(&stack.widthAnchor())
        .setActive(true);
}

fn document(owner: &NotesWindow) -> Retained<NSStackView> {
    let mtm = owner.mtm();
    let scroll = &owner.ivars().detail;
    let clip = scroll.contentView();
    let doc: Retained<Document> =
        unsafe { msg_send![mtm.alloc::<Document>(), initWithFrame:clip.bounds()] };
    doc.setTranslatesAutoresizingMaskIntoConstraints(false);
    let content = stack(mtm, true);
    doc.addSubview(&content);
    scroll.setDocumentView(Some(&doc));
    doc.widthAnchor()
        .constraintEqualToAnchor(&clip.widthAnchor())
        .setActive(true);
    content
        .leadingAnchor()
        .constraintEqualToAnchor_constant(&doc.leadingAnchor(), 22.)
        .setActive(true);
    content
        .trailingAnchor()
        .constraintEqualToAnchor_constant(&doc.trailingAnchor(), -22.)
        .setActive(true);
    content
        .topAnchor()
        .constraintEqualToAnchor_constant(&doc.topAnchor(), 22.)
        .setActive(true);
    content
        .bottomAnchor()
        .constraintEqualToAnchor_constant(&doc.bottomAnchor(), -24.)
        .setActive(true);
    doc.scrollPoint(NSPoint::ZERO);
    content
}

fn label(stack: &NSStackView, text: &str, size: f64, bold: bool, secondary: bool) {
    let field = NSTextField::wrappingLabelWithString(&NSString::from_str(text), stack.mtm());
    let font = if bold {
        NSFont::boldSystemFontOfSize(size)
    } else {
        NSFont::systemFontOfSize(size)
    };
    field.setFont(Some(&font));
    if secondary {
        field.setTextColor(Some(&NSColor::secondaryLabelColor()));
    }
    field.setSelectable(true);
    field.setAllowsEditingTextAttributes(false);
    fill(stack, &field);
}

fn button(owner: &NotesWindow, title: &str, action: Sel) -> Retained<NSButton> {
    unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(title),
            Some(owner),
            Some(action),
            owner.mtm(),
        )
    }
}

fn picture(parent: &NSStackView, path: &Path, title: &str, height: f64) -> Retained<NSStackView> {
    let mtm = parent.mtm();
    let column = stack(mtm, true);
    label(&column, title, 11., true, true);
    let border = NSBox::new(mtm);
    border.setBoxType(NSBoxType::Custom);
    border.setBorderWidth(1.);
    border.setCornerRadius(7.);
    border.setBorderColor(&NSColor::separatorColor());
    border.setFillColor(&NSColor::controlBackgroundColor());
    border.setContentViewMargins(NSSize::new(8., 8.));
    if let Some(img) = image(path) {
        let view = NSImageView::new(mtm);
        view.setImage(Some(&img));
        view.setImageScaling(NSImageScaling::ScaleProportionallyDown);
        view.setAccessibilityLabel(Some(&NSString::from_str(&format!("{title} screenshot"))));
        border.setContentView(Some(&view));
    } else {
        let missing = NSTextField::labelWithString(ns_string!("Screenshot unavailable"), mtm);
        missing.setAlignment(NSTextAlignment::Center);
        border.setContentView(Some(&missing));
    }
    fill(&column, &border);
    border
        .heightAnchor()
        .constraintEqualToConstant(height)
        .setActive(true);
    parent.addArrangedSubview(&column);
    column
}

pub(super) fn empty(owner: &NotesWindow, title: &str, body: &str) {
    let content = document(owner);
    label(&content, title, 19., true, false);
    label(&content, body, 13., false, true);
}

pub(super) fn show(owner: &NotesWindow, note: &Note, files: &NoteFiles) {
    let mtm = owner.mtm();
    let content = document(owner);
    let mut caption = format!("Note #{}", note.front.id);
    if let Some(source) = &note.front.source {
        caption.push_str("  ·  ");
        caption.push_str(&source_label(source, true));
    }
    label(&content, &caption, 12., false, true);
    if !note.text.trim().is_empty() {
        label(&content, &note.text, 17., true, false);
    }
    let context = owner.ivars().context.get();
    let photos = stack(mtm, false);
    photos.setDistribution(NSStackViewDistribution::FillEqually);
    fill(&content, &photos);
    let (file, title) = if context {
        (&files.context, "Context")
    } else {
        (&files.crop, "Selection")
    };
    let height = if files.after.is_some() { 170. } else { 195. };
    picture(&photos, file, title, height);
    if let Some(after) = &files.after {
        picture(&photos, after, "After", height);
    }
    let toolbar = stack(mtm, false);
    toolbar.addArrangedSubview(&button(
        owner,
        if context {
            "Show Selection"
        } else {
            "Show Context"
        },
        sel!(changeImage:),
    ));
    content.addArrangedSubview(&toolbar);

    if let Some(summary) = note.agent.as_deref() {
        label(&content, "Agent’s fix", 12., true, true);
        label(&content, summary, 14., false, false);
    }
    if let Some(reason) = note.front.after_skipped.as_deref() {
        label(
            &content,
            &format!("No after-image: {reason}"),
            12.,
            false,
            true,
        );
    }
    if !note.follow_ups.is_empty() {
        label(&content, "Follow-ups", 12., true, true);
        for item in &note.follow_ups {
            label(&content, &item.text, 14., false, false);
        }
    }
    let location = note.front.url.as_ref().or(note.front.app.as_ref());
    if let Some(location) = location {
        label(&content, location, 12., false, true);
    }
    if let Some(target) = &note.front.target {
        label(&content, &target.selector, 12., false, true);
    }
}

pub(super) fn actions(owner: &NotesWindow, status: Option<&Status>) {
    let f = owner.ivars();
    let bar = &f.actions;
    let controls: &[(&str, Sel)] = match status {
        Some(Status::Open | Status::Reopened) => &[
            ("Edit Note…", sel!(editNote:)),
            ("Re-crop…", sel!(recropNote:)),
            ("Delete…", sel!(deleteNote:)),
        ],
        Some(Status::Resolved) => &[
            ("Close Note", sel!(closeNote:)),
            ("Reopen…", sel!(reopenNote:)),
        ],
        _ => &[],
    };
    for child in bar.subviews() {
        child.removeFromSuperview();
    }
    let height = if controls.is_empty() {
        0.
    } else {
        bar.frame().size.height
    };
    let mut rect = f.detail.frame();
    rect.size.height += rect.origin.y - height;
    rect.origin.y = height;
    f.detail.setFrame(rect);
    bar.setHidden(controls.is_empty());
    if controls.is_empty() {
        return;
    }
    let rule = NSBox::initWithFrame(
        owner.mtm().alloc(),
        frame(0., height - 1., bar.bounds().size.width, 1.),
    );
    rule.setBoxType(NSBoxType::Separator);
    rule.setAutoresizingMask(Mask::ViewWidthSizable);
    bar.addSubview(&rule);
    let mut x = 20.;
    for &(name, action) in controls {
        let control = button(owner, name, action);
        control.sizeToFit();
        control.setFrameOrigin(NSPoint::new(x, (height - control.frame().size.height) / 2.));
        x += control.frame().size.width + 8.;
        bar.addSubview(&control);
    }
}

pub(super) fn confirm_delete(mtm: MainThreadMarker, id: u32) -> bool {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&format!(
        "Move note {id} to the Trash?"
    )));
    alert.setInformativeText(ns_string!(
        "Its text and screenshots move to the Trash. Agents won’t see this note again."
    ));
    alert
        .addButtonWithTitle(ns_string!("Move to Trash"))
        .setHasDestructiveAction(true);
    alert.addButtonWithTitle(ns_string!("Cancel"));
    alert.runModal() == NSAlertFirstButtonReturn
}

pub(super) fn input(
    mtm: MainThreadMarker,
    title: &str,
    action: &str,
    original: &str,
    required: bool,
) -> Option<String> {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(ns_string!(""));
    alert.addButtonWithTitle(&NSString::from_str(action));
    alert.addButtonWithTitle(ns_string!("Cancel"));
    let scroll = NSScrollView::initWithFrame(mtm.alloc(), frame(0., 0., 360., 100.));
    scroll.setBorderType(NSBorderType::BezelBorder);
    scroll.setHasVerticalScroller(true);
    let field = NSTextView::initWithFrame(mtm.alloc(), scroll.contentView().bounds());
    field.setRichText(false);
    field.setAllowsUndo(true);
    field.setFont(Some(&NSFont::systemFontOfSize(14.)));
    field.setTextContainerInset(NSSize::new(5., 5.));
    field.setHorizontallyResizable(false);
    field.setVerticallyResizable(true);
    field.setAutoresizingMask(Mask::ViewWidthSizable);
    if let Some(container) = unsafe { field.textContainer() } {
        container.setWidthTracksTextView(true);
    }
    field.setString(&NSString::from_str(original));
    scroll.setDocumentView(Some(&field));
    alert.setAccessoryView(Some(&scroll));
    alert.window().setInitialFirstResponder(Some(&field));
    loop {
        if alert.runModal() != NSAlertFirstButtonReturn {
            return None;
        }
        let result = field.string().to_string();
        if !required || !result.trim().is_empty() {
            return Some(result);
        }
        alert.setInformativeText(ns_string!("Add a follow-up for the agent."));
    }
}
