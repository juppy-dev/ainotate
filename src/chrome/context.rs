use super::cdp::{Cdp, CdpError};
use crate::{
    geom::Rect,
    store::note::{Source, Target, Viewport},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

#[derive(Clone, Debug, Deserialize)]
pub struct WindowMetrics {
    pub screen_x: f64,
    pub screen_y: f64,
    pub outer_w: f64,
    pub outer_h: f64,
    pub inner_w: f64,
    pub inner_h: f64,
    pub dpr: f64,
    pub scroll_x: f64,
    pub scroll_y: f64,
    pub visible: bool,
    pub color_scheme: String,
    pub reduced_motion: bool,
    pub url: String,
}

impl WindowMetrics {
    pub fn window_rect(&self) -> Rect {
        Rect {
            x: self.screen_x,
            y: self.screen_y,
            width: self.outer_w,
            height: self.outer_h,
        }
    }
    pub fn viewport_origin(&self) -> (f64, f64) {
        (self.screen_x, self.screen_y + self.outer_h - self.inner_h)
    }
    pub fn viewport_rect_screen(&self) -> Rect {
        let (x, y) = self.viewport_origin();
        Rect {
            x,
            y,
            width: self.inner_w,
            height: self.inner_h,
        }
    }
    pub fn screen_to_viewport(&self, p: (f64, f64)) -> Option<(f64, f64)> {
        let bounds = self.viewport_rect_screen();
        bounds
            .contains(p)
            .then_some((p.0 - bounds.x, p.1 - bounds.y))
    }
    pub fn verified_point(&self, cursor: (f64, f64), sample: [f64; 4]) -> Option<(f64, f64)> {
        let point = self.screen_to_viewport(cursor)?;
        let [sx, sy, cx, cy] = sample;
        // Browser pointer coordinates can round to whole CSS pixels on a Retina display.
        let close = |a: f64, b: f64| (a - b).abs() <= 1.;
        (close(cursor.0, sx) && close(cursor.1, sy) && close(point.0, cx) && close(point.1, cy))
            .then_some(point)
    }

    pub fn matches_display_scale(&self, scale: f64) -> bool {
        self.dpr > 0. && (self.dpr - scale).abs() < 0.001
    }

    pub fn viewport_to_screen(&self, rect: Rect) -> Rect {
        let (x, y) = self.viewport_origin();
        Rect {
            x: x + rect.x,
            y: y + rect.y,
            ..rect
        }
    }
    pub fn viewport(&self) -> Viewport {
        Viewport {
            width: self.inner_w as u32,
            height: self.inner_h as u32,
            dpr: self.dpr,
            scroll_x: self.scroll_x,
            scroll_y: self.scroll_y,
        }
    }
}

pub fn page_for_window(pages: &[(String, WindowMetrics)], frame: Rect) -> Option<String> {
    let mut matches = pages.iter().filter(|(_, m)| {
        m.visible && !m.url.starts_with("devtools://") && m.window_rect().approx_eq(&frame, 2.)
    });
    let (session, _) = matches.next()?;
    // Two visible Chrome windows can share exactly the same bounds.
    matches.next().is_none().then(|| session.clone())
}

fn invalid(message: &str) -> CdpError {
    CdpError::Protocol {
        code: -32000,
        message: message.into(),
    }
}

const POINTER_WORLD: &str = "ainotate viewport verification";

pub(super) async fn observe_pointer(cdp: &Cdp, session: &str) -> Result<(), CdpError> {
    cdp.call(
        Some(session),
        "Page.addScriptToEvaluateOnNewDocument",
        json!({
            "source": include_str!("pointer_sample.js"),
            "worldName": POINTER_WORLD,
            "runImmediately": true
        }),
    )
    .await?;
    Ok(())
}

pub(crate) async fn pointer_sample(cdp: &Cdp, session: &str) -> Option<[f64; 4]> {
    let frame = cdp
        .call(Some(session), "Page.getFrameTree", json!({}))
        .await
        .ok()?;
    let frame_id = frame["frameTree"]["frame"]["id"].as_str()?;
    let world = cdp
        .call(
            Some(session),
            "Page.createIsolatedWorld",
            json!({
                "frameId": frame_id, "worldName": POINTER_WORLD
            }),
        )
        .await
        .ok()?;
    let sample = cdp
        .call(
            Some(session),
            "Runtime.evaluate",
            json!({
                "contextId": world["executionContextId"].as_u64()?,
                "expression": "visualViewport?.scale === 1 ? window.ainotatePointer : null",
                "returnByValue": true
            }),
        )
        .await
        .ok()?;
    serde_json::from_value(sample["result"]["value"].clone()).ok()
}

pub(crate) const WINDOW_METRICS_JS: &str = r#"({
        screen_x:screenX, screen_y:screenY, outer_w:outerWidth, outer_h:outerHeight,
        inner_w:innerWidth, inner_h:innerHeight, dpr:devicePixelRatio, scroll_x:scrollX, scroll_y:scrollY,
        visible:document.visibilityState === 'visible', url:location.href,
        color_scheme:matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light',
        reduced_motion:matchMedia('(prefers-reduced-motion: reduce)').matches
    })"#;

pub async fn metrics(cdp: &Cdp, session: &str) -> Result<WindowMetrics, CdpError> {
    let result = cdp
        .call(
            Some(session),
            "Runtime.evaluate",
            json!({"expression":WINDOW_METRICS_JS,"returnByValue":true}),
        )
        .await?;
    serde_json::from_value(result["result"]["value"].clone())
        .map_err(|_| invalid("The page did not return window metrics"))
}

pub async fn node_at(cdp: &Cdp, session: &str, point: (f64, f64)) -> Result<Option<i64>, CdpError> {
    let response = cdp
        .call(
            Some(session),
            "DOM.getNodeForLocation",
            json!({
                "x":point.0.floor() as i64, "y":point.1.floor() as i64
            }),
        )
        .await;
    match response {
        Ok(result) => Ok(result["backendNodeId"].as_i64()),
        Err(CdpError::Protocol { code: -32000, .. }) => Ok(None),
        Err(error) => Err(error),
    }
}

pub async fn node_rect(cdp: &Cdp, session: &str, id: i64) -> Result<Rect, CdpError> {
    let model = cdp
        .call(
            Some(session),
            "DOM.getBoxModel",
            json!({"backendNodeId":id}),
        )
        .await?;
    let quad: [f64; 8] = serde_json::from_value(model["model"]["border"].clone())
        .map_err(|_| invalid("The element has no border box"))?;
    let (mut l, mut t, mut r, mut b) = (quad[0], quad[1], quad[0], quad[1]);
    for pair in quad.as_chunks::<2>().0 {
        l = l.min(pair[0]);
        r = r.max(pair[0]);
        t = t.min(pair[1]);
        b = b.max(pair[1]);
    }
    Ok(Rect {
        x: l,
        y: t,
        width: r - l,
        height: b - t,
    })
}

async fn element_call(
    cdp: &Cdp,
    session: &str,
    id: i64,
    function: &str,
    by_value: bool,
) -> Result<Value, CdpError> {
    let object = cdp
        .call(
            Some(session),
            "DOM.resolveNode",
            json!({"backendNodeId":id}),
        )
        .await?;
    let object_id = object["object"]["objectId"]
        .as_str()
        .ok_or_else(|| invalid("The element is no longer on the page"))?;
    let result = cdp
        .call(
            Some(session),
            "Runtime.callFunctionOn",
            json!({
                "objectId":object_id,"functionDeclaration":function,"returnByValue":by_value
            }),
        )
        .await;
    let _ = cdp
        .call(
            Some(session),
            "Runtime.releaseObject",
            json!({"objectId":object_id}),
        )
        .await;
    let result = result?;
    if result.get("exceptionDetails").is_some() {
        return Err(invalid("Could not inspect the selected element"));
    }
    Ok(result["result"].clone())
}

pub async fn parent_element(cdp: &Cdp, session: &str, id: i64) -> Result<Option<i64>, CdpError> {
    let parent = element_call(cdp,session,id,"function(){const parent=this.parentElement; return parent && parent !== document.documentElement ? parent : null;}",false).await?;
    let Some(object_id) = parent["objectId"].as_str() else {
        return Ok(None);
    };
    let node = cdp
        .call(
            Some(session),
            "DOM.describeNode",
            json!({"objectId":object_id}),
        )
        .await;
    let _ = cdp
        .call(
            Some(session),
            "Runtime.releaseObject",
            json!({"objectId":object_id}),
        )
        .await;
    Ok(node?["node"]["backendNodeId"].as_i64())
}

pub async fn target_info(
    cdp: &Cdp,
    session: &str,
    id: i64,
) -> Result<(Target, Option<Source>), CdpError> {
    #[derive(Deserialize)]
    struct Details {
        #[serde(flatten)]
        target: Target,
        source: Option<Source>,
    }
    let result = element_call(cdp, session, id, include_str!("target_info.js"), true).await?;
    let details: Details = serde_json::from_value(result["value"].clone())
        .map_err(|_| invalid("The page did not return element details"))?;
    Ok((details.target, details.source))
}

pub fn relativize_source(mut source: Source, root: &Path) -> Source {
    let path = Path::new(&source.file);
    if let Ok(relative) = path.strip_prefix(root)
        && !relative
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        source.file = relative.to_string_lossy().into_owned();
    }
    source
}
