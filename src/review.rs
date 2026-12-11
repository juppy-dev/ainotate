use std::{
    collections::HashMap,
    future::Future,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
};

use crate::{
    cli::normalize_url,
    geom::Rect,
    ipc::{
        ErrorCode, Handler, IpcError, NoteDetail, Origin, Reply, Request, ResolveResult, ReviewInfo,
    },
    store::{
        NoteStore, StoreError,
        project::{canonical_path, project_root},
    },
};

pub trait BrowserControl: Send + Sync + 'static {
    fn launch(&self, url: &str) -> impl Future<Output = Result<(), String>> + Send;
    fn open_tab(&self, url: &str) -> impl Future<Output = Result<(), String>> + Send;
    fn open_in_chrome(&self, url: &str) -> impl Future<Output = Result<(), String>> + Send {
        self.open_tab(url)
    }
    fn disconnect(&self) {}
    /// Captures the fixed page for a resolved note, or explains why it can't.
    fn after_image(
        &self,
        _request: AfterRequest,
    ) -> impl Future<Output = Result<Vec<u8>, String>> + Send {
        std::future::ready(Err("This review browser can’t capture after-images.".into()))
    }
}

/// Where a resolved note's element was, so the page can be captured at the same spot.
#[derive(Clone, Debug, PartialEq)]
pub struct AfterRequest {
    pub url: String,
    pub selector: String,
    /// The element's box when the note was captured, in viewport CSS pixels.
    pub target_box: Rect,
    /// The saved selection in the same units, shifted with the element when it moves.
    pub crop: Rect,
    /// Absolute path, matching Astro's `data-astro-source-file`.
    pub source_file: Option<String>,
    /// `line:column`, matching Astro's `data-astro-source-loc`.
    pub source_loc: Option<String>,
}

pub trait Ui: Send + Sync + 'static {
    fn confirm_switch(&self, active: &Path, requested: &Path) -> impl Future<Output = bool> + Send;
    fn prepare_review(&self, _origin: Origin) -> impl Future<Output = Result<(), IpcError>> + Send {
        std::future::ready(Ok(()))
    }
    fn review_changed(&self, active: Option<ActiveReviewInfo>);
    fn notes_changed(&self, _root: &Path) {}
}

#[derive(Clone, Debug)]
pub struct ActiveReviewInfo {
    pub project_root: PathBuf,
    pub url: String,
    pub inbox: bool,
}

#[derive(Clone)]
struct ActiveReview {
    info: Arc<ActiveReviewInfo>,
    store: Arc<NoteStore>,
}

pub struct ReviewManager<B, U> {
    browser: B,
    ui: U,
    inbox: PathBuf,
    transition: tokio::sync::Mutex<()>,
    active: RwLock<Option<ActiveReview>>,
    stores: Mutex<HashMap<PathBuf, Arc<NoteStore>>>,
}

impl<B: BrowserControl, U: Ui> ReviewManager<B, U> {
    pub fn new(browser: B, ui: U, inbox: PathBuf) -> Self {
        Self {
            browser,
            ui,
            inbox: canonical_path(&inbox),
            transition: tokio::sync::Mutex::new(()),
            active: RwLock::new(None),
            stores: Mutex::new(HashMap::new()),
        }
    }

    pub async fn start(
        &self,
        url: &str,
        project_dir: Option<PathBuf>,
        origin: Origin,
    ) -> Result<ReviewInfo, IpcError> {
        let root = project_dir
            .as_deref()
            .map(|p| self.root_for(p))
            .unwrap_or_else(|| self.inbox.clone());
        let inbox = root == self.inbox;
        let url = normalize_url(url);
        let mut confirmed = None;

        loop {
            let transition = self.transition.lock().await;
            let active = self.active.read().unwrap().clone();
            if let Some(active) = active {
                if active.info.project_root == root {
                    self.browser.open_tab(&url).await.map_err(chrome_error)?;
                    return Ok(review_info(&active.store, url, true));
                }
                if origin == Origin::Agent {
                    return Err(IpcError {
                        code: ErrorCode::AlreadyActive,
                        message: format!(
                            "A review of {} is open. Ask the user to end it from the ainotate menu.",
                            active.info.project_root.display()
                        ),
                    });
                }
                if !confirmed
                    .as_ref()
                    .is_some_and(|info| Arc::ptr_eq(info, &active.info))
                {
                    // Let agent requests proceed while the dialog is open. Approval applies only to this session.
                    drop(transition);
                    if !self
                        .ui
                        .confirm_switch(&active.info.project_root, &root)
                        .await
                    {
                        return Err(IpcError {
                            code: ErrorCode::Declined,
                            message: "Review switch canceled.".into(),
                        });
                    }
                    confirmed = Some(active.info);
                    continue;
                }
                self.end_active();
            }

            let store = self.store_at(root)?;
            if let Err(error) = self.browser.launch(&url).await {
                self.browser.disconnect();
                return Err(chrome_error(error));
            }
            if let Err(error) = self.ui.prepare_review(origin).await {
                self.browser.disconnect();
                self.ui.review_changed(None);
                return Err(error);
            }

            let response = review_info(&store, url, false);
            let info = ActiveReviewInfo {
                project_root: response.project_root.clone(),
                url: response.url.clone(),
                inbox,
            };
            *self.active.write().unwrap() = Some(ActiveReview {
                info: Arc::new(info.clone()),
                store,
            });
            self.ui.review_changed(Some(info));
            return Ok(response);
        }
    }

    pub async fn end(&self) {
        self.end_if(|| true).await;
    }

    pub async fn open_in_chrome(
        &self,
        session: &Arc<ActiveReviewInfo>,
        url: &str,
    ) -> Result<(), IpcError> {
        let _transition = self.transition.lock().await;
        if self
            .active_session()
            .is_some_and(|(active, _)| Arc::ptr_eq(&active, session))
        {
            self.browser
                .open_in_chrome(url)
                .await
                .map_err(chrome_error)?;
        }
        Ok(())
    }

    /// Recheck the browser connection after any pending review transition completes.
    pub async fn end_if(&self, condition: impl FnOnce() -> bool + Send) {
        let _transition = self.transition.lock().await;
        if condition() {
            self.end_active();
        }
    }

    fn end_active(&self) {
        let ended = self.active.write().unwrap().take();
        if ended.is_some() {
            self.browser.disconnect();
            self.ui.review_changed(None);
        }
    }

    pub fn active(&self) -> Option<ActiveReviewInfo> {
        self.active
            .read()
            .unwrap()
            .as_ref()
            .map(|active| (*active.info).clone())
    }

    pub fn active_store(&self) -> Option<Arc<NoteStore>> {
        self.active
            .read()
            .unwrap()
            .as_ref()
            .map(|active| active.store.clone())
    }

    /// The info pointer identifies one review session, even when the same store is reused later.
    pub fn active_session(&self) -> Option<(Arc<ActiveReviewInfo>, Arc<NoteStore>)> {
        let active = self.active.read().unwrap();
        active
            .as_ref()
            .map(|active| (active.info.clone(), active.store.clone()))
    }

    pub(crate) fn create_if_current(
        &self,
        session: &Arc<ActiveReviewInfo>,
        note: crate::store::NewNote,
    ) -> Result<Option<u32>, StoreError> {
        // Hold the session through the write so a concurrent review switch cannot reuse its store.
        let active = self.active.read().unwrap();
        active
            .as_ref()
            .filter(|a| Arc::ptr_eq(&a.info, session))
            .map(|a| a.store.create(note))
            .transpose()
    }

    pub fn store_for(&self, project_dir: &Path) -> Result<Arc<NoteStore>, IpcError> {
        self.store_at(self.root_for(project_dir))
    }

    fn root_for(&self, dir: &Path) -> PathBuf {
        if canonical_path(dir) == self.inbox {
            self.inbox.clone()
        } else {
            project_root(dir)
        }
    }

    fn store_at(&self, root: PathBuf) -> Result<Arc<NoteStore>, IpcError> {
        if let Some(store) = self.stores.lock().unwrap().get(&root) {
            return Ok(store.clone());
        }
        let store = Arc::new(NoteStore::open_root(&root).map_err(store_error)?);
        let mut stores = self.stores.lock().unwrap();
        Ok(stores
            .entry(store.root().to_owned())
            .or_insert(store)
            .clone())
    }
}

impl<B: BrowserControl, U: Ui> Handler for ReviewManager<B, U> {
    async fn handle(&self, request: Request) -> Result<Reply, IpcError> {
        match request {
            Request::Ping => Ok(Reply::Pong),
            Request::StartReview {
                url,
                project_dir,
                origin,
            } => self
                .start(&url, project_dir, origin)
                .await
                .map(Reply::Review),
            Request::ListNotes {
                project_dir,
                statuses,
            } => {
                let notes = self
                    .store_for(&project_dir)?
                    .list(&statuses)
                    .map_err(store_error)?;
                Ok(Reply::Notes(notes))
            }
            Request::GetNote { project_dir, id } => {
                let (note, files) = self.store_for(&project_dir)?.get(id).map_err(store_error)?;
                Ok(Reply::Note(NoteDetail {
                    id,
                    markdown: note.render(),
                    files,
                }))
            }
            Request::ResolveNote {
                project_dir,
                id,
                summary,
            } => {
                let store = self.store_for(&project_dir)?;
                let status = store.resolve(id, &summary).map_err(store_error)?;
                // The resolution stands even when the after-image can't be taken or saved.
                let after = self.capture_after(&store, id).await;
                let after_skipped =
                    match store.record_after(id, after.as_deref().map_err(String::as_str)) {
                        Ok(()) => after.err(),
                        Err(error) => Some(format!("Couldn’t save the after-image: {error}")),
                    };
                self.ui.notes_changed(store.root());
                Ok(Reply::Resolved(ResolveResult {
                    id,
                    status,
                    after_shot: after_skipped.is_none(),
                    after_skipped,
                }))
            }
        }
    }
}

impl<B: BrowserControl, U: Ui> ReviewManager<B, U> {
    async fn capture_after(&self, store: &NoteStore, id: u32) -> Result<Vec<u8>, String> {
        if !self
            .active_store()
            .is_some_and(|active| active.root() == store.root())
        {
            return Err("No review of this project is open.".into());
        }
        let (note, _) = store.get(id).map_err(|error| error.to_string())?;
        let (Some(url), Some(target)) = (note.front.url, note.front.target) else {
            return Err("The note has no saved element to find.".into());
        };
        let source = note.front.source;
        let request = AfterRequest {
            url,
            selector: target.selector,
            target_box: target.bbox,
            crop: note.front.crop,
            source_file: source
                .as_ref()
                .map(|s| store.root().join(&s.file).to_string_lossy().into_owned()),
            source_loc: source.and_then(|s| Some(format!("{}:{}", s.line?, s.column?))),
        };
        // The page waits up to five seconds to settle; leave room for the capture itself.
        tokio::time::timeout(
            std::time::Duration::from_secs(8),
            self.browser.after_image(request),
        )
        .await
        .unwrap_or_else(|_| Err("The page took too long to capture.".into()))
    }
}

fn review_info(store: &NoteStore, url: String, reused: bool) -> ReviewInfo {
    ReviewInfo {
        project_root: store.root().to_owned(),
        notes_dir: store.notes_dir(),
        url,
        reused,
    }
}

fn chrome_error(message: String) -> IpcError {
    IpcError {
        code: ErrorCode::Chrome,
        message,
    }
}

fn store_error(error: StoreError) -> IpcError {
    let code = match error {
        StoreError::NotFound(_) => ErrorCode::NotFound,
        StoreError::InvalidTransition { .. } => ErrorCode::InvalidState,
        StoreError::Io(_) | StoreError::Format(_) => ErrorCode::Internal,
    };
    IpcError {
        code,
        message: error.to_string(),
    }
}
