use crate::{
    capture::{Capturer, DisplayFrame, WindowAtPoint},
    chrome::{
        context::{self, WindowMetrics},
        launch::ReviewChrome,
    },
    geom::Rect,
    imaging::{self, PixelRect},
    store::{
        NewNote, NoteMeta,
        note::{Kind, Source, Target},
    },
};
use anyhow::Result;
use futures_util::future::join_all;
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Hit {
    pub node: i64,
    pub target: Target,
    pub source: Option<Source>,
    pub screen: Rect,
}

pub(super) enum PageEngine {
    Chrome {
        chrome: Arc<ReviewChrome>,
        session: String,
    },
    WebKit {
        capture: u64,
    },
}

pub struct PageSnapshot {
    pub(super) engine: PageEngine,
    pub metrics: WindowMetrics,
    pub keydown: Option<Hit>,
}

impl PageSnapshot {
    fn hit(&self, node: i64, mut target: Target, source: Option<Source>) -> Hit {
        if let Some(hit) = self.keydown.as_ref().filter(|hit| hit.node == node) {
            return hit.clone();
        }
        target.hover = false;
        let screen = self.metrics.viewport_to_screen(target.bbox);
        Hit {
            node,
            target,
            source,
            screen,
        }
    }
    pub async fn hit_at(&self, p: (f64, f64)) -> Option<Hit> {
        let point = self.metrics.screen_to_viewport(p)?;
        Some(match &self.engine {
            PageEngine::Chrome { chrome, session } => {
                let node = context::node_at(&chrome.cdp, session, point).await.ok()??;
                if let Some(hit) = self.keydown.as_ref().filter(|h| h.node == node) {
                    return Some(hit.clone());
                }
                let (target, source) = context::target_info(&chrome.cdp, session, node)
                    .await
                    .ok()?;
                self.hit(node, target, source)
            }
            PageEngine::WebKit { capture } => {
                let hit = super::webkit::lookup(*capture, format!("at({}, {})", point.0, point.1))
                    .await?;
                self.hit(hit.node, hit.target, hit.source)
            }
        })
    }

    pub async fn parent(&self, node: i64) -> Option<Hit> {
        match &self.engine {
            PageEngine::Chrome { chrome, session } => {
                let parent = context::parent_element(&chrome.cdp, session, node)
                    .await
                    .ok()??;
                let (target, source) = context::target_info(&chrome.cdp, session, parent)
                    .await
                    .ok()?;
                Some(self.hit(parent, target, source))
            }
            PageEngine::WebKit { capture } => {
                let hit = super::webkit::lookup(*capture, format!("parent({node})")).await?;
                Some(self.hit(hit.node, hit.target, hit.source))
            }
        }
    }
}

pub struct Frozen {
    pub frame: DisplayFrame,
    pub page: Option<PageSnapshot>,
    pub window: Option<WindowAtPoint>,
    pub t0: Instant,
}

pub async fn freeze(
    capture: Arc<Capturer>,
    chrome: Option<Arc<ReviewChrome>>,
    review_window: Option<u32>,
    cursor: (f64, f64),
    t0: Instant,
) -> Result<Frozen> {
    let screen = capture.clone();
    let frame = tokio::task::spawn_blocking(move || {
        screen.display_with_review_window(cursor, review_window)
    });
    let deadline = tokio::time::Instant::now() + Duration::from_millis(150);
    let window = tokio::time::timeout_at(
        deadline,
        tokio::task::spawn_blocking(move || capture.window_with_review_at(cursor, review_window)),
    )
    .await
    .ok()
    .and_then(|result| result.ok())
    .flatten();
    let lookup = async {
        let chrome = chrome?;
        let window = window
            .as_ref()
            .filter(|w| w.owner_pid as u32 == chrome.browser_pid)?;
        let sessions = chrome.page_sessions();
        let metrics = join_all(sessions.iter().map(|id| context::metrics(&chrome.cdp, id))).await;
        let pages: Vec<_> = sessions
            .into_iter()
            .zip(metrics)
            .filter_map(|(s, m)| m.ok().map(|m| (s, m)))
            .collect();
        let session = context::page_for_window(&pages, window.frame_pt)?;
        let (_, metrics) = pages.into_iter().find(|(s, _)| s == &session)?;
        let sample = context::pointer_sample(&chrome.cdp, &session).await?;
        let point = metrics.verified_point(cursor, sample)?;
        let mut keydown = None;
        if let Ok(Some(node)) = context::node_at(&chrome.cdp, &session, point).await
            && let Ok((target, source)) = context::target_info(&chrome.cdp, &session, node).await
        {
            let screen = metrics.viewport_to_screen(target.bbox);
            keydown = Some(Hit {
                node,
                target,
                source,
                screen,
            });
        }
        Some(PageSnapshot {
            engine: PageEngine::Chrome { chrome, session },
            metrics,
            keydown,
        })
    };
    let (frame, page) = tokio::join!(frame, tokio::time::timeout_at(deadline, lookup));
    let frame = frame??;
    let page = page
        .ok()
        .flatten()
        .filter(|p| p.metrics.matches_display_scale(frame.scale));
    Ok(Frozen {
        frame,
        window,
        page,
        t0,
    })
}

impl Frozen {
    pub fn viewport_rect(&self) -> Rect {
        self.page
            .as_ref()
            .map(|page| page.metrics.viewport_rect_screen())
            .or_else(|| self.window.as_ref().map(|window| window.frame_pt))
            .unwrap_or(self.frame.bounds_pt)
    }

    pub fn prepare_note(
        &self,
        kind: Kind,
        crop: Rect,
        snapped: Option<&Hit>,
        text: String,
        root: &Path,
    ) -> Result<NewNote> {
        let full = kind == Kind::Screen;
        let viewport = if full {
            self.frame.bounds_pt
        } else {
            self.viewport_rect()
        };
        let viewport_px = self.frame.pixel_rect(viewport);
        let selection = self.frame.pixel_rect(crop);
        let image = self.frame.try_rgba()?;
        anyhow::ensure!(
            selection.w > 0 && selection.h > 0 && viewport_px.w > 0 && viewport_px.h > 0,
            "The selection falls outside the display."
        );
        let left = selection.x.max(viewport_px.x);
        let top = selection.y.max(viewport_px.y);
        let right = (selection.x + selection.w).min(viewport_px.x + viewport_px.w);
        let bottom = (selection.y + selection.h).min(viewport_px.y + viewport_px.h);
        let intersection = (right > left && bottom > top).then(|| PixelRect {
            x: left - viewport_px.x,
            y: top - viewport_px.y,
            w: right - left,
            h: bottom - top,
        });
        // Manual crops can cross the window boundary. Only the selected pixels may extend beyond it.
        let viewport_image = imaging::crop(&image, viewport_px);
        let selected = imaging::crop(&image, selection);
        let images = imaging::prepare_selection(&viewport_image, &selected, intersection);
        let page = self.page.as_ref();
        let hit = selected_hit(page.and_then(|p| p.keydown.as_ref()), snapped, crop, full);
        let meta = NoteMeta {
            crop: Rect {
                x: crop.x - viewport.x,
                y: crop.y - viewport.y,
                ..crop
            },
            app: if let Some(page) = page {
                Some(
                    match page.engine {
                        PageEngine::Chrome { .. } => "Google Chrome (review)",
                        PageEngine::WebKit { .. } => "ainotate (WebKit)",
                    }
                    .into(),
                )
            } else {
                self.window.as_ref().map(|w| {
                    if w.title.is_empty() {
                        w.app_name.clone()
                    } else {
                        format!("{} — {}", w.app_name, w.title)
                    }
                })
            },
            url: page.map(|p| p.metrics.url.clone()),
            viewport: page.map(|p| p.metrics.viewport()),
            color_scheme: page.map(|p| p.metrics.color_scheme.clone()),
            reduced_motion: page.map(|p| p.metrics.reduced_motion),
            target: hit.map(|h| h.target.clone()),
            source: hit
                .and_then(|h| h.source.clone())
                .map(|s| context::relativize_source(s, root)),
        };
        Ok(NewNote {
            kind,
            text,
            meta,
            images,
        })
    }
}

pub(super) fn selected_hit<'a>(
    keydown: Option<&'a Hit>,
    snapped: Option<&'a Hit>,
    crop: Rect,
    full: bool,
) -> Option<&'a Hit> {
    if full {
        return None;
    }
    match snapped {
        Some(snap) => Some(keydown.filter(|h| h.node == snap.node).unwrap_or(snap)),
        None => keydown.filter(|h| h.screen.intersects(&crop)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::GenericImageView;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }
    fn png(bytes: &[u8]) -> image::DynamicImage {
        image::load_from_memory(bytes).unwrap()
    }

    #[test]
    fn screen_and_window_notes_preserve_their_capture_boundaries() {
        let display = rect(-160., -100., 160., 100.);
        let window = rect(-150., -90., 80., 60.);
        let frozen = Frozen {
            frame: DisplayFrame::test_frame(display, 2.),
            page: None,
            window: Some(WindowAtPoint {
                owner_pid: 12,
                app_name: "Finder".into(),
                title: "Documents".into(),
                frame_pt: window,
            }),
            t0: Instant::now(),
        };
        let crossing = rect(-155., -85., 20., 30.);
        let note = frozen
            .prepare_note(
                Kind::Annotate,
                crossing,
                None,
                "".into(),
                Path::new("/project"),
            )
            .unwrap();
        assert_eq!(note.meta.crop, rect(-5., 5., 20., 30.));
        assert_eq!(note.meta.app.as_deref(), Some("Finder — Documents"));
        assert_eq!(png(&note.images.crop_png).dimensions(), (40, 60));
        assert_eq!(png(&note.images.viewport_png).dimensions(), (160, 120));
        let context = png(&note.images.context_png);
        assert_eq!(context.dimensions(), (160, 120));
        assert_eq!(context.get_pixel(0, 10).0, [10, 132, 255, 255]);
        assert_eq!(context.get_pixel(31, 10).0, [0, 0, 0, 0]);

        let outside = rect(-55., -20., 12., 14.);
        let outside_note = frozen
            .prepare_note(
                Kind::Annotate,
                outside,
                None,
                "".into(),
                Path::new("/project"),
            )
            .unwrap();
        assert_eq!(
            outside_note.images.context_png,
            outside_note.images.viewport_png
        );
        assert_eq!(png(&outside_note.images.crop_png).dimensions(), (24, 28));

        let full = frozen
            .prepare_note(
                Kind::Screen,
                display,
                None,
                "Full display".into(),
                Path::new("/project"),
            )
            .unwrap();
        assert_eq!(full.meta.crop, rect(0., 0., 160., 100.));
        assert_eq!(png(&full.images.viewport_png).dimensions(), (320, 200));
        assert_eq!(png(&full.images.crop_png).dimensions(), (320, 200));
        assert!(full.meta.target.is_none());
    }

    #[test]
    fn snapped_and_preset_crops_use_the_original_hover_only_when_it_applies() {
        let crop = rect(20., 40., 60., 30.);
        let original = Hit {
            node: 1,
            screen: crop,
            source: None,
            target: Target {
                selector: "#cta".into(),
                tag: "button".into(),
                text: "Continue".into(),
                bbox: crop,
                hover: true,
                styles: Default::default(),
            },
        };
        let mut live = original.clone();
        live.target.hover = false;
        assert!(
            selected_hit(Some(&original), Some(&live), crop, false)
                .unwrap()
                .target
                .hover
        );
        live.node = 2;
        assert_eq!(
            selected_hit(Some(&original), Some(&live), crop, false)
                .unwrap()
                .node,
            2
        );
        assert!(
            selected_hit(Some(&original), None, crop, false)
                .unwrap()
                .target
                .hover
        );
        assert!(selected_hit(Some(&original), None, rect(80., 40., 20., 10.), false).is_none());
        assert!(selected_hit(Some(&original), Some(&live), crop, true).is_none());
    }
}
