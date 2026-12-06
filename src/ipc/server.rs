use std::{
    fs::{self, DirBuilder, File, OpenOptions, TryLockError},
    io,
    os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    sync::Arc,
};

use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    task::JoinSet,
};

use super::{ErrorCode, Handler, IpcError, Request, Success};

pub async fn serve<H: Handler>(path: &Path, handler: Arc<H>) -> io::Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
    }
    let reservation = Arc::new(reserve(path)?);
    let listener = match UnixListener::bind(path) {
        Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
            remove_stale_socket(path).await?;
            UnixListener::bind(path)?
        }
        result => result?,
    };
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    let owner = path.metadata()?.uid();

    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            connection = listener.accept() => {
                let (stream, _) = connection?;
                if !stream.peer_cred().is_ok_and(|peer| peer.uid() == owner) {
                    continue;
                }
                let handler = Arc::clone(&handler);
                let reservation = Arc::clone(&reservation);
                connections.spawn(async move {
                    // Keep the reservation until a cancelled connection has stopped handling requests.
                    let _reservation = reservation;
                    let _ = handle_connection(stream, handler.as_ref()).await;
                });
            }
            _ = connections.join_next(), if !connections.is_empty() => {}
        }
    }
}

fn reserve(path: &Path) -> io::Result<File> {
    // The lock keeps its inode when a restart replaces the socket.
    let mut lock_path = path.as_os_str().to_os_string();
    lock_path.push(".lock");
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(lock_path)?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(TryLockError::WouldBlock) => Err(socket_in_use(path)),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

async fn remove_stale_socket(path: &Path) -> io::Result<()> {
    let metadata = path.symlink_metadata()?;
    if metadata.file_type().is_socket() {
        match UnixStream::connect(path).await {
            Ok(_) => return Err(socket_in_use(path)),
            Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => {}
            Err(error) => return Err(error),
        }
    } else if !metadata.is_file() {
        return Err(socket_in_use(path));
    }
    let current = path.symlink_metadata()?;
    if current.dev() != metadata.dev() || current.ino() != metadata.ino() {
        return Err(socket_in_use(path));
    }
    fs::remove_file(path)
}

fn socket_in_use(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::AddrInUse,
        format!("IPC socket path is in use: {}", path.display()),
    )
}

async fn handle_connection<H: Handler>(mut stream: UnixStream, handler: &H) -> io::Result<()> {
    let (reader, mut writer) = stream.split();
    let mut lines = BufReader::new(reader).lines();
    while let Some(line) = lines.next_line().await? {
        let result = match serde_json::from_str::<Request>(&line) {
            Ok(request) => handler.handle(request).await,
            Err(error) => Err(IpcError {
                code: ErrorCode::InvalidState,
                message: format!("Invalid IPC request: {error}"),
            }),
        };
        let mut response = match result {
            Ok(data) => serde_json::to_vec(&Success { ok: true, data }),
            Err(error) => serde_json::to_vec(&error),
        }?;
        response.push(b'\n');
        writer.write_all(&response).await?;
    }
    Ok(())
}
