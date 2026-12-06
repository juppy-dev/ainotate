use crate::{chrome::launch::ReviewChrome, review::BrowserControl};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

struct State {
    chrome: Mutex<Option<Arc<ReviewChrome>>>,
    on_closed: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    profile: PathBuf,
}

#[derive(Clone)]
pub struct ChromeControl(Arc<State>);

impl ChromeControl {
    pub fn new(profile: PathBuf) -> Self {
        Self(Arc::new(State {
            chrome: Mutex::default(),
            on_closed: Mutex::default(),
            profile,
        }))
    }
    pub fn current(&self) -> Option<Arc<ReviewChrome>> {
        self.0.chrome.lock().unwrap().clone()
    }
    pub(super) fn closed_check(&self) -> impl Fn() -> bool + Clone + Send + Sync + 'static + use<> {
        let state = Arc::downgrade(&self.0);
        move || {
            state.upgrade().is_some_and(|s| {
                s.chrome
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|c| !c.is_alive())
            })
        }
    }
    pub fn set_on_closed(&self, f: Box<dyn Fn() + Send + Sync>) {
        *self.0.on_closed.lock().unwrap() = Some(f);
    }
}

impl BrowserControl for ChromeControl {
    async fn launch(&self, url: &str) -> Result<(), String> {
        let chrome = Arc::new(
            ReviewChrome::launch_or_reuse(&self.0.profile, url)
                .await
                .map_err(|e| e.to_string())?,
        );
        let mut closed = chrome.cdp.subscribe_closed();
        let observed = Arc::downgrade(&chrome);
        *self.0.chrome.lock().unwrap() = Some(chrome);
        let state = Arc::downgrade(&self.0);
        tokio::spawn(async move {
            let _ = closed.wait_for(|flag| *flag).await;
            if let Some(state) = state.upgrade() {
                let matches = state
                    .chrome
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|current| Arc::downgrade(current).ptr_eq(&observed));
                if matches && let Some(callback) = state.on_closed.lock().unwrap().as_ref() {
                    callback();
                }
            }
        });
        Ok(())
    }
    async fn open_tab(&self, url: &str) -> Result<(), String> {
        self.current()
            .ok_or("The review Chrome has closed.")?
            .open_tab(url)
            .await
            .map_err(|e| e.to_string())
    }
    fn disconnect(&self) {
        self.0.chrome.lock().unwrap().take();
    }
}
