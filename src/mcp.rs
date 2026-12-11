use std::{
    future::Future,
    io::Cursor,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use rmcp::{
    ServerHandler, ServiceExt,
    handler::server::{tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig},
    schemars::{self, JsonSchema},
    tool, tool_handler, tool_router,
};
use serde::Deserialize;

use crate::{
    imaging::{MAX_AGENT_EDGE, encode_png, fit_long_edge},
    ipc::{
        ErrorCode, IpcError, NoteDetail, Origin, Reply, Request,
        client::{connect_or_launch, launch_app_bundle},
    },
    paths::Paths,
    store::note::Status,
};

pub const SERVER_INSTRUCTIONS: &str = r#"ainotate holds visual review notes the user captured on a running website. Each note has the user's text, a cropped screenshot, a context screenshot, the page URL, the element (selector and styles) and, when known, the source file and line.
Workflow: after you finish frontend changes the user can see in a browser, offer once per finished task: "Open a review of <url>?" On yes, call start_review with the dev-server URL and the project directory. Then stop and wait; the user tells you when they're done.
On "done", call list_notes and handle notes in id order: get_note, fix the code, then resolve_note with a one-sentence summary of what changed. If you can't act on a note confidently, leave it open and ask about all skipped notes together at the end. Finish by saying how many notes you resolved."#;

pub trait NotesApi: Send + Sync + 'static {
    fn request(&self, req: Request) -> impl Future<Output = Result<Reply, IpcError>> + Send;
}

pub struct IpcNotesApi {
    socket: PathBuf,
}

impl IpcNotesApi {
    pub fn new(paths: Paths) -> Self {
        Self {
            socket: paths.socket,
        }
    }
}

impl NotesApi for IpcNotesApi {
    async fn request(&self, req: Request) -> Result<Reply, IpcError> {
        let mut client = connect_or_launch(&self.socket, launch_app_bundle)
            .await
            .map_err(|error| IpcError {
                code: ErrorCode::Internal,
                message: error.to_string(),
            })?;
        client.call(req).await
    }
}

pub struct AinotateMcp<A: NotesApi> {
    api: A,
    tool_router: ToolRouter<Self>,
}

impl<A: NotesApi> AinotateMcp<A> {
    pub fn new(api: A) -> Self {
        Self {
            api,
            tool_router: Self::tool_router(),
        }
    }

    pub async fn start_review(&self, url: String, project_dir: String) -> CallToolResult {
        let request = Request::StartReview {
            url,
            project_dir: Some(project_path(project_dir)),
            origin: Origin::Agent,
        };
        match self.api.request(request).await {
            Ok(Reply::Review(review)) if review.reused => {
                text_result(format!("Opened {} in the existing review.", review.url))
            }
            Ok(Reply::Review(review)) => text_result(format!(
                "Review open for {} at {}. Notes go to {}. Wait until the user says they're done, then call list_notes.",
                review.project_root.display(),
                review.url,
                review.notes_dir.display(),
            )),
            Err(error) => tool_error(error.message),
            _ => tool_error("Unexpected IPC reply to start_review"),
        }
    }

    pub async fn list_notes(&self, project_dir: String, status: Option<String>) -> CallToolResult {
        let statuses = match status.as_deref().unwrap_or("open") {
            "open" => vec![Status::Open, Status::Reopened],
            "resolved" => vec![Status::Resolved],
            "reopened" => vec![Status::Reopened],
            "closed" => vec![Status::Closed],
            "all" => vec![
                Status::Open,
                Status::Resolved,
                Status::Reopened,
                Status::Closed,
            ],
            status => {
                return tool_error(format!(
                    "Unknown note status '{status}'. Use open, resolved, reopened, closed, or all."
                ));
            }
        };
        let request = Request::ListNotes {
            project_dir: project_path(project_dir),
            statuses,
        };
        match self.api.request(request).await {
            Ok(Reply::Notes(notes)) => match serde_json::to_string(&notes) {
                Ok(json) => text_result(json),
                Err(error) => tool_error(error.to_string()),
            },
            Err(error) => tool_error(error.message),
            _ => tool_error("Unexpected IPC reply to list_notes"),
        }
    }

    pub async fn get_note(&self, project_dir: String, id: u32) -> CallToolResult {
        let request = Request::GetNote {
            project_dir: project_path(project_dir),
            id,
        };
        match self.api.request(request).await {
            Ok(Reply::Note(note)) => match note_content(note).await {
                Ok(content) => CallToolResult::success(content),
                Err(error) => tool_error(format!("{error:#}")),
            },
            Err(error) => tool_error(error.message),
            _ => tool_error("Unexpected IPC reply to get_note"),
        }
    }

    pub async fn resolve_note(
        &self,
        project_dir: String,
        id: u32,
        summary: String,
    ) -> CallToolResult {
        let request = Request::ResolveNote {
            project_dir: project_path(project_dir),
            id,
            summary,
        };
        match self.api.request(request).await {
            Ok(Reply::Resolved(note)) => text_result(match (note.after_shot, note.after_skipped) {
                (_, Some(reason)) => format!("Note {} resolved. No after-image: {reason}", note.id),
                (true, None) => format!(
                    "Note {} resolved. The reviewer can compare it with an after-image.",
                    note.id
                ),
                (false, None) => format!("Note {} resolved.", note.id),
            }),
            Err(error) => tool_error(error.message),
            _ => tool_error("Unexpected IPC reply to resolve_note"),
        }
    }
}

#[derive(Deserialize, JsonSchema)]
struct StartReviewParams {
    /// The running dev-server URL to open for review.
    url: String,
    /// Absolute path of the project the notes belong to, or `~/.ainotate/inbox` for the inbox.
    project_dir: String,
}

#[derive(Deserialize, JsonSchema)]
struct ListNotesParams {
    /// Absolute path of the project the notes belong to, or `~/.ainotate/inbox` for the inbox.
    project_dir: String,
    /// Use open (default, includes reopened), resolved, reopened, closed, or all.
    status: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct GetNoteParams {
    /// Absolute path of the project the notes belong to, or `~/.ainotate/inbox` for the inbox.
    project_dir: String,
    /// Numeric note ID returned by list_notes.
    id: u32,
}

#[derive(Deserialize, JsonSchema)]
struct ResolveNoteParams {
    /// Absolute path of the project the notes belong to, or `~/.ainotate/inbox` for the inbox.
    project_dir: String,
    /// Numeric note ID returned by list_notes.
    id: u32,
    /// One sentence explaining the change that addressed the note.
    summary: String,
}

#[tool_router]
impl<A: NotesApi> AinotateMcp<A> {
    #[tool(
        name = "start_review",
        description = "Open the running website in the user's browser after they request or accept a review. Wait for them to say they're done before reading notes."
    )]
    async fn start_review_tool(
        &self,
        Parameters(args): Parameters<StartReviewParams>,
    ) -> CallToolResult {
        self.start_review(args.url, args.project_dir).await
    }

    #[tool(
        name = "list_notes",
        description = "List visual review notes by ID. Defaults to open and reopened notes. Call after the user says they are done reviewing."
    )]
    async fn list_notes_tool(
        &self,
        Parameters(args): Parameters<ListNotesParams>,
    ) -> CallToolResult {
        self.list_notes(args.project_dir, args.status).await
    }

    #[tool(
        name = "get_note",
        description = "Read a review note by ID, including the user's text, page and source context, screenshot paths, and two inline screenshots."
    )]
    async fn get_note_tool(&self, Parameters(args): Parameters<GetNoteParams>) -> CallToolResult {
        self.get_note(args.project_dir, args.id).await
    }

    #[tool(
        name = "resolve_note",
        description = "Mark an open or reopened note as resolved after making the fix. Record a one-sentence summary of what changed."
    )]
    async fn resolve_note_tool(
        &self,
        Parameters(args): Parameters<ResolveNoteParams>,
    ) -> CallToolResult {
        self.resolve_note(args.project_dir, args.id, args.summary)
            .await
    }
}

#[tool_handler(router = self.tool_router)]
impl<A: NotesApi> ServerHandler for AinotateMcp<A> {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                env!("CARGO_PKG_NAME"),
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(SERVER_INSTRUCTIONS)
    }
}

#[tokio::main]
pub async fn run_stdio() -> Result<()> {
    let api = IpcNotesApi::new(Paths::from_env());
    let server = AinotateMcp::new(api)
        .serve(rmcp::transport::stdio())
        .await?;
    server.waiting().await?;
    Ok(())
}

fn project_path(project_dir: String) -> PathBuf {
    if Path::new(&project_dir) == Path::new("~/.ainotate/inbox") {
        return Paths::from_env().inbox;
    }
    if let Some(path) = project_dir.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(path.trim_start_matches('/'));
    }
    project_dir.into()
}

fn text_result(text: impl Into<String>) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(text)])
}

fn tool_error(message: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

async fn note_content(note: NoteDetail) -> Result<Vec<ContentBlock>> {
    let files = note.files;
    let mut text = format!(
        "{}\n\nFiles:\n- crop: {}\n- context: {}\n- viewport: {}",
        note.markdown,
        files.crop.display(),
        files.context.display(),
        files.viewport.display()
    );
    if let Some(after) = &files.after {
        text.push_str(&format!("\n- after: {}", after.display()));
    }
    let mut content = vec![
        ContentBlock::text(text),
        png_content(&files.crop).await?,
        png_content(&files.context).await?,
    ];
    // The third image keeps agents within the three-image limit.
    if let Some(after) = &files.after {
        content.push(png_content(after).await?);
    }
    Ok(content)
}

async fn png_content(path: &Path) -> Result<ContentBlock> {
    let png = tokio::fs::read(path)
        .await
        .with_context(|| format!("Could not read {}", path.display()))?;
    let decoder = ImageReader::with_format(Cursor::new(&png), ImageFormat::Png)
        .into_decoder()
        .with_context(|| format!("Could not open {}", path.display()))?;
    let (width, height) = decoder.dimensions();
    let data = if width.max(height) > MAX_AGENT_EDGE {
        let image = DynamicImage::from_decoder(decoder)
            .with_context(|| format!("Could not decode {}", path.display()))?
            .into_rgba8();
        STANDARD.encode(encode_png(&fit_long_edge(&image, MAX_AGENT_EDGE)))
    } else {
        STANDARD.encode(&png)
    };
    Ok(ContentBlock::image(data, "image/png"))
}
