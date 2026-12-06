use std::{io, path::Path, process::Command, time::Duration};

use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    net::{
        UnixStream,
        unix::{OwnedReadHalf, OwnedWriteHalf},
    },
    time::{sleep, timeout},
};

use super::{IpcError, Reply, Request, Success, WireReply};

pub struct Client {
    reader: Lines<BufReader<OwnedReadHalf>>,
    writer: OwnedWriteHalf,
}

impl Client {
    pub async fn connect(path: &Path) -> io::Result<Self> {
        let (reader, writer) = UnixStream::connect(path).await?.into_split();
        Ok(Self {
            reader: BufReader::new(reader).lines(),
            writer,
        })
    }

    pub async fn call(&mut self, request: Request) -> Result<Reply, IpcError> {
        let mut request = serde_json::to_vec(&request).map_err(IpcError::internal)?;
        request.push(b'\n');
        self.writer
            .write_all(&request)
            .await
            .map_err(IpcError::internal)?;
        let line = self
            .reader
            .next_line()
            .await
            .map_err(IpcError::internal)?
            .ok_or_else(|| IpcError::internal("IPC connection closed before replying"))?;
        match serde_json::from_str(&line).map_err(IpcError::internal)? {
            WireReply::Success(Success { ok: true, data }) => Ok(data),
            WireReply::Success(_) => Err(IpcError::internal("invalid IPC success reply")),
            WireReply::Failure(error) => Err(error),
        }
    }
}

pub async fn connect_or_launch(
    path: &Path,
    launch: impl FnOnce() -> io::Result<()>,
) -> io::Result<Client> {
    match Client::connect(path).await {
        Err(error) if app_unavailable(&error) => launch()?,
        result => return result,
    }
    timeout(Duration::from_secs(5), async {
        loop {
            match Client::connect(path).await {
                Err(error) if app_unavailable(&error) => sleep(Duration::from_millis(100)).await,
                result => return result,
            }
        }
    })
    .await
    .map_err(|_| {
        io::Error::new(
            io::ErrorKind::TimedOut,
            format!("Timed out waiting for IPC socket: {}", path.display()),
        )
    })?
}

pub fn launch_app_bundle() -> io::Result<()> {
    let executable = std::env::current_exe()?.canonicalize()?;
    let bundle = executable
        .ancestors()
        .nth(3)
        .filter(|path| path.extension().is_some_and(|extension| extension == "app"))
        .filter(|_| executable.ends_with("Contents/MacOS/ainotate"))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "ainotate executable is outside an app bundle",
            )
        })?;
    let status = Command::new("open")
        .args(["-g", "-a"])
        .arg(bundle)
        .status()?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "Could not launch {}: {status}",
            bundle.display()
        )));
    }
    Ok(())
}

fn app_unavailable(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
    )
}
