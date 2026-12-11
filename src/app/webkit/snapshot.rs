use super::{
    super::{
        freeze::{Frozen, Hit, PageEngine, PageSnapshot},
        on_main,
    },
    LocalPage,
};
use crate::{
    capture::DisplayFrame,
    chrome::{
        after::{self, Scroll},
        context::{WINDOW_METRICS_JS, WindowMetrics},
    },
    geom::Rect,
    imaging,
    review::AfterRequest,
    store::note::{Source, Target},
};
use anyhow::{Context, Result};
use block2::RcBlock;
use objc2::{DefinedClass, MainThreadOnly, rc::Retained, runtime::AnyObject};
use objc2_app_kit::NSImage;
use objc2_foundation::{NSError, NSPoint, NSRect, NSSize, NSString};
use objc2_web_kit::{WKContentWorld, WKSnapshotConfiguration, WKWebView};
use serde::Deserialize;
use std::{
    cell::Cell,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
use tokio::{sync::oneshot, time::timeout};

#[derive(Deserialize)]
pub(in crate::app) struct Element {
    pub node: i64,
    #[serde(flatten)]
    pub target: Target,
    pub source: Option<Source>,
}

#[derive(Deserialize)]
struct Inspection {
    metrics: WindowMetrics,
    hit: Option<Element>,
}

fn evaluate(web: &WKWebView, js: &str, complete: impl FnOnce(Option<String>) + 'static) {
    let callback = Cell::new(Some(complete));
    let block = RcBlock::new(move |value: *mut AnyObject, _: *mut NSError| {
        if let Some(complete) = callback.take() {
            let string = unsafe { value.as_ref() }.and_then(|v| v.downcast_ref::<NSString>());
            complete(string.map(|s| s.to_string()));
        }
    });
    unsafe {
        web.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
            &NSString::from_str(&format!("JSON.stringify({js})")),
            None,
            &WKContentWorld::defaultClientWorld(web.mtm()),
            Some(&block),
        );
    }
}

pub(in crate::app) async fn lookup(capture: u64, query: String) -> Option<Element> {
    let (tx, rx) = oneshot::channel();
    on_main(move |app| {
        let Some(page) = app
            .notes
            .get()
            .and_then(|window| window.page())
            .filter(|page| page.is_current_capture(capture))
        else {
            return;
        };
        let js = format!(
            "globalThis.ainotateCapture?.id === {capture} ? ainotateCapture.{query} : null"
        );
        evaluate(&page.ivars().web, &js, move |value| {
            let _ = tx.send(value);
        });
    });
    let json = timeout(Duration::from_millis(300), rx).await.ok()?.ok()??;
    serde_json::from_str(&json).ok()
}

pub(super) fn freeze(
    page: &LocalPage,
    bounds: Rect,
    cursor: (f64, f64),
    t0: Instant,
) -> (u64, impl Future<Output = Result<Frozen>> + Send + use<>) {
    static NEXT_CAPTURE: AtomicU64 = AtomicU64::new(1);
    let capture = NEXT_CAPTURE.fetch_add(1, Ordering::Relaxed);
    let f = page.ivars();
    f.capture.set(capture);
    let (meta_tx, meta_rx) = oneshot::channel();
    let js = format!(
        "({})(({}), {}, {capture}, {}, {})",
        include_str!("capture.js"),
        include_str!("../../chrome/target_info.js"),
        WINDOW_METRICS_JS,
        cursor.0 - bounds.x,
        cursor.1 - bounds.y
    );
    evaluate(&f.web, &js, move |value| {
        let _ = meta_tx.send(value);
    });

    let (image_tx, image_rx) = oneshot::channel();
    let sender = Cell::new(Some(image_tx));
    let block = RcBlock::new(move |image: *mut NSImage, error: *mut NSError| {
        let Some(tx) = sender.take() else { return };
        let frame = unsafe { image.as_ref() }
            .context("WebKit returned no page image")
            .and_then(|image| DisplayFrame::from_snapshot(image, bounds));
        let _ = tx.send(match unsafe { error.as_ref() } {
            Some(e) => Err(anyhow::anyhow!("{}", e.localizedDescription())),
            None => frame,
        });
    });
    unsafe {
        let config = WKSnapshotConfiguration::new(page.mtm());
        config.setAfterScreenUpdates(false);
        f.web
            .takeSnapshotWithConfiguration_completionHandler(Some(&config), &block);
    }
    (capture, async move {
        let (image, metadata) = tokio::join!(
            timeout(Duration::from_secs(2), image_rx),
            timeout(Duration::from_millis(200), meta_rx),
        );
        let reply = image.context("WebKit timed out capturing the page")?;
        let frame = reply.context("The WebKit snapshot was cancelled")??;
        let page = metadata
            .ok()
            .and_then(Result::ok)
            .flatten()
            .and_then(|json| serde_json::from_str::<Inspection>(&json).ok())
            .and_then(|Inspection { mut metrics, hit }| {
                // JavaScript reports the outer window. The frozen pixels start at the embedded view.
                metrics.screen_x = bounds.x;
                metrics.screen_y = bounds.y;
                metrics.outer_w = metrics.inner_w;
                metrics.outer_h = metrics.inner_h;
                if !metrics.viewport_rect_screen().approx_eq(&bounds, 1.)
                    || !metrics.matches_display_scale(frame.scale)
                {
                    return None;
                }
                let keydown = hit.map(|h| Hit {
                    screen: metrics.viewport_to_screen(h.target.bbox),
                    node: h.node,
                    target: h.target,
                    source: h.source,
                });
                Some(PageSnapshot {
                    engine: PageEngine::WebKit { capture },
                    metrics,
                    keydown,
                })
            });
        Ok(Frozen {
            frame,
            page,
            window: None,
            t0,
        })
    })
}

type AfterReply = oneshot::Sender<Result<Vec<u8>, String>>;

/// Captures a resolved note's selection from the review window's page.
pub(in crate::app) async fn after_image(request: AfterRequest) -> Result<Vec<u8>, String> {
    let (tx, rx) = oneshot::channel();
    on_main(
        move |app| match app.notes.get().and_then(|window| window.page()) {
            Some(page) => page.capture_after(&request, tx),
            None => {
                let _ = tx.send(Err("The review window is closed.".into()));
            }
        },
    );
    timeout(Duration::from_millis(7500), rx)
        .await
        .map_err(|_| "The page took too long to capture.".to_string())?
        .map_err(|_| "The review window closed.".to_string())?
}

impl LocalPage {
    fn capture_after(&self, request: &AfterRequest, reply: AfterReply) {
        let web = self.ivars().web.clone();
        let current = unsafe { web.URL() }
            .and_then(|url| url.absoluteString())
            .map(|url| url.to_string());
        if web.isHidden() || !current.is_some_and(|url| after::same_page(&url, &request.url)) {
            let _ = reply.send(Err(
                "The note’s page isn’t open in the review window.".into()
            ));
            return;
        }
        let body = NSString::from_str(&format!(
            "return JSON.stringify(await {});",
            after::script(request, true)
        ));
        let reply = Cell::new(Some(reply));
        let page = web.clone();
        let block = RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
            let Some(reply) = reply.take() else { return };
            let json = unsafe { value.as_ref() }
                .and_then(|v| v.downcast_ref::<NSString>())
                .map(|s| s.to_string());
            let located = match (json, unsafe { error.as_ref() }) {
                (_, Some(error)) => Err(error.localizedDescription().to_string()),
                (Some(json), None) => serde_json::from_str(&json)
                    .map_err(|_| "The page returned an unreadable position.".to_string())
                    .and_then(after::parse),
                (None, None) => Err("The page didn’t report the element’s position.".into()),
            };
            match located.and_then(|l| Ok((after::visible_clip(&l)?, l.restore))) {
                Ok((clip, restore)) => snapshot_after(&page, clip, restore, reply),
                Err(error) => {
                    let _ = reply.send(Err(error));
                }
            }
        });
        unsafe {
            web.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                &body,
                None,
                None,
                &WKContentWorld::defaultClientWorld(web.mtm()),
                Some(&block),
            );
        }
    }
}

fn snapshot_after(
    web: &Retained<WKWebView>,
    clip: Rect,
    restore: Option<Scroll>,
    reply: AfterReply,
) {
    let reply = Cell::new(Some(reply));
    let page = web.clone();
    let block = RcBlock::new(move |image: *mut NSImage, error: *mut NSError| {
        let Some(reply) = reply.take() else { return };
        // Put the reviewer's scroll position back once the pixels are taken.
        if let Some(Scroll { x, y }) = restore {
            evaluate(&page, &format!("scrollTo({x}, {y})"), |_| {});
        }
        let bounds = Rect {
            x: 0.,
            y: 0.,
            ..clip
        };
        let result = match (unsafe { image.as_ref() }, unsafe { error.as_ref() }) {
            (_, Some(error)) => Err(error.localizedDescription().to_string()),
            (Some(image), None) => DisplayFrame::from_snapshot(image, bounds)
                .and_then(|frame| frame.try_rgba())
                .map(|rgba| imaging::encode_png(&rgba))
                .map_err(|error| error.to_string()),
            (None, None) => Err("WebKit returned no page image.".into()),
        };
        let _ = reply.send(result);
    });
    unsafe {
        let config = WKSnapshotConfiguration::new(web.mtm());
        config.setRect(NSRect::new(
            NSPoint::new(clip.x, clip.y),
            NSSize::new(clip.width, clip.height),
        ));
        config.setAfterScreenUpdates(true);
        web.takeSnapshotWithConfiguration_completionHandler(Some(&config), &block);
    }
}
