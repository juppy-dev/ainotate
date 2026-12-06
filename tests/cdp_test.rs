use ainotate::chrome::{
    cdp::{Cdp, CdpError},
    launch::{chrome_args, parse_devtools_active_port},
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{future::Future, path::Path, time::Duration};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::{WebSocketStream, accept_async, tungstenite::Message};

async fn fixture<F, Fut>(run: F) -> String
where
    F: FnOnce(WebSocketStream<TcpStream>) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send,
{
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        run(accept_async(socket).await.unwrap()).await;
    });
    url
}

async fn read(ws: &mut WebSocketStream<TcpStream>) -> Value {
    let message = ws.next().await.unwrap().unwrap();
    serde_json::from_str(message.to_text().unwrap()).unwrap()
}

async fn send(ws: &mut WebSocketStream<TcpStream>, data: Value) {
    ws.send(Message::text(data.to_string())).await.unwrap();
}

#[tokio::test]
async fn call_resolves_amid_event_flood() {
    let url = fixture(|mut ws| async move {
        let req = read(&mut ws).await;
        for i in 0..2000 {
            send(
                &mut ws,
                json!({"method":"Animation.animationStarted","params":{"i":i}}),
            )
            .await;
        }
        send(&mut ws, json!({"id": req["id"], "result": {"ok":true}})).await;
    })
    .await;
    let cdp = Cdp::connect(&url).await.unwrap();
    let mut events = cdp.events();
    let result = cdp.call(None, "Runtime.evaluate", json!({})).await.unwrap();
    assert_eq!(result["ok"], true);
    for i in 0..2000 {
        let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(event.params["i"], i);
    }
}

#[tokio::test]
async fn call_includes_session_id_when_given() {
    let url = fixture(|mut ws| async move {
        let req = read(&mut ws).await;
        assert_eq!(req["sessionId"], "S1");
        send(&mut ws, json!({"id":req["id"],"result":{}})).await;
    })
    .await;
    let cdp = Cdp::connect(&url).await.unwrap();
    cdp.call(Some("S1"), "DOM.enable", json!({})).await.unwrap();
}

#[tokio::test]
async fn call_times_out() {
    let url = fixture(|mut ws| async move {
        read(&mut ws).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
    })
    .await;
    let cdp = Cdp::connect(&url).await.unwrap();
    assert!(matches!(
        cdp.call_with_timeout(None, "DOM.enable", json!({}), Duration::from_millis(200)).await,
        Err(CdpError::Timeout { method }) if method == "DOM.enable"
    ));
}

#[tokio::test]
async fn protocol_error_surfaces() {
    let url = fixture(|mut ws| async move {
        let req = read(&mut ws).await;
        send(
            &mut ws,
            json!({"id":req["id"],"error":{"code":-32000,"message":"x"}}),
        )
        .await;
    })
    .await;
    let cdp = Cdp::connect(&url).await.unwrap();
    assert!(matches!(
        cdp.call(None, "DOM.enable", json!({})).await,
        Err(CdpError::Protocol { code: -32000, message }) if message == "x"
    ));
}

#[test]
fn chrome_args_exact() {
    assert_eq!(
        chrome_args(Path::new("/tmp/isolated profile"), "http://localhost:3210"),
        [
            "--user-data-dir=/tmp/isolated profile",
            "--remote-debugging-port=0",
            "--no-first-run",
            "--no-default-browser-check",
            "http://localhost:3210"
        ]
    );
}

#[test]
fn parse_port_ok_and_garbage() {
    assert_eq!(
        parse_devtools_active_port("49152\n/devtools/browser/abc\n"),
        Some((49152, "/devtools/browser/abc".into()))
    );
    for bad in [
        "",
        "garbage",
        "49152",
        "65537\n/devtools/browser/abc",
        "0\n/devtools/browser/abc",
    ] {
        assert_eq!(parse_devtools_active_port(bad), None);
    }
}
