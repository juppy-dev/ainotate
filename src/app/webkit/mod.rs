mod snapshot;

use super::{
    App,
    browser::{Surface, is_loopback, is_web_url},
    with_app,
};
use crate::{cli::normalize_url, geom::Rect};
use block2::DynBlock;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
    sel,
};
use objc2_app_kit::*;
use objc2_foundation::{
    NSDictionary, NSError, NSKeyValueChangeKey, NSKeyValueObservingOptions,
    NSObjectNSKeyValueObserverRegistration, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
    NSURL, NSURLRequest, ns_string,
};
use objc2_web_kit::{
    WKContentWorld, WKNavigation, WKNavigationAction, WKNavigationActionPolicy,
    WKNavigationDelegate, WKNavigationResponse, WKNavigationResponsePolicy, WKNavigationType,
    WKUserScript, WKUserScriptInjectionTime, WKWebView, WKWebViewConfiguration,
};
pub(super) use snapshot::{after_image, lookup};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    time::Instant,
};

type Mask = NSAutoresizingMaskOptions;
const BAR: f64 = 44.;

pub(super) struct Fields {
    web: Retained<WKWebView>,
    address: Retained<NSTextField>,
    annotate: Retained<NSButton>,
    status: Retained<NSTextField>,
    destination: RefCell<String>,
    capture: Cell<u64>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Fields]
    pub(super) struct LocalPage;
    unsafe impl NSObjectProtocol for LocalPage {}
    unsafe impl WKNavigationDelegate for LocalPage {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(&self, web: &WKWebView, action: &WKNavigationAction, reply: &DynBlock<dyn Fn(WKNavigationActionPolicy)>) {
            let request = unsafe { action.request() };
            let target = unsafe { action.targetFrame() };
            if target.as_ref().is_some_and(|frame| !unsafe { frame.isMainFrame() }) {
                reply.call((WKNavigationActionPolicy::Allow,));
                return;
            }
            let url = request.URL();
            if url.as_ref().is_some_and(|url| is_loopback(url)) {
                if target.is_some() {
                    reply.call((WKNavigationActionPolicy::Allow,));
                } else {
                    reply.call((WKNavigationActionPolicy::Cancel,));
                    unsafe { web.loadRequest(&request); }
                }
                return;
            }
            reply.call((WKNavigationActionPolicy::Cancel,));
            if let Some(url) = url {
                if unsafe { action.navigationType() } == WKNavigationType::LinkActivated && is_web_url(&url) {
                    Self::open_chrome_url(&url);
                } else {
                    self.offer_chrome(&url);
                }
            }
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn response(&self, _: &WKWebView, response: &WKNavigationResponse, reply: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>) {
            let url = unsafe { response.response().URL() };
            if unsafe { response.isForMainFrame() } && !url.as_ref().is_some_and(|url| is_loopback(url)) {
                reply.call((WKNavigationResponsePolicy::Cancel,));
                if let Some(url) = url { self.offer_chrome(&url); }
            } else {
                reply.call((WKNavigationResponsePolicy::Allow,));
            }
        }

        #[unsafe(method(webView:didStartProvisionalNavigation:))]
        fn started(&self, web: &WKWebView, _: Option<&WKNavigation>) {
            if let Some(url) = unsafe { web.URL() }.filter(|url| is_loopback(url)) {
                self.remember(&url);
            }
            self.show_status(Some("Loading local page…"));
        }
        #[unsafe(method(webView:didFinishNavigation:))]
        fn finished(&self, web: &WKWebView, _: Option<&WKNavigation>) {
            if let Some(url) = unsafe { web.URL() }.filter(|url| is_loopback(url)) {
                self.remember(&url);
                self.show_status(None);
            }
        }
        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn failed(&self, _: &WKWebView, _: Option<&WKNavigation>, error: &NSError) { self.navigation_error(error); }
        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn failed_provisional(&self, _: &WKWebView, _: Option<&WKNavigation>, error: &NSError) { self.navigation_error(error); }
        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn terminated(&self, _: &WKWebView) { self.show_status(Some("The page stopped responding. Choose Reload to open it again.")); }
    }
    impl LocalPage {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe_url(&self, key: Option<&NSString>, object: Option<&AnyObject>, change: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>, context: *mut c_void) {
            let f = self.ivars();
            if key.is_some_and(|k| k == ns_string!("URL"))
                && object.is_some_and(|o| std::ptr::eq(o, &*f.web as &AnyObject)) {
                if f.annotate.isEnabled() && f.address.currentEditor().is_none()
                    && let Some(url) = unsafe { f.web.URL() }.filter(|u| is_loopback(u)) {
                    self.remember(&url);
                }
            } else {
                unsafe { let _: () = msg_send![super(self), observeValueForKeyPath:key, ofObject:object, change:change, context:context]; }
            }
        }
        #[unsafe(method(visitAddress:))]
        fn visit(&self, field: &NSTextField) {
            self.open_address(&field.stringValue().to_string());
        }
        #[unsafe(method(reloadPage:))]
        fn reload(&self, _: &AnyObject) {
            let f = self.ivars();
            if f.annotate.isEnabled() {
                unsafe { f.web.reload(); }
            } else {
                self.open_address(&f.address.stringValue().to_string());
            }
        }
        #[unsafe(method(annotatePage:))]
        fn annotate(&self, _: &AnyObject) { with_app(App::annotate_page); }
        #[unsafe(method(pageNotes:))]
        fn notes(&self, _: &AnyObject) { with_app(App::open_notes); }
        #[unsafe(method(openInChrome:))]
        fn chrome(&self, _: &AnyObject) {
            let f = self.ivars();
            if !attached() {
                self.start_review(&f.address.stringValue().to_string(), Surface::Chrome);
                return;
            }
            let url = if f.annotate.isEnabled() {
                unsafe { f.web.URL() }.and_then(|u| u.absoluteString()).map(|s| s.to_string())
            } else { None };
            let address = url.unwrap_or_else(|| f.destination.borrow().clone());
            if let Some(url) = NSURL::URLWithString(&NSString::from_str(&address)).filter(|u| is_web_url(u)) {
                Self::open_chrome_url(&url);
            }
        }
    }
);

fn attached() -> bool {
    let mut attached = false;
    with_app(|app| attached = app.page_attached());
    attached
}

impl LocalPage {
    pub fn new(mtm: MainThreadMarker, bounds: NSRect) -> Retained<Self> {
        let w = bounds.size.width;
        let h = bounds.size.height;
        let fill = Mask::ViewWidthSizable | Mask::ViewHeightSizable;
        let web = unsafe {
            let config = WKWebViewConfiguration::new(mtm);
            let sources =
                WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                    mtm.alloc(),
                    &NSString::from_str(include_str!("astro_sources.js")),
                    WKUserScriptInjectionTime::AtDocumentStart,
                    true,
                    &WKContentWorld::defaultClientWorld(mtm),
                );
            config.userContentController().addUserScript(&sources);
            WKWebView::initWithFrame_configuration(
                mtm.alloc(),
                NSRect::new(NSPoint::ZERO, NSSize::new(w, h - BAR)),
                &config,
            )
        };
        web.setAutoresizingMask(fill);
        let address = NSTextField::textFieldWithString(ns_string!(""), mtm);
        address.setUsesSingleLineMode(true);
        if let Some(cell) = address.cell() {
            cell.setSendsActionOnEndEditing(false);
        }
        address.setAccessibilityLabel(Some(ns_string!("Website address")));
        address.setPlaceholderString(Some(ns_string!("localhost:4321")));
        let status = NSTextField::wrappingLabelWithString(ns_string!("Loading local page…"), mtm);
        status.setAlignment(NSTextAlignment::Center);
        status.setFrame(NSRect::new(
            NSPoint::new(18., (h - BAR) / 2. - 20.),
            NSSize::new(w - 36., 40.),
        ));
        status.setAutoresizingMask(
            Mask::ViewWidthSizable | Mask::ViewMinYMargin | Mask::ViewMaxYMargin,
        );
        let button = |title, action| unsafe {
            NSButton::buttonWithTitle_target_action(title, None, Some(action), mtm)
        };
        let annotate = button(ns_string!("Annotate"), sel!(annotatePage:));
        annotate.setEnabled(false);
        let this = mtm.alloc::<Self>().set_ivars(Fields {
            web,
            address,
            annotate,
            status,
            destination: RefCell::default(),
            capture: Cell::default(),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: bounds] };
        this.setAutoresizingMask(fill);
        let f = this.ivars();
        this.addSubview(&f.web);
        this.addSubview(&f.status);
        let mut right = w - 8.;
        for control in [
            button(ns_string!("Notes"), sel!(pageNotes:)),
            f.annotate.clone(),
            button(ns_string!("Open in Chrome"), sel!(openInChrome:)),
            button(ns_string!("Reload"), sel!(reloadPage:)),
        ] {
            control.sizeToFit();
            let size = control.frame().size;
            right -= size.width;
            control.setFrameOrigin(NSPoint::new(right, h - (BAR + size.height) / 2.));
            control.setAutoresizingMask(Mask::ViewMinXMargin | Mask::ViewMinYMargin);
            unsafe {
                control.setTarget(Some(&this));
            }
            this.addSubview(&control);
            right -= 4.;
        }
        f.address.setFrame(NSRect::new(
            NSPoint::new(12., h - 33.),
            NSSize::new(right - 16., 22.),
        ));
        f.address
            .setAutoresizingMask(Mask::ViewWidthSizable | Mask::ViewMinYMargin);
        this.addSubview(&f.address);
        unsafe {
            f.address.setTarget(Some(&this));
            f.address.setAction(Some(sel!(visitAddress:)));
            f.web
                .setNavigationDelegate(Some(ProtocolObject::from_ref(&*this)));
            f.web.addObserver_forKeyPath_options_context(
                &this,
                ns_string!("URL"),
                NSKeyValueObservingOptions::empty(),
                std::ptr::null_mut(),
            );
        }
        this
    }

    fn remember(&self, url: &NSURL) {
        if let Some(address) = url.absoluteString() {
            self.ivars().address.setStringValue(&address);
            self.ivars().destination.replace(address.to_string());
        }
    }

    pub(super) fn load(&self, url: &NSURL) {
        self.remember(url);
        self.show_status(Some("Loading local page…"));
        unsafe {
            self.ivars()
                .web
                .loadRequest(&NSURLRequest::requestWithURL(url));
        }
    }

    fn web_url(&self, address: &str) -> Option<(String, Retained<NSURL>)> {
        let address = normalize_url(address.trim());
        let url = NSURL::URLWithString(&NSString::from_str(&address)).filter(|u| is_web_url(u));
        if url.is_none() {
            self.show_status(Some("Enter an HTTP or HTTPS website address."));
        }
        Some((address, url?))
    }

    fn start_review(&self, address: &str, surface: Surface) {
        let Some((address, url)) = self.web_url(address) else {
            return;
        };
        self.remember(&url);
        self.show_status(Some("Starting review…"));
        with_app(|app| app.start_from_window(address, surface));
    }

    pub fn prompt(&self) {
        let f = self.ivars();
        f.address.setStringValue(ns_string!(""));
        f.destination.replace(String::new());
        self.ask_for_address();
    }

    pub fn ask_for_address(&self) {
        self.show_status(Some(
            "Enter a local address, such as localhost:4321, to review it here.",
        ));
    }

    pub fn opened_in_chrome(&self) {
        self.show_status(Some(
            "Opened in review Chrome. Enter a local address to review it here.",
        ));
    }

    fn open_address(&self, address: &str) {
        if !attached() {
            self.start_review(address, Surface::Native);
            return;
        }
        let Some((_, url)) = self.web_url(address) else {
            return;
        };
        if is_loopback(&url) {
            self.load(&url);
        } else {
            Self::open_chrome_url(&url);
            if let Some(current) = unsafe { self.ivars().web.URL() }.filter(|u| is_loopback(u)) {
                self.remember(&current);
            }
        }
    }

    fn open_chrome_url(url: &NSURL) {
        if let Some(address) = url.absoluteString() {
            with_app(|app| app.open_in_chrome(address.to_string()));
        }
    }

    pub fn detach(&self) {
        let web = &self.ivars().web;
        unsafe {
            web.removeObserver_forKeyPath(self, ns_string!("URL"));
            web.setNavigationDelegate(None);
            web.stopLoading();
        }
        self.removeFromSuperview();
    }

    fn offer_chrome(&self, url: &NSURL) {
        if is_web_url(url) {
            self.remember(url);
            self.show_status(Some(
                "This address is hosted. Choose Open in Chrome to review it.",
            ));
        } else {
            self.show_status(Some(
                "This window can open only local HTTP and HTTPS pages.",
            ));
        }
    }

    fn navigation_error(&self, error: &NSError) {
        // WebKit reports cancellation when the reviewer changes addresses or hands off to Chrome.
        if error.code() != -999
            && !(error.code() == 102 && error.domain().to_string() == "WebKitErrorDomain")
        {
            self.show_status(Some(&format!(
                "{} Check the dev server, then choose Reload.",
                error.localizedDescription()
            )));
        }
    }

    fn show_status(&self, message: Option<&str>) {
        let f = self.ivars();
        if let Some(message) = message {
            f.capture.set(0);
            f.status.setStringValue(&NSString::from_str(message));
        }
        f.status.setHidden(message.is_none());
        f.web.setHidden(message.is_some());
        f.annotate.setEnabled(message.is_none());
    }

    pub fn focus(&self) {
        if let Some(window) = self.window() {
            let f = self.ivars();
            if f.web.isHidden() {
                window.makeFirstResponder(Some(&f.address));
            } else {
                window.makeFirstResponder(Some(&f.web));
            }
        }
    }

    pub fn visible_window(&self) -> Option<u32> {
        let window = self.window()?;
        (!self.isHidden() && window.isVisible() && !window.isMiniaturized())
            .then(|| u32::try_from(window.windowNumber()).ok())
            .flatten()
    }

    pub fn viewport(&self, screen_top: f64) -> Option<Rect> {
        let web = &self.ivars().web;
        if web.isHidden() || self.visible_window().is_none() {
            return None;
        }
        let rect = web
            .window()?
            .convertRectToScreen(web.convertRect_toView(web.bounds(), None));
        Some(Rect {
            x: rect.origin.x,
            y: screen_top - rect.max().y,
            width: rect.size.width,
            height: rect.size.height,
        })
    }

    pub fn is_current_capture(&self, id: u64) -> bool {
        self.ivars().capture.get() == id && self.visible_window().is_some()
    }

    pub fn freeze(
        &self,
        bounds: Rect,
        cursor: (f64, f64),
        t0: Instant,
    ) -> (
        u64,
        impl Future<Output = anyhow::Result<super::freeze::Frozen>> + Send + use<>,
    ) {
        snapshot::freeze(self, bounds, cursor, t0)
    }
}
