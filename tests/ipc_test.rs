use ainotate::ipc::{
    ErrorCode, Handler, IpcError, Reply, Request,
    client::{Client, connect_or_launch},
    server::serve,
};
use std::{
    io::ErrorKind,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

struct Ping;

impl Handler for Ping {
    async fn handle(&self, req: Request) -> Result<Reply, IpcError> {
        match req {
            Request::Ping => Ok(Reply::Pong),
            _ => Err(IpcError {
                code: ErrorCode::NotFound,
                message: "Note not found".into(),
            }),
        }
    }
}

fn start(path: PathBuf) -> tokio::task::JoinHandle<std::io::Result<()>> {
    tokio::spawn(async move { serve(&path, Arc::new(Ping)).await })
}

async fn ready(path: &Path) -> Client {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Ok(client) = Client::connect(path).await {
                return client;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap()
}

async fn assert_socket_in_use(path: &Path) {
    let result = tokio::time::timeout(Duration::from_secs(3), serve(path, Arc::new(Ping)))
        .await
        .expect("second server should fail to bind");
    assert_eq!(result.unwrap_err().kind(), ErrorKind::AddrInUse);
}

#[tokio::test]
async fn ping_roundtrips_over_socket() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.sock");
    let server = start(path.clone());
    let mut client = ready(&path).await;
    assert!(matches!(
        client.call(Request::Ping).await.unwrap(),
        Reply::Pong
    ));
    assert!(matches!(
        client.call(Request::Ping).await.unwrap(),
        Reply::Pong
    ));
    server.abort();
}

#[test]
fn error_wire_shape_is_exact() {
    let error = IpcError {
        code: ErrorCode::AlreadyActive,
        message: "x".into(),
    };
    assert_eq!(
        serde_json::to_string(&error).unwrap(),
        r#"{"ok":false,"error":{"code":"already_active","message":"x"}}"#
    );
}

#[tokio::test]
async fn error_roundtrips_without_closing_connection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.sock");
    let server = start(path.clone());
    let mut client = ready(&path).await;
    let error = client
        .call(Request::GetNote {
            project_dir: dir.path().into(),
            id: 42,
        })
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(error.message, "Note not found");
    assert!(matches!(
        client.call(Request::Ping).await.unwrap(),
        Reply::Pong
    ));
    server.abort();
}

#[tokio::test]
async fn second_server_cannot_replace_active_socket() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.sock");
    let server = start(path.clone());
    let mut client = ready(&path).await;
    assert_socket_in_use(&path).await;
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    assert!(matches!(
        client.call(Request::Ping).await.unwrap(),
        Reply::Pong
    ));
    assert!(matches!(
        ready(&path).await.call(Request::Ping).await.unwrap(),
        Reply::Pong
    ));
    server.abort();
}

#[tokio::test]
async fn live_socket_without_reservation_is_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.sock");
    let original = tokio::net::UnixListener::bind(&path).unwrap();
    assert_socket_in_use(&path).await;
    assert!(Client::connect(&path).await.is_ok());
    drop(original);

    let server = start(path.clone());
    assert!(matches!(
        ready(&path).await.call(Request::Ping).await.unwrap(),
        Reply::Pong
    ));
    server.abort();
}

#[tokio::test]
async fn stale_socket_file_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.sock");
    std::fs::write(&path, "stale").unwrap();
    let server = start(path.clone());
    assert!(matches!(
        ready(&path).await.call(Request::Ping).await.unwrap(),
        Reply::Pong
    ));
    server.abort();
}

#[tokio::test]
async fn connect_or_launch_invokes_launch_then_connects() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.sock");
    let launches = AtomicUsize::new(0);
    let mut client = connect_or_launch(&path, || {
        launches.fetch_add(1, Ordering::SeqCst);
        start(path.clone());
        Ok(())
    })
    .await
    .unwrap();
    assert_eq!(launches.load(Ordering::SeqCst), 1);
    assert!(matches!(
        client.call(Request::Ping).await.unwrap(),
        Reply::Pong
    ));
    let mut existing = connect_or_launch(&path, || panic!("running app should be reused"))
        .await
        .unwrap();
    assert!(matches!(
        existing.call(Request::Ping).await.unwrap(),
        Reply::Pong
    ));
}
