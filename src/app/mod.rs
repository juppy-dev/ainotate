pub mod alerts;
pub mod chrome_control;
mod freeze;
pub mod hotkeys;
pub mod overlay;
pub mod status_item;

use crate::{
    capture::Capturer,
    ipc::{
        ErrorCode, IpcError, Origin, Reply, Request,
        client::{connect_or_launch, launch_app_bundle},
        server::serve,
    },
    paths::Paths,
    review::{ActiveReviewInfo, ReviewManager, Ui},
    store::note::Status,
};
use anyhow::Context;
use chrome_control::ChromeControl;
use dispatch2::DispatchQueue;
use global_hotkey::{GlobalHotKeyEvent, HotKeyState, hotkey::Code};
use hotkeys::{HotkeyAction, Hotkeys};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSEvent,
    NSRunningApplication, NSWorkspace,
};
use objc2_foundation::NSURL;
use std::{
    cell::{Cell, OnceCell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    runtime::{Builder, Handle},
    sync::oneshot,
    time::timeout,
};

type Manager = ReviewManager<ChromeControl, AppUi>;
thread_local! { static APP: OnceCell<App> = const { OnceCell::new() }; }

fn with_app(f: impl FnOnce(&App)) {
    APP.with(|slot| {
        if let Some(app) = slot.get() {
            f(app);
        }
    });
}

fn on_main(f: impl FnOnce(&App) + Send + 'static) {
    DispatchQueue::main().exec_async(move || with_app(f));
}

fn require_capture_shortcuts(failures: Vec<String>) -> Result<(), IpcError> {
    if failures.is_empty() {
        return Ok(());
    }
    Err(IpcError {
        code: ErrorCode::InvalidState,
        message: format!(
            "Free the unavailable capture shortcuts, then start the review again.\n\n{}",
            failures.join("\n")
        ),
    })
}

pub struct AppUi;
impl Ui for AppUi {
    async fn confirm_switch(&self, active: &Path, requested: &Path) -> bool {
        let (tx, rx) = oneshot::channel();
        let (active, requested) = (active.to_owned(), requested.to_owned());
        on_main(move |app| {
            let _ = tx.send(alerts::confirm_switch(app.mtm, &active, &requested));
        });
        rx.await.unwrap_or(false)
    }
    async fn prepare_review(&self, origin: Origin) -> Result<(), IpcError> {
        let capture = timeout(Duration::from_secs(5), async {
            tokio::task::spawn_blocking(Capturer::prefetch).await?
        })
        .await
        .context("Timed out preparing display capture")
        .and_then(|result| result)
        .map_err(|error| {
            let message = format!(
                "Enable ainotate in System Settings › Privacy & Security › Screen & System Audio Recording. Use + to add ainotate.app if it is missing, then reopen ainotate.\n\n{error}"
            );
            if origin != Origin::Menu {
                let message = message.clone();
                on_main(move |app| alerts::message(app.mtm, "Screen capture unavailable", &message));
            }
            IpcError { code: ErrorCode::InvalidState, message }
        })?;

        let (tx, rx) = oneshot::channel();
        on_main(move |app| {
            if tx.is_closed() {
                return;
            }
            let failures = app.hotkeys.borrow_mut().register(&[
                (Code::KeyA, HotkeyAction::Annotate),
                (Code::KeyS, HotkeyAction::FullScreen),
            ]);
            let ready = require_capture_shortcuts(failures);
            if ready.is_ok() {
                app.capture.replace(Some(Arc::new(capture)));
            } else {
                app.clear_capture();
            }
            if tx.send(ready).is_err() {
                app.clear_capture();
            }
        });
        // A modal AppKit alert can hold the main queue. Agent calls need a bounded wait.
        let ready = match timeout(Duration::from_secs(2), rx).await {
            Ok(Ok(result)) => result,
            _ => Err(IpcError {
                code: ErrorCode::InvalidState,
                message: "ainotate could not register capture shortcuts. Close any open ainotate dialog and try again.".into(),
            }),
        };
        if let Err(error) = &ready
            && origin != Origin::Menu
        {
            let message = error.message.clone();
            on_main(move |app| alerts::message(app.mtm, "Shortcut unavailable", &message));
        }
        ready
    }
    fn review_changed(&self, _: Option<ActiveReviewInfo>) {
        on_main(App::review_changed);
    }
    fn notes_changed(&self) {
        on_main(App::refresh_status);
    }
}

pub struct App {
    mtm: MainThreadMarker,
    runtime: Handle,
    manager: Arc<Manager>,
    chrome: ChromeControl,
    status: status_item::StatusItem,
    inbox: PathBuf,
    hotkeys: RefCell<Hotkeys>,
    capture: RefCell<Option<Arc<Capturer>>>,
    session: RefCell<Option<Arc<ActiveReviewInfo>>>,
    note_count_request: Cell<u64>,
    overlay: RefCell<Option<Rc<overlay::Overlay>>>,
    previous: RefCell<Option<Retained<NSRunningApplication>>>,
    freezing: Cell<bool>,
}

impl App {
    fn start_menu(&self, request: alerts::ReviewRequest) {
        let manager = self.manager.clone();
        self.runtime.spawn(async move {
            if let Err(error) = manager
                .start(&request.url, request.project, Origin::Menu)
                .await
                && error.code != ErrorCode::Declined
            {
                on_main(move |app| {
                    alerts::message(app.mtm, "Couldn’t start review", &error.message)
                });
            }
        });
    }
    fn end_review(&self) {
        let manager = self.manager.clone();
        self.runtime.spawn(async move { manager.end().await });
    }
    fn show_notes(&self) {
        let known = self
            .manager
            .active_store()
            .map(|s| s.notes_dir())
            .or_else(|| self.status.last_notes());
        let inbox = self.inbox.clone();
        let manager = self.manager.clone();
        self.runtime.spawn_blocking(move || {
            let folder = match known {
                Some(path) => Ok(path),
                None => manager
                    .store_for(&inbox)
                    .map(|s| s.notes_dir())
                    .map_err(|e| e.message),
            };
            on_main(move |app| {
                let detail = match folder {
                    Ok(path) => {
                        let dir = NSURL::from_directory_path(&path).and_then(|url| url.path());
                        if path.is_dir()
                            && dir.is_some_and(|dir| {
                                NSWorkspace::sharedWorkspace()
                                    .selectFile_inFileViewerRootedAtPath(None, &dir)
                            })
                        {
                            return;
                        }
                        format!(
                            "Check that the notes folder still exists at {}.",
                            path.display()
                        )
                    }
                    Err(error) => error,
                };
                alerts::message(app.mtm, "Couldn’t open notes in Finder", &detail);
            });
        });
    }
    fn current(&self, session: &Arc<ActiveReviewInfo>) -> bool {
        self.manager
            .active_session()
            .is_some_and(|(current, _)| Arc::ptr_eq(&current, session))
    }
    fn clear_capture(&self) {
        self.hotkeys.borrow_mut().unregister_all();
        self.capture.borrow_mut().take();
    }
    fn review_changed(&self) {
        let active = self.manager.active_session();
        let next = active.as_ref().map(|(session, _)| session.clone());
        if let (Some(old), Some(new)) = (self.session.borrow().as_ref(), next.as_ref())
            && Arc::ptr_eq(old, new)
        {
            self.refresh_status();
            return;
        }
        self.close_overlay();
        if let Some((_, store)) = active {
            self.status.remember_notes(&store.notes_dir());
        } else {
            self.clear_capture();
        }
        *self.session.borrow_mut() = next.clone();
        self.status.update(self.mtm, next.as_deref(), 0);
        self.refresh_status();
        if next.is_some() && std::env::var("AINOTATE_TRACE").as_deref() == Ok("1") {
            eprintln!("capture_ready=true");
        }
    }
    pub fn refresh_status(&self) {
        let request = self.note_count_request.get().wrapping_add(1);
        self.note_count_request.set(request);
        if let Some((session, store)) = self.manager.active_session() {
            self.runtime.spawn_blocking(move || {
                match store.list(&[Status::Open, Status::Reopened]) {
                    Ok(notes) => on_main(move |app| {
                        if app.note_count_request.get() == request && app.current(&session) {
                            app.status.update(app.mtm, Some(&session), notes.len());
                        }
                    }),
                    Err(error) => eprintln!("Could not count review notes: {error}"),
                }
            });
        } else {
            self.status.update(self.mtm, None, 0);
        }
    }
    fn close_overlay(&self) {
        let overlay = self.overlay.borrow_mut().take();
        let previous = self.previous.borrow_mut().take();
        self.freezing.set(false);
        if let Some(overlay) = overlay {
            overlay.close();
            if let Some(previous) = previous {
                NSApplication::sharedApplication(self.mtm).yieldActivationToApplication(&previous);
                previous.activateWithOptions(NSApplicationActivationOptions::empty());
            }
        }
    }

    fn on_hotkey(&self, action: HotkeyAction) {
        let t0 = Instant::now();
        if self.overlay.borrow().is_some() || self.freezing.get() {
            return;
        }
        let Some(session) = self.session.borrow().clone().filter(|s| self.current(s)) else {
            return;
        };
        let Some(capture) = self.capture.borrow().clone() else {
            return;
        };
        let Some(top) = overlay::screen_top(self.mtm) else {
            return;
        };
        let point = NSEvent::mouseLocation();
        let cursor = (point.x, top - point.y);
        *self.previous.borrow_mut() = NSWorkspace::sharedWorkspace().frontmostApplication();
        self.freezing.set(true);
        let chrome = self.chrome.current();
        self.runtime.spawn(async move {
            let result = freeze::freeze(capture, chrome, cursor, t0).await;
            on_main(move |app| {
                if !app.current(&session) {
                    return;
                }
                app.freezing.set(false);
                match result {
                    Ok(frozen) => {
                        let overlay =
                            overlay::Overlay::new(app.mtm, frozen, session, action, cursor, top);
                        *app.overlay.borrow_mut() = Some(overlay.clone());
                        overlay.show(app.mtm);
                    }
                    Err(error) => {
                        alerts::message(app.mtm, "Couldn’t freeze screen", &error.to_string());
                        if let Some(previous) = app.previous.borrow_mut().take() {
                            NSApplication::sharedApplication(app.mtm)
                                .yieldActivationToApplication(&previous);
                            previous.activateWithOptions(NSApplicationActivationOptions::empty());
                        }
                    }
                }
            });
        });
    }
}

pub fn run_app() -> ! {
    let mtm = MainThreadMarker::new().expect("Start AppKit on the main thread");
    let ns_app = NSApplication::sharedApplication(mtm);
    ns_app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let runtime = Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("create app runtime");
    let paths = Paths::from_env();
    let chrome = ChromeControl::new(paths.chrome_profile);
    let manager = Arc::new(ReviewManager::new(
        chrome.clone(),
        AppUi,
        paths.inbox.clone(),
    ));
    let weak = Arc::downgrade(&manager);
    let handle = runtime.handle().clone();
    let is_closed = chrome.closed_check();
    chrome.set_on_closed(Box::new(move || {
        if let Some(manager) = weak.upgrade() {
            let is_closed = is_closed.clone();
            handle.spawn(async move {
                manager.end_if(is_closed).await;
            });
        }
    }));
    let app = App {
        mtm,
        runtime: runtime.handle().clone(),
        manager: manager.clone(),
        chrome,
        status: status_item::StatusItem::new(mtm, &paths.inbox),
        inbox: paths.inbox,
        hotkeys: RefCell::default(),
        capture: RefCell::default(),
        session: RefCell::default(),
        note_count_request: Cell::default(),
        overlay: RefCell::default(),
        previous: RefCell::default(),
        freezing: Cell::new(false),
    };
    APP.with(|slot| assert!(slot.set(app).is_ok()));
    GlobalHotKeyEvent::set_event_handler(Some(|event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            on_main(move |app| {
                let action = app.hotkeys.borrow().action(event.id);
                if let Some(action) = action {
                    app.on_hotkey(action);
                }
            });
        }
    }));
    runtime.spawn(async move {
        if let Err(error) = serve(&paths.socket, manager).await {
            eprintln!("Could not start ainotate socket: {error}");
            on_main(|app| NSApplication::sharedApplication(app.mtm).terminate(None));
        }
    });
    ns_app.run();
    std::process::exit(0)
}

pub fn review_cli(url: String, project: Option<PathBuf>) -> anyhow::Result<()> {
    let project = std::path::absolute(project.unwrap_or(std::env::current_dir()?))?;
    let runtime = Builder::new_current_thread().enable_all().build()?;
    runtime.block_on(async {
        let mut client = connect_or_launch(&Paths::from_env().socket, launch_app_bundle).await?;
        let reply = client
            .call(Request::StartReview {
                url,
                project_dir: Some(project),
                origin: Origin::Cli,
            })
            .await?;
        let Reply::Review(review) = reply else {
            anyhow::bail!("Unexpected response from ainotate.");
        };
        let action = if review.reused {
            "Review open (reused)"
        } else {
            "Review open"
        };
        println!("{action}: {} → {}", review.url, review.notes_dir.display());
        println!("Press ⌃⌥⇧⌘A to select an area or ⌃⌥⇧⌘S for the full display.");
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_shortcut_conflict_fails_readiness_and_reports_every_conflict() {
        assert!(require_capture_shortcuts(Vec::new()).is_ok());

        let annotate = "Hyper+A: already registered";
        let full_screen = "Hyper+S: already registered";
        for failures in [
            vec![annotate],
            vec![full_screen],
            vec![annotate, full_screen],
        ] {
            let error = require_capture_shortcuts(failures.iter().map(|s| (*s).into()).collect())
                .unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidState);
            assert!(error.message.ends_with(&failures.join("\n")));
        }
    }
}
