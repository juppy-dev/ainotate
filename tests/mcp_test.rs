use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use ainotate::{
    imaging::encode_png,
    ipc::{ErrorCode, IpcError, NoteDetail, Origin, Reply, Request, ResolveResult, ReviewInfo},
    mcp::{AinotateMcp, NotesApi},
    store::{NoteFiles, note::Status},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::RgbaImage;

struct FakeApi {
    requests: Arc<Mutex<Vec<Request>>>,
    reply: Result<Reply, IpcError>,
}

impl FakeApi {
    fn new(reply: Result<Reply, IpcError>) -> Self {
        Self {
            requests: Arc::default(),
            reply,
        }
    }
}

impl NotesApi for FakeApi {
    async fn request(&self, request: Request) -> Result<Reply, IpcError> {
        self.requests.lock().unwrap().push(request);
        self.reply.clone()
    }
}

#[tokio::test]
async fn get_note_returns_text_then_two_png_images() {
    let root = tempfile::tempdir().unwrap();
    let crop = root.path().join("crop.png");
    let context = root.path().join("context.png");
    let viewport = root.path().join("viewport.png");
    let crop_png = encode_png(&RgbaImage::new(2, 3));
    let context_png = encode_png(&RgbaImage::new(3, 4));
    std::fs::write(&crop, &crop_png).unwrap();
    std::fs::write(&context, &context_png).unwrap();
    let api = FakeApi::new(Ok(Reply::Note(NoteDetail {
        id: 3,
        markdown: "Fix this button".into(),
        files: NoteFiles {
            dir: root.path().into(),
            note: root.path().join("note.md"),
            crop: crop.clone(),
            context: context.clone(),
            viewport: viewport.clone(),
            after: None,
        },
    })));
    let server = AinotateMcp::new(api);
    let result = server.get_note("/repo".into(), 3).await;
    assert_eq!(result.is_error, Some(false));
    assert!(result.structured_content.is_none());
    assert_eq!(result.content.len(), 3);
    assert_eq!(
        result.content[0].as_text().unwrap().text,
        format!(
            "Fix this button\n\nFiles:\n- crop: {}\n- context: {}\n- viewport: {}",
            crop.display(),
            context.display(),
            viewport.display()
        )
    );
    for (block, bytes) in result.content[1..].iter().zip([crop_png, context_png]) {
        let image = block.as_image().unwrap();
        assert_eq!(image.mime_type, "image/png");
        assert_eq!(STANDARD.decode(&image.data).unwrap(), bytes);
    }
}

#[tokio::test]
async fn list_notes_defaults_to_open_and_reopened() {
    let list = FakeApi::new(Ok(Reply::Notes(vec![])));
    let requests = list.requests.clone();
    let server = AinotateMcp::new(list);
    let result = server.list_notes("/repo".into(), None).await;
    assert_eq!(result.content[0].as_text().unwrap().text, "[]");
    assert!(matches!(
        requests.lock().unwrap().as_slice(),
        [Request::ListNotes { project_dir, statuses }]
            if project_dir == Path::new("/repo") && statuses == &[Status::Open, Status::Reopened]
    ));
}

#[tokio::test]
async fn list_notes_maps_each_explicit_status() {
    for (filter, expected) in [
        ("open", vec![Status::Open, Status::Reopened]),
        ("resolved", vec![Status::Resolved]),
        ("reopened", vec![Status::Reopened]),
        ("closed", vec![Status::Closed]),
        (
            "all",
            vec![
                Status::Open,
                Status::Resolved,
                Status::Reopened,
                Status::Closed,
            ],
        ),
    ] {
        let api = FakeApi::new(Ok(Reply::Notes(vec![])));
        let requests = api.requests.clone();
        AinotateMcp::new(api)
            .list_notes("/repo".into(), Some(filter.into()))
            .await;
        assert!(
            matches!(requests.lock().unwrap().as_slice(),
                [Request::ListNotes { statuses, .. }] if *statuses == expected
            ),
            "{filter}"
        );
    }
}

#[tokio::test]
async fn start_review_sends_agent_origin() {
    let url = "http://localhost:3000";
    let api = FakeApi::new(Ok(Reply::Review(ReviewInfo {
        project_root: "/repo".into(),
        notes_dir: "/repo/.ainotate/notes".into(),
        url: url.into(),
        reused: false,
    })));
    let requests = api.requests.clone();
    let result = AinotateMcp::new(api)
        .start_review(url.into(), "/repo".into())
        .await;
    assert_eq!(
        result.content[0].as_text().unwrap().text,
        "Review open for /repo at http://localhost:3000. Notes go to /repo/.ainotate/notes. Wait until the user says they're done, then call list_notes."
    );
    assert!(matches!(
        requests.lock().unwrap().as_slice(),
        [Request::StartReview { url: request_url, project_dir: Some(dir), origin: Origin::Agent }]
            if request_url == url && dir == Path::new("/repo")
    ));
}

#[tokio::test]
async fn already_active_maps_to_tool_error() {
    let message = "A review of /other is already open.";
    let result = AinotateMcp::new(FakeApi::new(Err(IpcError {
        code: ErrorCode::AlreadyActive,
        message: message.into(),
    })))
    .start_review("http://localhost:3000".into(), "/repo".into())
    .await;
    assert_eq!(result.is_error, Some(true));
    assert_eq!(result.content[0].as_text().unwrap().text, message);
}

#[tokio::test]
async fn get_note_adds_the_after_image_third() {
    let root = tempfile::tempdir().unwrap();
    let path = |name: &str| root.path().join(name);
    let after_png = encode_png(&RgbaImage::new(5, 1));
    for (name, png) in [
        ("crop.png", encode_png(&RgbaImage::new(2, 3))),
        ("context.png", encode_png(&RgbaImage::new(3, 4))),
        ("after.png", after_png.clone()),
    ] {
        std::fs::write(path(name), png).unwrap();
    }
    let api = FakeApi::new(Ok(Reply::Note(NoteDetail {
        id: 3,
        markdown: "Fix this button".into(),
        files: NoteFiles {
            dir: root.path().into(),
            note: path("note.md"),
            crop: path("crop.png"),
            context: path("context.png"),
            viewport: path("viewport.png"),
            after: Some(path("after.png")),
        },
    })));
    let result = AinotateMcp::new(api).get_note("/repo".into(), 3).await;
    assert_eq!(result.content.len(), 4);
    let text = &result.content[0].as_text().unwrap().text;
    assert!(text.ends_with(&format!("- after: {}", path("after.png").display())));
    let image = result.content[3].as_image().unwrap();
    assert_eq!(STANDARD.decode(&image.data).unwrap(), after_png);
}

#[tokio::test]
async fn resolve_note_reports_the_after_image() {
    for (after_shot, after_skipped, expected) in [
        (
            true,
            None,
            "Note 4 resolved. The reviewer can compare it with an after-image.",
        ),
        (
            false,
            Some("The element is gone."),
            "Note 4 resolved. No after-image: The element is gone.",
        ),
    ] {
        let api = FakeApi::new(Ok(Reply::Resolved(ResolveResult {
            id: 4,
            status: Status::Resolved,
            after_shot,
            after_skipped: after_skipped.map(Into::into),
        })));
        let result = AinotateMcp::new(api)
            .resolve_note("/repo".into(), 4, "Fixed.".into())
            .await;
        assert_eq!(result.content[0].as_text().unwrap().text, expected);
    }
}
