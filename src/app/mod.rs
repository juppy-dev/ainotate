pub mod alerts;
pub mod chrome_control;
pub mod hotkeys;
pub mod status_item;

use crate::{
    capture::Capturer,
    ipc::{
        Origin, Reply, Request,
        client::{connect_or_launch, launch_app_bundle},
        server::serve,
    },
    paths::Paths,
    review::{ActiveReviewInfo, ReviewManager, Ui},
    store::note::Status,
};
use chrome_control::ChromeControl;
use dispatch2::DispatchQueue;
use global_hotkey::{GlobalHotKeyEvent, HotKeyState, hotkey::Code};
use hotkeys::{HotkeyAction, Hotkeys};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use std::{
    cell::{OnceCell, RefCell},
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::{
    runtime::{Builder, Handle},
    sync::oneshot,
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
    hotkeys: RefCell<Hotkeys>,
    capture: RefCell<Option<Arc<Capturer>>>,
    session: RefCell<Option<Arc<ActiveReviewInfo>>>,
}

impl App {
    fn start_menu(&self, url: String) {
        let manager = self.manager.clone();
        self.runtime.spawn(async move {
            if let Err(error) = manager.start(&url, None, Origin::Menu).await
                && error.code != crate::ipc::ErrorCode::Declined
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
    fn current(&self, session: &Arc<ActiveReviewInfo>) -> bool {
        self.manager
            .active_session()
            .is_some_and(|(current, _)| Arc::ptr_eq(&current, session))
    }
    fn review_changed(&self) {
        let next = self.manager.active_session().map(|(session, _)| session);
        if let (Some(old), Some(new)) = (self.session.borrow().as_ref(), next.as_ref())
            && Arc::ptr_eq(old, new)
        {
            self.refresh_status();
            return;
        }
        self.hotkeys.borrow_mut().unregister_all();
        self.capture.borrow_mut().take();
        *self.session.borrow_mut() = next.clone();
        self.status.update(self.mtm, next.as_deref(), 0);
        self.refresh_status();
        let Some(session) = next else { return };
        self.runtime.spawn(async move {
            let result=tokio::task::spawn_blocking(Capturer::prefetch).await;
            on_main(move |app| {
                if !app.current(&session) {return;}
                match result {
                    Ok(Ok(capture)) => {
                        *app.capture.borrow_mut()=Some(Arc::new(capture));
                        let failures=app.hotkeys.borrow_mut().register(&[(Code::KeyA,HotkeyAction::Annotate),(Code::KeyS,HotkeyAction::FullScreen)]);
                        if std::env::var("AINOTATE_TRACE").as_deref()==Ok("1") { eprintln!("capture_ready=true"); }
                        if !failures.is_empty() {alerts::message(app.mtm,"Shortcut unavailable",&failures.join("\n"));}
                    }
                    error => {
                        let reason=match error {Ok(Err(e))=>e.to_string(), Err(e)=>e.to_string(),_=>unreachable!()};
                        let manager=app.manager.clone();
                        let observed=manager.clone();
                        app.runtime.spawn(async move {manager.end_if(||observed.active_session().is_some_and(|(current,_)|Arc::ptr_eq(&current,&session))).await});
                        alerts::message(app.mtm,"Screen capture unavailable",&format!("Enable ainotate in System Settings › Privacy & Security › Screen & System Audio Recording, then reopen ainotate.\n\n{reason}"));
                    }
                }
            });
        });
    }
    pub fn refresh_status(&self) {
        if let Some((session, store)) = self.manager.active_session() {
            self.runtime.spawn_blocking(move || {
                match store.list(&[Status::Open, Status::Reopened]) {
                    Ok(notes) => on_main(move |app| {
                        if app.current(&session) {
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
    fn on_hotkey(&self, _action: HotkeyAction) {
        // Task 13 connects the frozen frame after native capture becomes ready.
        let _ = self.chrome.current();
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
    let manager = Arc::new(ReviewManager::new(chrome.clone(), AppUi, paths.inbox));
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
        status: status_item::StatusItem::new(mtm),
        hotkeys: RefCell::default(),
        capture: RefCell::default(),
        session: RefCell::default(),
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
        Ok(())
    })
}
