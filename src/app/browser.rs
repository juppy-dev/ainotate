use super::{chrome_control::ChromeControl, on_main, webkit};
use crate::{
    chrome::after,
    review::{AfterRequest, BrowserControl},
};
use objc2::rc::Retained;
use objc2_foundation::{NSString, NSURL, NSUserDefaults, ns_string};
use std::{
    net::IpAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::oneshot;

pub(super) fn is_web_url(url: &NSURL) -> bool {
    url.scheme().is_some_and(|s| {
        let scheme = s.to_string();
        scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
    }) && url.host().is_some_and(|host| !host.is_empty())
}

pub(super) fn is_loopback(url: &NSURL) -> bool {
    if !is_web_url(url) {
        return false;
    }
    let Some(host) = url.host().map(|h| h.to_string()) else {
        return false;
    };
    let host = host.trim_end_matches('.');
    host.eq_ignore_ascii_case("localhost")
        || host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

fn loopback_url(address: &str) -> Option<Retained<NSURL>> {
    NSURL::URLWithString(&NSString::from_str(address)).filter(|url| is_loopback(url))
}

pub(super) fn native_local_reviews() -> bool {
    NSUserDefaults::standardUserDefaults().boolForKey(ns_string!("nativeLocalReviews"))
}

pub(super) fn set_native_local_reviews(enabled: bool) {
    NSUserDefaults::standardUserDefaults()
        .setBool_forKey(enabled, ns_string!("nativeLocalReviews"));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Surface {
    Native,
    Chrome,
}

#[derive(Clone)]
pub(super) struct ReviewBrowser {
    chrome: ChromeControl,
    local: Arc<AtomicBool>,
    // A start from the review window names its browser, overriding the local-review setting once.
    choice: Arc<Mutex<Option<Surface>>>,
}

impl ReviewBrowser {
    pub fn new(chrome: ChromeControl) -> Self {
        Self {
            chrome,
            local: Arc::default(),
            choice: Arc::default(),
        }
    }

    pub fn choose_once(&self, surface: Option<Surface>) {
        *self.choice.lock().unwrap() = surface;
    }

    pub fn closed_check(&self) -> impl Fn() -> bool + Clone + Send + Sync + 'static + use<> {
        let chrome_closed = self.chrome.closed_check();
        let local = self.local.clone();
        move || !local.load(Ordering::Acquire) && chrome_closed()
    }

    pub fn has_local_page(&self) -> bool {
        self.local.load(Ordering::Acquire)
    }
}

impl BrowserControl for ReviewBrowser {
    async fn launch(&self, url: &str) -> Result<(), String> {
        self.open_tab(url).await
    }

    async fn open_tab(&self, url: &str) -> Result<(), String> {
        let native = match self.choice.lock().unwrap().take() {
            Some(surface) => surface == Surface::Native,
            None => self.has_local_page() || native_local_reviews(),
        };
        let local_url = native.then(|| loopback_url(url)).flatten();
        let Some(address) = local_url else {
            return self.open_in_chrome(url).await;
        };
        let (tx, rx) = oneshot::channel();
        let local = self.local.clone();
        on_main(move |app| {
            if tx.is_closed() {
                return;
            }
            if app.freezing.get() || app.overlay.borrow().is_some() {
                let _ = tx.send(Err(
                    "Finish the current capture before opening another page.".into(),
                ));
                return;
            }
            let window = app.workspace();
            window.open_page(&address);
            let created = !local.swap(true, Ordering::AcqRel);
            if tx.send(Ok(())).is_err() && created {
                local.store(false, Ordering::Release);
                window.remove_page();
            }
        });
        tokio::time::timeout(Duration::from_secs(3), rx)
            .await
            .map_err(|_| "Close any open ainotate dialog and try again.")?
            .map_err(|_| "The review window closed.")?
    }

    async fn open_in_chrome(&self, url: &str) -> Result<(), String> {
        if self.chrome.current().is_some_and(|c| c.is_alive()) {
            self.chrome.open_tab(url).await
        } else {
            self.chrome.launch(url).await
        }
    }

    async fn after_image(&self, request: AfterRequest) -> Result<Vec<u8>, String> {
        let chrome = self.chrome.current().filter(|c| c.is_alive());
        if !self.has_local_page() {
            let chrome = chrome.ok_or("Review Chrome is closed.")?;
            return after::capture(&chrome, &request).await;
        }
        // A native review may also have the page open in Chrome for comparison.
        match (webkit::after_image(request.clone()).await, chrome) {
            (Err(error), Some(chrome)) => {
                after::capture(&chrome, &request).await.map_err(|_| error)
            }
            (result, _) => result,
        }
    }

    fn disconnect(&self) {
        self.chrome.disconnect();
        if self.local.swap(false, Ordering::AcqRel) {
            on_main(|app| {
                if let Some(window) = app.notes.get() {
                    window.remove_page();
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_http_loopback_origins_open_in_the_native_view() {
        for url in [
            "http://LOCALHOST.:4321/a",
            "https://127.0.1.2",
            "http://[::1]:3000/",
        ] {
            assert!(loopback_url(url).is_some(), "{url}");
        }
        for url in [
            "http://localhost.example",
            "http://localhost@example.com",
            "http://192.168.1.1",
            "http://[::2]",
            "file://localhost/tmp/page",
            "data:text/plain,localhost",
            "not a URL",
        ] {
            assert!(loopback_url(url).is_none(), "{url}");
        }
    }
}
