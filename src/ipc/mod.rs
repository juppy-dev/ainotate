pub mod client;
pub mod server;

use std::{future::Future, path::PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::store::{NoteFiles, NoteSummary, note::Status};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Agent,
    Cli,
    Menu,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Ping,
    StartReview {
        url: String,
        project_dir: Option<PathBuf>,
        origin: Origin,
    },
    ListNotes {
        project_dir: PathBuf,
        statuses: Vec<Status>,
    },
    GetNote {
        project_dir: PathBuf,
        id: u32,
    },
    ResolveNote {
        project_dir: PathBuf,
        id: u32,
        summary: String,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Pong,
    Review(ReviewInfo),
    Notes(Vec<NoteSummary>),
    Note(NoteDetail),
    Resolved(ResolveResult),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ReviewInfo {
    pub project_root: PathBuf,
    pub notes_dir: PathBuf,
    pub url: String,
    pub reused: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct NoteDetail {
    pub id: u32,
    pub markdown: String,
    pub files: NoteFiles,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ResolveResult {
    pub id: u32,
    pub status: Status,
    pub after_shot: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_skipped: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    AlreadyActive,
    Declined,
    NotFound,
    InvalidState,
    Chrome,
    Internal,
}

#[derive(Clone, Debug, Deserialize, Error, PartialEq, Eq, Serialize)]
#[error("{message}")]
#[serde(into = "Failure", try_from = "Failure")]
pub struct IpcError {
    pub code: ErrorCode,
    pub message: String,
}

impl IpcError {
    fn internal(error: impl ToString) -> Self {
        Self {
            code: ErrorCode::Internal,
            message: error.to_string(),
        }
    }
}

pub trait Handler: Send + Sync + 'static {
    fn handle(&self, req: Request) -> impl Future<Output = Result<Reply, IpcError>> + Send;
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WireReply {
    Success(Success),
    Failure(IpcError),
}

#[derive(Deserialize, Serialize)]
struct Success {
    ok: bool,
    data: Reply,
}

#[derive(Deserialize, Serialize)]
struct Failure {
    ok: bool,
    error: ErrorBody,
}

#[derive(Deserialize, Serialize)]
struct ErrorBody {
    code: ErrorCode,
    message: String,
}

impl From<IpcError> for Failure {
    fn from(error: IpcError) -> Self {
        let IpcError { code, message } = error;
        Self {
            ok: false,
            error: ErrorBody { code, message },
        }
    }
}

impl TryFrom<Failure> for IpcError {
    type Error = &'static str;

    fn try_from(failure: Failure) -> Result<Self, Self::Error> {
        if failure.ok {
            return Err("invalid IPC failure reply");
        }
        let ErrorBody { code, message } = failure.error;
        Ok(Self { code, message })
    }
}
