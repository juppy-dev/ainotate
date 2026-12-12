//! Finds a resolved note's element again so the fixed page can be captured at the same spot.

use super::launch::ReviewChrome;
use crate::{geom::Rect, review::AfterRequest};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

const AFTER_TARGET_JS: &str = include_str!("after_target.js");

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct Scroll {
    pub x: f64,
    pub y: f64,
}

/// The selection to capture, in viewport CSS pixels, plus the scroll to restore afterwards.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Located {
    pub url: String,
    pub clip: Rect,
    pub scroll_x: f64,
    pub scroll_y: f64,
    pub inner_w: f64,
    pub inner_h: f64,
    pub restore: Option<Scroll>,
}

/// Builds the page script. `reveal` scrolls the selection into view for engines that capture
/// only the visible viewport.
pub fn script(request: &AfterRequest, reveal: bool) -> String {
    let args = json!({
        "selector": request.selector,
        "source_file": request.source_file,
        "source_loc": request.source_loc,
        "target_box": request.target_box,
        "crop": request.crop,
        "reveal": reveal,
    });
    format!("({AFTER_TARGET_JS})({args})")
}

pub fn parse(value: Value) -> Result<Located, String> {
    if let Some(error) = value.get("error").and_then(Value::as_str) {
        return Err(error.into());
    }
    serde_json::from_value(value)
        .map_err(|_| "The page didn’t report the element’s position.".into())
}

/// Compares page addresses without their fragments, which in-page navigation changes freely.
pub fn same_page(a: &str, b: &str) -> bool {
    let page = |url: &str| {
        url.split('#')
            .next()
            .unwrap_or_default()
            .trim_end_matches('/')
            .to_owned()
    };
    page(a) == page(b)
}

/// Limits the selection to the visible viewport, or fails when none of it is visible.
///
/// WebKit snaps snapshot rects to whole points, so the clip is rounded outward first. Otherwise
/// a fractional height yields an image one pixel shorter than the requested rect.
pub fn visible_clip(located: &Located) -> Result<Rect, String> {
    let Rect {
        x,
        y,
        width,
        height,
    } = located.clip;
    let left = x.floor().max(0.);
    let top = y.floor().max(0.);
    let right = (x + width).ceil().min(located.inner_w.floor());
    let bottom = (y + height).ceil().min(located.inner_h.floor());
    if right - left < 1. || bottom - top < 1. {
        return Err("The selection is outside the page.".into());
    }
    Ok(Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

pub async fn capture(chrome: &ReviewChrome, request: &AfterRequest) -> Result<Vec<u8>, String> {
    let cdp = &chrome.cdp;
    let mut page = None;
    for session in chrome.page_sessions() {
        let href = cdp
            .call(
                Some(&session),
                "Runtime.evaluate",
                json!({"expression": "location.href", "returnByValue": true}),
            )
            .await;
        if href.is_ok_and(|v| {
            v["result"]["value"]
                .as_str()
                .is_some_and(|u| same_page(u, &request.url))
        }) {
            page = Some(session);
            break;
        }
    }
    let session = page.ok_or("The note’s page isn’t open in review Chrome.")?;
    let located = cdp
        .call_with_timeout(
            Some(&session),
            "Runtime.evaluate",
            json!({"expression": script(request, false), "awaitPromise": true, "returnByValue": true}),
            Duration::from_secs(7),
        )
        .await
        .map_err(|error| error.to_string())?;
    let located = parse(located["result"]["value"].clone())?;
    let clip = located.clip;
    if clip.width < 1. || clip.height < 1. {
        return Err("The selection is empty.".into());
    }
    // Page coordinates let Chrome capture a selection scrolled out of view.
    let shot = cdp
        .call_with_timeout(
            Some(&session),
            "Page.captureScreenshot",
            json!({
                "format": "png",
                "captureBeyondViewport": true,
                "clip": {
                    "x": (clip.x + located.scroll_x).max(0.),
                    "y": (clip.y + located.scroll_y).max(0.),
                    "width": clip.width,
                    "height": clip.height,
                    "scale": 1,
                },
            }),
            Duration::from_secs(5),
        )
        .await
        .map_err(|error| error.to_string())?;
    let data = shot["data"].as_str().ok_or("Chrome returned no image.")?;
    STANDARD
        .decode(data)
        .map_err(|_| "Chrome returned an unreadable image.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn located(clip: Rect) -> Located {
        Located {
            url: "http://localhost:4321/".into(),
            clip,
            scroll_x: 0.,
            scroll_y: 0.,
            inner_w: 800.,
            inner_h: 600.,
            restore: None,
        }
    }

    #[test]
    fn pages_match_without_fragments_or_trailing_slashes() {
        assert!(same_page(
            "http://localhost:4321/about#team",
            "http://localhost:4321/about/"
        ));
        assert!(!same_page(
            "http://localhost:4321/about",
            "http://localhost:4321/blog"
        ));
    }

    #[test]
    fn page_errors_and_positions_are_parsed() {
        assert_eq!(
            parse(json!({"error": "The element is no longer on the page."})),
            Err("The element is no longer on the page.".into())
        );
        let value = json!({
            "url": "http://localhost:4321/", "clip": {"x": 1, "y": 2, "width": 3, "height": 4},
            "scroll_x": 0, "scroll_y": 10, "inner_w": 800, "inner_h": 600, "restore": {"x": 0, "y": 0}
        });
        let found = parse(value).unwrap();
        assert_eq!(
            found.clip,
            Rect {
                x: 1.,
                y: 2.,
                width: 3.,
                height: 4.
            }
        );
        assert_eq!(found.restore, Some(Scroll { x: 0., y: 0. }));
    }

    #[test]
    fn visible_clip_is_limited_to_the_viewport() {
        let partly = located(Rect {
            x: -10.,
            y: 590.,
            width: 50.,
            height: 30.,
        });
        assert_eq!(
            visible_clip(&partly),
            Ok(Rect {
                x: 0.,
                y: 590.,
                width: 40.,
                height: 10.
            })
        );
        let fractional = located(Rect {
            x: 56.3,
            y: 100.5,
            width: 560.,
            height: 58.875,
        });
        assert_eq!(
            visible_clip(&fractional),
            Ok(Rect {
                x: 56.,
                y: 100.,
                width: 561.,
                height: 60.
            })
        );
        let outside = located(Rect {
            x: 900.,
            y: 10.,
            width: 50.,
            height: 30.,
        });
        assert!(visible_clip(&outside).is_err());
    }

    #[test]
    fn script_passes_the_saved_element_to_the_page() {
        let request = AfterRequest {
            url: "http://localhost:4321/".into(),
            selector: "#cta".into(),
            target_box: Rect {
                x: 30.,
                y: 40.,
                width: 100.,
                height: 30.,
            },
            crop: Rect {
                x: 10.,
                y: 20.,
                width: 200.,
                height: 80.,
            },
            source_file: Some("/p/src/Hero.astro".into()),
            source_loc: Some("42:5".into()),
        };
        let js = script(&request, true);
        for field in [
            r##""selector":"#cta""##,
            r#""source_file":"/p/src/Hero.astro""#,
            r#""source_loc":"42:5""#,
            r#""reveal":true"#,
        ] {
            assert!(js.contains(field), "{field}");
        }
        assert!(js.starts_with("(async ({ selector"));
    }
}
