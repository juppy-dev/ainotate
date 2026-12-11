use ainotate::{
    geom::Rect,
    imaging::{PreparedImages, encode_png},
    ipc::{ErrorCode, Handler, IpcError, Origin, Reply, Request},
    review::{ActiveReviewInfo, AfterRequest, BrowserControl, ReviewManager, Ui},
    store::{
        NewNote, NoteMeta,
        note::{Kind, Source, Status, Target},
    },
};
use image::RgbaImage;
use std::{
    fs,
    path::Path,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{sync::Notify, time::timeout};

type AfterResult = Result<Vec<u8>, String>;

#[derive(Default, Clone)]
struct Browser {
    calls: Arc<Mutex<Vec<String>>>,
    fail: Arc<AtomicBool>,
    launch_gate: Option<Arc<Gate>>,
    after: Arc<Mutex<Option<AfterResult>>>,
    after_requests: Arc<Mutex<Vec<AfterRequest>>>,
}

impl BrowserControl for Browser {
    async fn launch(&self, url: &str) -> Result<(), String> {
        self.calls.lock().unwrap().push(format!("launch {url}"));
        if let Some(gate) = &self.launch_gate {
            gate.entered.notify_one();
            gate.release.notified().await;
        }
        if self.fail.load(Ordering::SeqCst) {
            Err("Chrome unavailable".into())
        } else {
            Ok(())
        }
    }
    async fn open_tab(&self, url: &str) -> Result<(), String> {
        self.calls.lock().unwrap().push(format!("open {url}"));
        Ok(())
    }
    fn disconnect(&self) {
        self.calls.lock().unwrap().push("disconnect".into());
    }
    async fn after_image(&self, request: AfterRequest) -> AfterResult {
        self.after_requests.lock().unwrap().push(request);
        self.after
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| Err("No after-image configured.".into()))
    }
}

#[derive(Default)]
struct Gate {
    entered: Notify,
    release: Notify,
}

#[derive(Default, Clone)]
struct Interface {
    confirmed: Arc<AtomicBool>,
    prompts: Arc<Mutex<Vec<String>>>,
    states: Arc<Mutex<Vec<Option<ActiveReviewInfo>>>>,
    prompt_gate: Option<Arc<Gate>>,
    note_updates: Arc<AtomicUsize>,
    prepare_gate: Option<Arc<Gate>>,
    fail_preparation: Arc<AtomicBool>,
}

impl Ui for Interface {
    async fn confirm_switch(&self, active: &Path, requested: &Path) -> bool {
        self.prompts
            .lock()
            .unwrap()
            .push(format!("{} {}", active.display(), requested.display()));
        if let Some(gate) = &self.prompt_gate {
            gate.entered.notify_one();
            gate.release.notified().await;
        }
        self.confirmed.load(Ordering::SeqCst)
    }
    async fn prepare_review(&self, _: Origin) -> Result<(), IpcError> {
        if let Some(gate) = &self.prepare_gate {
            gate.entered.notify_one();
            gate.release.notified().await;
        }
        if self.fail_preparation.load(Ordering::SeqCst) {
            return Err(IpcError {
                code: ErrorCode::InvalidState,
                message: "Screen Recording access is required for ainotate".into(),
            });
        }
        Ok(())
    }
    fn review_changed(&self, review: Option<ActiveReviewInfo>) {
        self.states.lock().unwrap().push(review);
    }
    fn notes_changed(&self, _: &Path) {
        self.note_updates.fetch_add(1, Ordering::SeqCst);
    }
}

fn setup(inbox: &Path) -> (ReviewManager<Browser, Interface>, Browser, Interface) {
    let browser = Browser::default();
    let ui = Interface::default();
    (
        ReviewManager::new(browser.clone(), ui.clone(), inbox.to_owned()),
        browser,
        ui,
    )
}

#[tokio::test]
async fn start_sets_active_and_launches() {
    let project = tempfile::tempdir().unwrap();
    let (manager, browser, ui) = setup(project.path());
    let info = manager
        .start("localhost:4321", None, Origin::Menu)
        .await
        .unwrap();
    assert!(!info.reused);
    assert_eq!(info.project_root, project.path().canonicalize().unwrap());
    assert_eq!(
        *browser.calls.lock().unwrap(),
        ["launch http://localhost:4321"]
    );
    assert!(
        ui.states
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .as_ref()
            .unwrap()
            .inbox
    );
}

#[tokio::test]
async fn same_project_reuses_and_opens_tab() {
    let project = tempfile::tempdir().unwrap();
    let (manager, browser, ui) = setup(project.path());
    manager
        .start("http://site.test", None, Origin::Menu)
        .await
        .unwrap();
    let second = manager
        .start(
            "http://site.test/news",
            Some(project.path().into()),
            Origin::Agent,
        )
        .await
        .unwrap();
    assert!(second.reused);
    assert_eq!(
        *browser.calls.lock().unwrap(),
        ["launch http://site.test", "open http://site.test/news"]
    );
    assert!(ui.prompts.lock().unwrap().is_empty());
}

#[tokio::test]
async fn chrome_handoff_belongs_to_the_session_that_requested_it() {
    let project = tempfile::tempdir().unwrap();
    let (manager, browser, _) = setup(project.path());
    let url = "http://localhost:4321/";
    manager.start(url, None, Origin::Menu).await.unwrap();
    let (session, _) = manager.active_session().unwrap();
    manager.open_in_chrome(&session, url).await.unwrap();
    assert_eq!(
        browser.calls.lock().unwrap().last().unwrap(),
        &format!("open {url}")
    );

    manager.end().await;
    manager.start(url, None, Origin::Menu).await.unwrap();
    let calls = browser.calls.lock().unwrap().clone();
    manager.open_in_chrome(&session, url).await.unwrap();
    assert_eq!(*browser.calls.lock().unwrap(), calls);
}

#[tokio::test]
async fn concurrent_start_and_end_wait_for_launch() {
    let project = tempfile::tempdir().unwrap();
    let gate = Arc::new(Gate::default());
    let browser = Browser {
        launch_gate: Some(gate.clone()),
        ..Browser::default()
    };
    let ui = Interface::default();
    let manager = Arc::new(ReviewManager::new(
        browser.clone(),
        ui.clone(),
        project.path().into(),
    ));

    let first = tokio::spawn({
        let manager = manager.clone();
        async move { manager.start("localhost:3000", None, Origin::Menu).await }
    });
    timeout(Duration::from_secs(1), gate.entered.notified())
        .await
        .unwrap();
    assert!(manager.active().is_none());

    let second = manager.start("localhost:3001", None, Origin::Agent);
    let end = manager.end();
    tokio::pin!(second, end);
    assert!(futures_util::poll!(&mut second).is_pending());
    assert!(futures_util::poll!(&mut end).is_pending());
    gate.release.notify_one();
    assert!(!first.await.unwrap().unwrap().reused);
    assert!(second.await.unwrap().reused);
    end.await;

    assert!(manager.active().is_none());
    assert_eq!(
        *browser.calls.lock().unwrap(),
        [
            "launch http://localhost:3000",
            "open http://localhost:3001",
            "disconnect"
        ]
    );
    let states = ui.states.lock().unwrap();
    assert_eq!(states.len(), 2);
    assert!(states[0].is_some());
    assert!(states[1].is_none());
}

#[tokio::test]
async fn review_is_published_only_after_capture_preparation_succeeds() {
    let project = tempfile::tempdir().unwrap();
    let gate = Arc::new(Gate::default());
    let browser = Browser::default();
    let ui = Interface {
        prepare_gate: Some(gate.clone()),
        fail_preparation: Arc::new(AtomicBool::new(true)),
        ..Interface::default()
    };
    let manager = Arc::new(ReviewManager::new(
        browser.clone(),
        ui.clone(),
        project.path().into(),
    ));
    let start = |origin| {
        let manager = manager.clone();
        tokio::spawn(async move {
            manager
                .handle(Request::StartReview {
                    url: "localhost:3000".into(),
                    project_dir: None,
                    origin,
                })
                .await
        })
    };

    let agent = start(Origin::Agent);
    timeout(Duration::from_secs(1), gate.entered.notified())
        .await
        .unwrap();
    assert!(!agent.is_finished());
    assert!(manager.active().is_none());
    gate.release.notify_one();
    assert_eq!(
        agent.await.unwrap().unwrap_err().code,
        ErrorCode::InvalidState
    );
    assert!(manager.active().is_none());
    assert_eq!(
        *browser.calls.lock().unwrap(),
        ["launch http://localhost:3000", "disconnect"]
    );

    ui.fail_preparation.store(false, Ordering::SeqCst);
    let cli = start(Origin::Cli);
    timeout(Duration::from_secs(1), gate.entered.notified())
        .await
        .unwrap();
    assert!(!cli.is_finished());
    assert!(manager.active().is_none());
    gate.release.notify_one();
    assert!(matches!(cli.await.unwrap().unwrap(), Reply::Review(info) if !info.reused));
    assert!(manager.active().is_some());
}

#[tokio::test]
async fn agent_start_with_other_active_fails_fast() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let missing = second.path().join("project");
    let (manager, _, ui) = setup(first.path());
    manager
        .start("localhost:3000", None, Origin::Menu)
        .await
        .unwrap();
    let err = manager
        .start("localhost:3001", Some(missing.clone()), Origin::Agent)
        .await
        .err()
        .unwrap();
    assert!(matches!(err.code, ErrorCode::AlreadyActive));
    assert_eq!(
        err.message,
        format!(
            "A review of {} is open. Ask the user to end it from the ainotate menu.",
            first.path().canonicalize().unwrap().display()
        )
    );
    assert!(ui.prompts.lock().unwrap().is_empty());
    assert!(!missing.exists());
}

#[tokio::test]
async fn cli_start_with_other_active_asks_then_switches() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let (manager, _, ui) = setup(first.path());
    manager
        .start("localhost:3000", None, Origin::Menu)
        .await
        .unwrap();
    ui.confirmed.store(true, Ordering::SeqCst);
    let next = manager
        .start("localhost:3001", Some(second.path().into()), Origin::Cli)
        .await
        .unwrap();
    assert_eq!(next.project_root, second.path().canonicalize().unwrap());
    assert_eq!(ui.prompts.lock().unwrap().len(), 1);
    assert!(!next.reused);
}

#[tokio::test]
async fn cli_start_declined_keeps_old_review() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let missing = second.path().join("project");
    let (manager, browser, ui) = setup(first.path());
    manager
        .start("localhost:3000", None, Origin::Menu)
        .await
        .unwrap();
    let err = manager
        .start("localhost:3001", Some(missing.clone()), Origin::Cli)
        .await
        .err()
        .unwrap();
    assert!(matches!(err.code, ErrorCode::Declined));
    assert!(!missing.exists());
    assert_eq!(ui.prompts.lock().unwrap().len(), 1);
    assert_eq!(browser.calls.lock().unwrap().len(), 1);
    assert_eq!(
        ui.states
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .as_ref()
            .unwrap()
            .project_root,
        first.path().canonicalize().unwrap()
    );
}

#[tokio::test]
async fn agent_starts_proceed_while_switch_confirmation_waits() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let gate = Arc::new(Gate::default());
    let ui = Interface {
        prompt_gate: Some(gate.clone()),
        ..Interface::default()
    };
    let manager = Arc::new(ReviewManager::new(
        Browser::default(),
        ui.clone(),
        first.path().into(),
    ));
    manager
        .start("localhost:3000", None, Origin::Menu)
        .await
        .unwrap();

    let requested = second.path().to_owned();
    let cli = tokio::spawn({
        let manager = manager.clone();
        async move {
            manager
                .start("localhost:3001", Some(requested), Origin::Cli)
                .await
        }
    });
    timeout(Duration::from_secs(1), gate.entered.notified())
        .await
        .unwrap();

    let refused = timeout(
        Duration::from_secs(1),
        manager.start("localhost:3002", Some(second.path().into()), Origin::Agent),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::AlreadyActive);
    let reused = timeout(
        Duration::from_secs(1),
        manager.start("localhost:3003", None, Origin::Agent),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(reused.reused);
    assert_eq!(ui.prompts.lock().unwrap().len(), 1);

    gate.release.notify_one();
    assert_eq!(cli.await.unwrap().unwrap_err().code, ErrorCode::Declined);
}

#[tokio::test]
async fn reopened_review_requires_fresh_confirmation_and_ignores_stale_close() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let gate = Arc::new(Gate::default());
    let ui = Interface {
        prompt_gate: Some(gate.clone()),
        ..Interface::default()
    };
    let manager = Arc::new(ReviewManager::new(
        Browser::default(),
        ui.clone(),
        first.path().into(),
    ));
    manager
        .start("localhost:3000", None, Origin::Menu)
        .await
        .unwrap();
    let (old_session, old_store) = manager.active_session().unwrap();

    let requested = second.path().to_owned();
    let cli = tokio::spawn({
        let manager = manager.clone();
        async move {
            manager
                .start("localhost:3001", Some(requested), Origin::Cli)
                .await
        }
    });
    timeout(Duration::from_secs(1), gate.entered.notified())
        .await
        .unwrap();

    manager.end().await;
    manager
        .start("localhost:3000", None, Origin::Menu)
        .await
        .unwrap();
    let (new_session, new_store) = manager.active_session().unwrap();
    assert!(!Arc::ptr_eq(&old_session, &new_session));
    assert!(Arc::ptr_eq(&old_store, &new_store));
    manager
        .end_if(|| {
            manager
                .active_session()
                .is_some_and(|(active, _)| Arc::ptr_eq(&active, &old_session))
        })
        .await;
    assert!(Arc::ptr_eq(
        &manager.active_session().unwrap().0,
        &new_session
    ));

    ui.confirmed.store(true, Ordering::SeqCst);
    gate.release.notify_one();
    timeout(Duration::from_secs(1), gate.entered.notified())
        .await
        .unwrap();
    ui.confirmed.store(false, Ordering::SeqCst);
    gate.release.notify_one();
    assert_eq!(cli.await.unwrap().unwrap_err().code, ErrorCode::Declined);
    assert!(Arc::ptr_eq(
        &manager.active_session().unwrap().0,
        &new_session
    ));
}

#[tokio::test]
async fn browser_failure_leaves_no_active_review() {
    let project = tempfile::tempdir().unwrap();
    let (manager, browser, ui) = setup(project.path());
    browser.fail.store(true, Ordering::SeqCst);
    let err = manager
        .start("localhost:3000", None, Origin::Menu)
        .await
        .err()
        .unwrap();
    assert!(matches!(err.code, ErrorCode::Chrome));
    assert_eq!(err.message, "Chrome unavailable");
    assert!(manager.active_store().is_none());
    assert!(ui.states.lock().unwrap().iter().all(Option::is_none));
    browser.fail.store(false, Ordering::SeqCst);
    assert!(
        !manager
            .start("localhost:3000", None, Origin::Menu)
            .await
            .unwrap()
            .reused
    );
}

#[tokio::test]
async fn subdir_project_dir_maps_to_repo_root() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .current_dir(dir.path())
            .status()
            .unwrap()
            .success()
    );
    let sub = dir.path().join("apps/web");
    fs::create_dir_all(&sub).unwrap();
    let (manager, _, _) = setup(&dir.path().join("inbox"));
    for origin in [Origin::Agent, Origin::Menu] {
        let review = manager
            .start("localhost:4321", Some(sub.clone()), origin)
            .await
            .unwrap();
        assert_eq!(review.project_root, dir.path().canonicalize().unwrap());
        assert_eq!(
            review.notes_dir,
            review.project_root.join(".ainotate/notes")
        );
        manager.end().await;
    }
    assert!(!sub.join(".ainotate").exists());
}

#[tokio::test]
async fn notes_api_works_without_active_review() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_owned();
    let (manager, _, ui) = setup(&root);
    let store = manager.store_for(&root).unwrap();
    let id = create_note(&store);
    let notes = manager
        .handle(Request::ListNotes {
            project_dir: root.clone(),
            statuses: vec![Status::Open],
        })
        .await
        .unwrap();
    assert!(matches!(notes, Reply::Notes(ref list) if list.len() == 1 && list[0].id == id));
    let detail = manager
        .handle(Request::GetNote {
            project_dir: root.clone(),
            id,
        })
        .await
        .unwrap();
    assert!(
        matches!(detail, Reply::Note(ref note) if note.id == id && note.markdown.contains("Move this label.") && note.files.crop.is_file())
    );
    let resolved = manager
        .handle(Request::ResolveNote {
            project_dir: root.clone(),
            id,
            summary: "Moved the label.".into(),
        })
        .await
        .unwrap();
    assert!(
        matches!(resolved, Reply::Resolved(ref result) if result.status == Status::Resolved && !result.after_shot
            && result.after_skipped.as_deref() == Some("No review of this project is open."))
    );
    assert_eq!(ui.note_updates.load(Ordering::SeqCst), 1);
    let invalid_transition = manager
        .handle(Request::ResolveNote {
            project_dir: root.clone(),
            id,
            summary: "Already moved.".into(),
        })
        .await
        .unwrap_err();
    assert_eq!(invalid_transition.code, ErrorCode::InvalidState);
    let missing = manager
        .handle(Request::GetNote {
            project_dir: root,
            id: id + 1,
        })
        .await
        .unwrap_err();
    assert_eq!(missing.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn resolving_active_note_refreshes_count_without_restarting_review() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, _, ui) = setup(dir.path());
    let store = manager.store_for(dir.path()).unwrap();
    let id = create_note(&store);
    manager
        .start("localhost:3000", None, Origin::Menu)
        .await
        .unwrap();
    assert!(Arc::ptr_eq(&store, &manager.active_store().unwrap()));
    manager
        .handle(Request::ResolveNote {
            project_dir: dir.path().into(),
            id,
            summary: "Moved the label.".into(),
        })
        .await
        .unwrap();
    assert_eq!(ui.note_updates.load(Ordering::SeqCst), 1);
    assert_eq!(ui.states.lock().unwrap().len(), 1);
}

fn create_note(store: &ainotate::store::NoteStore) -> u32 {
    let png = encode_png(&RgbaImage::new(1, 1));
    store
        .create(NewNote {
            text: "Move this label.".into(),
            kind: Kind::Annotate,
            meta: NoteMeta {
                url: None,
                app: None,
                viewport: None,
                color_scheme: None,
                reduced_motion: None,
                crop: Rect {
                    x: 0.,
                    y: 0.,
                    width: 1.,
                    height: 1.,
                },
                target: None,
                source: None,
            },
            images: PreparedImages {
                crop_png: png.clone(),
                context_png: png.clone(),
                viewport_png: png,
            },
        })
        .unwrap()
}

#[tokio::test]
async fn configured_inbox_remains_separate_inside_a_git_checkout() {
    let temp = tempfile::tempdir().unwrap();
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .arg(temp.path())
            .status()
            .unwrap()
            .success()
    );
    let inbox = temp.path().join("data/inbox");
    let (manager, _, _) = setup(&inbox);
    let review = manager
        .start("localhost:4321", None, Origin::Menu)
        .await
        .unwrap();
    assert_eq!(review.project_root, inbox.canonicalize().unwrap());
    assert_eq!(
        manager.store_for(&inbox).unwrap().root(),
        review.project_root
    );
    assert!(!temp.path().join(".ainotate").exists());
    assert!(
        !fs::read_to_string(temp.path().join(".git/info/exclude"))
            .unwrap()
            .contains(".ainotate/")
    );
    assert_eq!(
        manager.store_for(temp.path()).unwrap().root(),
        temp.path().canonicalize().unwrap()
    );
}

fn create_targeted_note(store: &ainotate::store::NoteStore) -> u32 {
    let png = encode_png(&RgbaImage::new(1, 1));
    let rect = |x, y, width, height| Rect {
        x,
        y,
        width,
        height,
    };
    store
        .create(NewNote {
            text: "Tighten the button.".into(),
            kind: Kind::Annotate,
            meta: NoteMeta {
                url: Some("http://localhost:4321/about#team".into()),
                app: None,
                viewport: None,
                color_scheme: None,
                reduced_motion: None,
                crop: rect(10., 20., 200., 80.),
                target: Some(Target {
                    selector: "#cta".into(),
                    tag: "button".into(),
                    text: "Start".into(),
                    bbox: rect(30., 40., 100., 30.),
                    hover: false,
                    styles: Default::default(),
                }),
                source: Some(Source {
                    file: "src/components/Hero.astro".into(),
                    line: Some(42),
                    column: Some(5),
                    component: Some("Hero".into()),
                }),
            },
            images: PreparedImages {
                crop_png: png.clone(),
                context_png: png.clone(),
                viewport_png: png,
            },
        })
        .unwrap()
}

async fn resolve(manager: &ReviewManager<Browser, Interface>, root: &Path, id: u32) -> Reply {
    manager
        .handle(Request::ResolveNote {
            project_dir: root.to_owned(),
            id,
            summary: "Tightened it.".into(),
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn resolving_in_the_active_review_saves_an_after_image() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, browser, _) = setup(dir.path());
    manager
        .start("localhost:4321", None, Origin::Menu)
        .await
        .unwrap();
    let store = manager.active_store().unwrap();
    let id = create_targeted_note(&store);
    *browser.after.lock().unwrap() = Some(Ok(vec![7, 8, 9]));

    let reply = resolve(&manager, store.root(), id).await;
    assert!(matches!(reply, Reply::Resolved(ref r) if r.after_shot && r.after_skipped.is_none()));
    let request = browser.after_requests.lock().unwrap()[0].clone();
    assert_eq!(request.url, "http://localhost:4321/about#team");
    assert_eq!(request.selector, "#cta");
    assert_eq!(
        request.target_box,
        Rect {
            x: 30.,
            y: 40.,
            width: 100.,
            height: 30.
        }
    );
    assert_eq!(
        request.crop,
        Rect {
            x: 10.,
            y: 20.,
            width: 200.,
            height: 80.
        }
    );
    assert_eq!(
        request.source_file.as_deref(),
        Some(
            store
                .root()
                .join("src/components/Hero.astro")
                .to_str()
                .unwrap()
        )
    );
    assert_eq!(request.source_loc.as_deref(), Some("42:5"));
    let (note, files) = store.get(id).unwrap();
    assert_eq!(note.front.status, Status::Resolved);
    assert_eq!(fs::read(files.after.unwrap()).unwrap(), [7, 8, 9]);
}

#[tokio::test]
async fn after_image_failures_are_recorded_without_undoing_the_resolution() {
    let dir = tempfile::tempdir().unwrap();
    let (manager, browser, _) = setup(dir.path());
    manager
        .start("localhost:4321", None, Origin::Menu)
        .await
        .unwrap();
    let store = manager.active_store().unwrap();
    let id = create_targeted_note(&store);
    let plain = create_note(&store);
    let (_, files) = store.get(id).unwrap();
    fs::write(files.dir.join("after.png"), [1]).unwrap();
    *browser.after.lock().unwrap() = Some(Err("The element is gone.".into()));

    let reply = resolve(&manager, store.root(), id).await;
    assert!(
        matches!(reply, Reply::Resolved(ref r) if r.status == Status::Resolved
        && !r.after_shot && r.after_skipped.as_deref() == Some("The element is gone."))
    );
    let (note, files) = store.get(id).unwrap();
    assert_eq!(files.after, None);
    assert_eq!(
        note.front.after_skipped.as_deref(),
        Some("The element is gone.")
    );

    let reply = resolve(&manager, store.root(), plain).await;
    assert!(matches!(reply, Reply::Resolved(ref r)
        if r.after_skipped.as_deref() == Some("The note has no saved element to find.")));
    assert_eq!(browser.after_requests.lock().unwrap().len(), 1);
}
