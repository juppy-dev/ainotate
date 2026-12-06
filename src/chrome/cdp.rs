use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use thiserror::Error;
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{Message, http::Uri},
};

#[derive(Clone, Debug)]
pub struct CdpEvent {
    pub session_id: Option<String>,
    pub method: String,
    pub params: Value,
}

#[derive(Debug, Error)]
pub enum CdpError {
    #[error("Chrome timed out while handling {method}")]
    Timeout { method: String },
    #[error("Chrome returned {code}: {message}")]
    Protocol { code: i64, message: String },
    #[error("The review Chrome connection is closed")]
    Closed,
}

type Response = Result<Value, CdpError>;

struct Connection {
    pending: Mutex<HashMap<u64, oneshot::Sender<Response>>>,
    events: broadcast::Sender<CdpEvent>,
    targets: Mutex<Option<mpsc::UnboundedSender<CdpEvent>>>,
    closed: watch::Sender<bool>,
}

impl Connection {
    fn close(&self) {
        self.closed.send_replace(true);
        self.pending.lock().unwrap().clear();
        self.targets.lock().unwrap().take();
    }

    fn receive(&self, message: Value) {
        if let Some(id) = message["id"].as_u64() {
            if let Some(tx) = self.pending.lock().unwrap().remove(&id) {
                let result = if let Some(error) = message.get("error") {
                    Err(CdpError::Protocol {
                        code: error["code"].as_i64().unwrap_or(-1),
                        message: error["message"]
                            .as_str()
                            .unwrap_or("Unknown Chrome error")
                            .into(),
                    })
                } else {
                    Ok(message["result"].clone())
                };
                let _ = tx.send(result);
            }
        } else if let Some(method) = message["method"].as_str() {
            let event = CdpEvent {
                session_id: message["sessionId"].as_str().map(str::to_owned),
                method: method.into(),
                params: message["params"].clone(),
            };
            if matches!(
                method,
                "Target.attachedToTarget" | "Target.detachedFromTarget"
            ) && let Some(targets) = self.targets.lock().unwrap().as_ref()
            {
                let _ = targets.send(event.clone());
            }
            let _ = self.events.send(event);
        }
    }
}

struct PendingCall<'a> {
    connection: &'a Connection,
    id: u64,
}

impl Drop for PendingCall<'_> {
    fn drop(&mut self) {
        // A framing request can be cancelled before Chrome replies.
        self.connection.pending.lock().unwrap().remove(&self.id);
    }
}

pub struct Cdp {
    connection: Arc<Connection>,
    writer: mpsc::UnboundedSender<Message>,
    next_id: AtomicU64,
}

impl Cdp {
    pub async fn connect(ws_url: &str) -> Result<Arc<Self>, CdpError> {
        let uri: Uri = ws_url.parse().map_err(|_| CdpError::Closed)?;
        if uri.scheme_str() != Some("ws")
            || !matches!(uri.host(), Some("127.0.0.1" | "localhost" | "[::1]"))
        {
            return Err(CdpError::Closed);
        }
        let (ws, _) = tokio::time::timeout(Duration::from_secs(2), connect_async(ws_url))
            .await
            .map_err(|_| CdpError::Timeout {
                method: "connect".into(),
            })?
            .map_err(|_| CdpError::Closed)?;
        let (mut sink, mut source) = ws.split();
        let (writer, mut outgoing) = mpsc::unbounded_channel();
        let (closed, mut read_stop) = watch::channel(false);
        let mut write_stop = read_stop.clone();
        let connection = Arc::new(Connection {
            pending: Mutex::new(HashMap::new()),
            events: broadcast::channel(4096).0,
            targets: Mutex::new(None),
            closed,
        });
        let reader_state = connection.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = read_stop.changed() => break,
                    message = source.next() => match message {
                        Some(Ok(Message::Text(line))) => {
                            if let Ok(value) = serde_json::from_str(&line) { reader_state.receive(value); }
                        }
                        None | Some(Err(_) | Ok(Message::Close(_))) => break,
                        _ => {}
                    }
                }
            }
            reader_state.close();
        });
        let writer_state = connection.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = write_stop.changed() => break,
                    message = outgoing.recv() => {
                        let Some(message) = message else { break };
                        if sink.send(message).await.is_err() { break; }
                    }
                }
            }
            writer_state.close();
        });
        Ok(Arc::new(Self {
            connection,
            writer,
            next_id: AtomicU64::new(1),
        }))
    }

    pub(super) fn target_events(&self) -> mpsc::UnboundedReceiver<CdpEvent> {
        // A lost attach notification would leave the new tab waiting for its debugger forever.
        let (sender, receiver) = mpsc::unbounded_channel();
        *self.connection.targets.lock().unwrap() = Some(sender);
        receiver
    }

    pub fn events(&self) -> broadcast::Receiver<CdpEvent> {
        self.connection.events.subscribe()
    }
    pub fn is_closed(&self) -> bool {
        *self.connection.closed.borrow()
    }
    pub fn subscribe_closed(&self) -> watch::Receiver<bool> {
        self.connection.closed.subscribe()
    }

    pub async fn call(&self, session: Option<&str>, method: &str, params: Value) -> Response {
        self.call_with_timeout(session, method, params, Duration::from_secs(5))
            .await
    }

    pub async fn call_with_timeout(
        &self,
        session: Option<&str>,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Response {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = self.connection.pending.lock().unwrap();
            if self.is_closed() {
                return Err(CdpError::Closed);
            }
            pending.insert(id, tx);
        }
        let _pending = PendingCall {
            connection: &self.connection,
            id,
        };
        let mut request = json!({"id": id, "method": method, "params": params});
        if let Some(session) = session {
            request["sessionId"] = session.into();
        }
        self.writer
            .send(Message::text(request.to_string()))
            .map_err(|_| CdpError::Closed)?;
        tokio::time::timeout(timeout, rx)
            .await
            .map_err(|_| CdpError::Timeout {
                method: method.into(),
            })?
            .map_err(|_| CdpError::Closed)?
    }
}

impl Drop for Cdp {
    fn drop(&mut self) {
        self.connection.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_notifications_survive_unread_page_events() {
        let (targets, mut inbox) = mpsc::unbounded_channel();
        let connection = Connection {
            pending: Mutex::new(HashMap::new()),
            events: broadcast::channel(4).0,
            targets: Mutex::new(Some(targets)),
            closed: watch::channel(false).0,
        };
        connection
            .receive(json!({"method":"Target.attachedToTarget","params":{"sessionId":"page"}}));
        for _ in 0..100 {
            connection.receive(json!({"method":"Page.frameResized","params":{}}));
        }
        connection
            .receive(json!({"method":"Target.detachedFromTarget","params":{"sessionId":"page"}}));
        assert_eq!(inbox.try_recv().unwrap().method, "Target.attachedToTarget");
        assert_eq!(
            inbox.try_recv().unwrap().method,
            "Target.detachedFromTarget"
        );
        assert!(inbox.try_recv().is_err());
    }
}
