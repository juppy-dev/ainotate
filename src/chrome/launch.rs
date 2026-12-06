use super::cdp::{Cdp, CdpError};
use serde_json::json;
use std::{
    collections::BTreeSet,
    io,
    os::unix::fs::OpenOptionsExt,
    path::Path,
    process::Stdio,
    sync::{Arc, RwLock},
    time::Duration,
};
use thiserror::Error;
use tokio::{
    process::Command,
    task::JoinHandle,
    time::{Instant, sleep},
};

pub const CHROME_BIN: &str = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";

#[derive(Debug, Error)]
pub enum ChromeError {
    #[error("Could not start the review Chrome: {0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Cdp(#[from] CdpError),
    #[error("{0}")]
    Startup(String),
}

pub fn chrome_args(profile: &Path, url: &str) -> Vec<String> {
    vec![
        format!("--user-data-dir={}", profile.display()),
        "--remote-debugging-port=0".into(),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        url.into(),
    ]
}

pub fn parse_devtools_active_port(file: &str) -> Option<(u16, String)> {
    let mut lines = file.lines();
    let port = lines.next()?.parse::<u16>().ok()?;
    let path = lines.next()?.trim();
    let browser = path.strip_prefix("/devtools/browser/")?;
    if port == 0
        || browser.is_empty()
        || !browser
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return None;
    }
    Some((port, path.into()))
}

async fn connect_profile(port_file: &Path) -> Option<Arc<Cdp>> {
    let text = tokio::fs::read_to_string(port_file).await.ok()?;
    let (port, path) = parse_devtools_active_port(&text)?;
    Cdp::connect(&format!("ws://127.0.0.1:{port}{path}"))
        .await
        .ok()
}

pub struct ReviewChrome {
    pub cdp: Arc<Cdp>,
    pub browser_pid: u32,
    pages: Arc<RwLock<BTreeSet<String>>>,
    targets: JoinHandle<()>,
}

impl ReviewChrome {
    pub async fn launch_or_reuse(profile: &Path, url: &str) -> Result<Self, ChromeError> {
        if url.starts_with('-') {
            return Err(ChromeError::Startup("Enter a website URL.".into()));
        }
        tokio::fs::create_dir_all(profile).await?;
        let lock_path = profile.join(".ainotate-launch.lock");
        let _launch_lock = tokio::task::spawn_blocking(move || -> io::Result<std::fs::File> {
            let file = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .mode(0o600)
                .open(lock_path)?;
            file.lock()?;
            Ok(file)
        })
        .await
        .map_err(io::Error::other)??;
        let port_file = profile.join("DevToolsActivePort");
        if let Some(cdp) = connect_profile(&port_file).await {
            let chrome = Self::attach(cdp).await?;
            chrome.open_tab(url).await?;
            return Ok(chrome);
        }
        match tokio::fs::remove_file(&port_file).await {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let mut child = Command::new(CHROME_BIN)
            .args(chrome_args(profile, url))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let deadline = Instant::now() + Duration::from_secs(10);
        let result = loop {
            if let Some(cdp) = connect_profile(&port_file).await {
                break Self::attach(cdp).await;
            }
            if let Some(status) = child.try_wait()?
                && !status.success()
            {
                break Err(ChromeError::Startup(format!(
                    "Review Chrome exited with {status}."
                )));
            }
            if Instant::now() >= deadline {
                break Err(ChromeError::Startup(
                    "Review Chrome did not open its local debugging port within 10 seconds.".into(),
                ));
            }
            sleep(Duration::from_millis(50)).await;
        };
        if result.is_err() {
            let _ = child.start_kill();
        }
        tokio::spawn(async move {
            let _ = child.wait().await;
        });
        result
    }

    async fn attach(cdp: Arc<Cdp>) -> Result<Self, ChromeError> {
        let info = cdp
            .call(None, "SystemInfo.getProcessInfo", json!({}))
            .await?;
        let browser_pid = info["processInfo"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["type"] == "browser")
            .and_then(|p| p["id"].as_u64())
            .and_then(|id| u32::try_from(id).ok())
            .filter(|id| *id != 0)
            .ok_or_else(|| {
                ChromeError::Startup("Chrome did not identify its browser process.".into())
            })?;
        let pages = Arc::new(RwLock::new(BTreeSet::new()));
        let tracked = pages.clone();
        let mut events = cdp.target_events();
        let weak = Arc::downgrade(&cdp);
        // Subscribe before enabling discovery. Chrome can announce an existing tab during the call.
        let targets = tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                let Some(session) = event.params["sessionId"].as_str() else {
                    continue;
                };
                match event.method.as_str() {
                    "Target.attachedToTarget" => {
                        let Some(cdp) = weak.upgrade() else {
                            break;
                        };
                        let target = &event.params["targetInfo"];
                        let is_page = target["type"] == "page"
                            && !target["url"]
                                .as_str()
                                .unwrap_or_default()
                                .starts_with("devtools://");
                        let ready = if is_page {
                            let (page, dom) = tokio::join!(
                                cdp.call(Some(session), "Page.enable", json!({})),
                                cdp.call(Some(session), "DOM.enable", json!({})),
                            );
                            let ready = page.is_ok() && dom.is_ok();
                            if ready {
                                // Track the tab even without a sample so two matching windows stay ambiguous.
                                let _ = super::context::observe_pointer(&cdp, session).await;
                            }
                            ready
                        } else {
                            false
                        };
                        // Auto-attach also pauses workers. Resume every target, including non-pages.
                        let resumed = cdp
                            .call(Some(session), "Runtime.runIfWaitingForDebugger", json!({}))
                            .await;
                        if ready && resumed.is_ok() {
                            tracked.write().unwrap().insert(session.to_owned());
                        }
                    }
                    "Target.detachedFromTarget" => {
                        tracked.write().unwrap().remove(session);
                    }
                    _ => {}
                }
            }
        });
        let chrome = Self {
            cdp,
            browser_pid,
            pages,
            targets,
        };
        chrome
            .cdp
            .call(None, "Target.setDiscoverTargets", json!({"discover":true}))
            .await?;
        chrome
            .cdp
            .call(
                None,
                "Target.setAutoAttach",
                json!({
                    "autoAttach":true,"waitForDebuggerOnStart":true,"flatten":true
                }),
            )
            .await?;
        Ok(chrome)
    }

    pub async fn open_tab(&self, url: &str) -> Result<(), ChromeError> {
        self.cdp
            .call(None, "Target.createTarget", json!({"url":url}))
            .await?;
        Ok(())
    }

    pub fn page_sessions(&self) -> Vec<String> {
        self.pages.read().unwrap().iter().cloned().collect()
    }

    pub fn is_alive(&self) -> bool {
        !self.cdp.is_closed()
    }
}

impl Drop for ReviewChrome {
    fn drop(&mut self) {
        self.targets.abort();
    }
}
