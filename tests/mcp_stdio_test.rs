use ainotate::{
    imaging::{MAX_AGENT_EDGE, encode_png},
    ipc::{
        ErrorCode, Handler, IpcError, NoteDetail, Origin, Reply, Request, ResolveResult,
        ReviewInfo, server::serve,
    },
    mcp::SERVER_INSTRUCTIONS,
    store::{NoteFiles, note::Status},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::RgbaImage;
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::PathBuf, process::Stdio, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{ChildStdin, ChildStdout, Command},
};

struct Project {
    root: PathBuf,
    inbox: PathBuf,
    files: NoteFiles,
}

impl Handler for Project {
    async fn handle(&self, request: Request) -> Result<Reply, IpcError> {
        match request {
            Request::StartReview {
                url,
                project_dir,
                origin,
            } => {
                assert_eq!(project_dir.as_deref(), Some(self.root.as_path()));
                assert_eq!(origin, Origin::Agent);
                if url.ends_with("/active") {
                    return Err(IpcError {
                        code: ErrorCode::AlreadyActive,
                        message: "A review of /other is already open.".into(),
                    });
                }
                Ok(Reply::Review(ReviewInfo {
                    project_root: self.root.clone(),
                    notes_dir: self.root.join(".ainotate/notes"),
                    reused: url.ends_with("/tab"),
                    url,
                }))
            }
            Request::ListNotes {
                project_dir,
                statuses,
            } => {
                if project_dir == self.inbox {
                    assert_eq!(statuses, [Status::Open, Status::Reopened]);
                } else {
                    assert_eq!(project_dir, self.root);
                    assert_eq!(
                        statuses,
                        [
                            Status::Open,
                            Status::Resolved,
                            Status::Reopened,
                            Status::Closed
                        ]
                    );
                }
                Ok(Reply::Notes(vec![]))
            }
            Request::GetNote { project_dir, id: 5 } => {
                assert_eq!(project_dir, self.root);
                Ok(Reply::Note(NoteDetail {
                    id: 5,
                    markdown: "Fix the header".into(),
                    files: self.files.clone(),
                }))
            }
            Request::GetNote { id, .. } => Err(IpcError {
                code: ErrorCode::NotFound,
                message: format!("note {id} was not found"),
            }),
            Request::ResolveNote {
                project_dir,
                id,
                summary,
            } => {
                assert_eq!(project_dir, self.root);
                assert_eq!(id, 5);
                assert_eq!(summary, "Repaired the header alignment.");
                Ok(Reply::Resolved(ResolveResult {
                    id,
                    status: Status::Resolved,
                    after_shot: false,
                    after_skipped: None,
                }))
            }
            Request::Ping => Ok(Reply::Pong),
        }
    }
}

const READ_TIMEOUT: Duration = Duration::from_secs(5);

struct Client {
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
    id: u32,
}

impl Client {
    async fn send(&mut self, message: Value) {
        self.input
            .write_all(format!("{message}\n").as_bytes())
            .await
            .unwrap();
    }

    async fn exchange(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.send(json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params}))
            .await;
        let line = tokio::time::timeout(READ_TIMEOUT, self.output.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], self.id, "{response}");
        response
    }

    async fn call(&mut self, tool: &str, args: Value) -> Value {
        let response = self
            .exchange("tools/call", json!({"name": tool, "arguments": args}))
            .await;
        assert!(response["result"].is_object(), "{response}");
        response["result"].clone()
    }
}

#[tokio::test]
async fn stdio_advertises_four_tools_and_relays_to_app() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let app_home = root.join("app-home");
    let sock = root.join("review.sock");
    let files = NoteFiles {
        dir: root.into(),
        note: root.join("note.md"),
        crop: root.join("crop.png"),
        context: root.join("context.png"),
        viewport: root.join("viewport.png"),
        after: None,
    };
    let crop_png = encode_png(&RgbaImage::new(3, 4));
    std::fs::write(&files.crop, &crop_png).unwrap();
    std::fs::write(
        &files.context,
        encode_png(&RgbaImage::new(MAX_AGENT_EDGE + 1, 4)),
    )
    .unwrap();

    let socket = sock.clone();
    let handler = Arc::new(Project {
        root: root.into(),
        inbox: app_home.join("inbox"),
        files: files.clone(),
    });
    let server = tokio::spawn(async move { serve(&socket, handler).await });
    tokio::time::timeout(Duration::from_secs(3), async {
        while !sock.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_ainotate"))
        .arg("mcp")
        .env("AINOTATE_HOME", app_home)
        .env("AINOTATE_SOCKET", &sock)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut client = Client {
        input: child.stdin.take().unwrap(),
        output: BufReader::new(child.stdout.take().unwrap()).lines(),
        id: 0,
    };
    let init = client
        .exchange(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": { "name": "M1", "version": "1" },
            }),
        )
        .await;
    assert_eq!(init["result"]["instructions"], SERVER_INSTRUCTIONS);
    assert_eq!(init["result"]["serverInfo"]["name"], "ainotate");
    client
        .send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
        .await;
    let listing = client.exchange("tools/list", json!({})).await;
    let tools: BTreeMap<_, _> = listing["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| (tool["name"].as_str().unwrap(), tool))
        .collect();
    assert_eq!(tools.len(), 4);
    for (name, args) in [
        ("start_review", &["project_dir", "url"][..]),
        ("list_notes", &["project_dir", "status"][..]),
        ("get_note", &["id", "project_dir"][..]),
        ("resolve_note", &["id", "project_dir", "summary"][..]),
    ] {
        let tool = tools[name];
        assert!(!tool["description"].as_str().unwrap().is_empty());
        let fields = tool["inputSchema"]["properties"].as_object().unwrap();
        assert_eq!(fields.len(), args.len());
        for arg in args {
            let description = fields[*arg]["description"].as_str().unwrap();
            assert!(!description.is_empty(), "{name}.{arg}");
        }
    }

    let url = "http://localhost:3000";
    let review = client
        .call("start_review", json!({"project_dir": root, "url": url}))
        .await;
    assert_eq!(
        review["content"][0]["text"],
        format!(
            "Review open for {} at {url}. Notes go to {}. Wait until the user says they're done, then call list_notes.",
            root.display(),
            root.join(".ainotate/notes").display(),
        )
    );
    let reused = client
        .call(
            "start_review",
            json!({"project_dir": root, "url": format!("{url}/tab")}),
        )
        .await;
    assert_eq!(
        reused["content"][0]["text"],
        format!("Opened {url}/tab in the existing review.")
    );

    let inbox = client
        .call("list_notes", json!({"project_dir": "~/.ainotate/inbox"}))
        .await;
    assert_eq!(inbox["content"][0]["text"], "[]");
    let notes = client
        .call("list_notes", json!({"project_dir": root, "status": "all"}))
        .await;
    assert_eq!(notes["content"][0]["text"], "[]");

    let note = client
        .call("get_note", json!({"project_dir": root, "id": 5}))
        .await;
    let content = note["content"].as_array().unwrap();
    assert_eq!(content.len(), 3);
    assert!(note.get("structuredContent").is_none());
    assert_eq!(
        content[0]["text"],
        format!(
            "Fix the header\n\nFiles:\n- crop: {}\n- context: {}\n- viewport: {}",
            files.crop.display(),
            files.context.display(),
            files.viewport.display(),
        )
    );
    for image in &content[1..] {
        assert_eq!(image["type"], "image");
        assert_eq!(image["mimeType"], "image/png");
    }
    assert_eq!(
        STANDARD
            .decode(content[1]["data"].as_str().unwrap())
            .unwrap(),
        crop_png
    );
    let context_png = STANDARD
        .decode(content[2]["data"].as_str().unwrap())
        .unwrap();
    let context = image::load_from_memory(&context_png).unwrap();
    assert_eq!(context.width().max(context.height()), MAX_AGENT_EDGE);

    let resolved = client
        .call(
            "resolve_note",
            json!({
                "project_dir": root, "id": 5, "summary": "Repaired the header alignment.",
            }),
        )
        .await;
    assert_eq!(resolved["content"][0]["text"], "Note 5 resolved.");

    for (tool, args, error) in [
        (
            "start_review",
            json!({"project_dir": root, "url": format!("{url}/active")}),
            "A review of /other is already open.",
        ),
        (
            "get_note",
            json!({"project_dir": root, "id": 8}),
            "note 8 was not found",
        ),
        (
            "list_notes",
            json!({"project_dir": root, "status": "pending"}),
            "Unknown note status 'pending'. Use open, resolved, reopened, closed, or all.",
        ),
    ] {
        let result = client.call(tool, args).await;
        assert_eq!(result["isError"], true);
        assert_eq!(result["content"], json!([{"type": "text", "text": error}]));
    }
    std::fs::remove_file(&files.crop).unwrap();
    let missing_image = client
        .call("get_note", json!({"project_dir": root, "id": 5}))
        .await;
    assert_eq!(missing_image["isError"], true);
    assert!(
        missing_image["content"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with(&format!("Could not read {}", files.crop.display()))
    );

    drop(client);
    assert!(
        tokio::time::timeout(READ_TIMEOUT, child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    server.abort();
}
