use crate::{geom::Rect, imaging::PixelRect};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::NSImage;
use objc2_core_graphics::{
    CGDisplayBounds, CGDisplayIsActive, CGPreflightScreenCaptureAccess, CGWindowListCopyWindowInfo,
    CGWindowListOption, kCGNullWindowID,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSSize, NSString, ns_string};
use screencapturekit::{
    screenshot_manager::{CGImage, CGImageExt, SCScreenshotManager},
    shareable_content::{SCDisplay, SCShareableContent},
    stream::{configuration::SCStreamConfiguration, content_filter::SCContentFilter},
};
use std::sync::Mutex;

pub struct DisplayFrame {
    pub bounds_pt: Rect,
    pub scale: f64,
    image: Option<CGImage>,
}

impl DisplayFrame {
    pub(crate) fn from_snapshot(image: &NSImage, bounds_pt: Rect) -> Result<Self> {
        let cg =
            unsafe { image.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None) }
                .context("WebKit returned no snapshot pixels")?;
        // Transfer the +1 CGImage from AppKit to the same pixel reader used by display captures.
        let image = unsafe { CGImage::from_raw(Retained::into_raw(cg).cast()) };
        let scale = image.width() as f64 / bounds_pt.width;
        ensure!(
            scale.is_finite()
                && scale > 0.
                && (bounds_pt.height * scale - image.height() as f64).abs() <= 1.,
            "The page changed size during capture. Try again."
        );
        Ok(Self {
            bounds_pt,
            scale,
            image: Some(image),
        })
    }
    #[doc(hidden)]
    pub fn test_frame(bounds_pt: Rect, scale: f64) -> Self {
        Self {
            bounds_pt,
            scale,
            image: None,
        }
    }

    fn dimensions(&self) -> (u32, u32) {
        self.image
            .as_ref()
            .map(|i| (i.width() as u32, i.height() as u32))
            .unwrap_or_else(|| {
                (
                    (self.bounds_pt.width * self.scale).round() as u32,
                    (self.bounds_pt.height * self.scale).round() as u32,
                )
            })
    }
    pub fn try_rgba(&self) -> Result<RgbaImage> {
        let (w, h) = self.dimensions();
        let Some(image) = &self.image else {
            return Ok(RgbaImage::new(w, h));
        };
        RgbaImage::from_raw(w, h, image.rgba_data()?).context("Unexpected capture pixel format")
    }
    pub fn to_rgba(&self) -> RgbaImage {
        self.try_rgba().expect("read captured RGBA pixels")
    }

    pub fn ns_image(&self, mtm: MainThreadMarker) -> Retained<NSImage> {
        let size = NSSize::new(self.bounds_pt.width, self.bounds_pt.height);
        match &self.image {
            Some(image) => {
                // Both bindings wrap the same retained CGImage. Drawing it directly keeps conversion off the freeze path.
                let cg = unsafe { &*image.as_ptr().cast::<objc2_core_graphics::CGImage>() };
                NSImage::initWithCGImage_size(mtm.alloc(), cg, size)
            }
            None => NSImage::initWithSize(mtm.alloc(), size),
        }
    }

    pub fn pixel_rect(&self, r: Rect) -> PixelRect {
        let (w, h) = self.dimensions();
        let left = (r.x - self.bounds_pt.x) * self.scale;
        let top = (r.y - self.bounds_pt.y) * self.scale;
        let x = (left.floor() as u32).min(w);
        let y = (top.floor() as u32).min(h);
        let right = ((left + r.width * self.scale).ceil() as u32).min(w);
        let bottom = ((top + r.height * self.scale).ceil() as u32).min(h);
        PixelRect {
            x,
            y,
            w: right.saturating_sub(x),
            h: bottom.saturating_sub(y),
        }
    }
}

#[derive(Clone, Debug)]
pub struct WindowAtPoint {
    pub owner_pid: i32,
    pub app_name: String,
    pub title: String,
    pub frame_pt: Rect,
}

pub struct Capturer {
    content: Mutex<SCShareableContent>,
    own_pid: i32,
}

impl Capturer {
    pub fn prefetch() -> Result<Self> {
        ensure!(
            CGPreflightScreenCaptureAccess(),
            "Screen Recording access is required for ainotate"
        );
        let content = SCShareableContent::get()
            .context("Screen Recording access is required for ainotate")?;
        ensure!(
            !content.displays().is_empty(),
            "No display is available to capture"
        );
        Ok(Self {
            content: Mutex::new(content),
            own_pid: std::process::id() as i32,
        })
    }
    pub fn refresh(&mut self) -> Result<()> {
        *self.content.get_mut().unwrap() = SCShareableContent::get()?;
        Ok(())
    }

    pub fn display_at(&self, p: (f64, f64)) -> Result<DisplayFrame> {
        self.display_with_review_window(p, None)
    }

    pub(crate) fn display_with_review_window(
        &self,
        p: (f64, f64),
        review_window: Option<u32>,
    ) -> Result<DisplayFrame> {
        let mut content = self.content.lock().unwrap();
        if let Some(id) = review_window
            && !content.windows().iter().any(|w| w.window_id() == id)
        {
            *content = SCShareableContent::get()?;
        }
        let (display, bounds_pt) = match current_display_at(&content, p) {
            Some(display) => display,
            None => {
                *content = SCShareableContent::get()?;
                current_display_at(&content, p)
                    .context("The pointer is outside the available displays")?
            }
        };
        let apps = content.applications();
        let review_window = review_window
            .and_then(|id| content.windows().into_iter().find(|w| w.window_id() == id));
        drop(content);
        let own: Vec<_> = apps
            .iter()
            .filter(|a| a.process_id() == self.own_pid)
            .collect();
        let filter = SCContentFilter::create()
            .with_display(&display)
            .with_excluding_applications(&own, &review_window.iter().collect::<Vec<_>>())
            .with_include_menu_bar(true)
            .build()?;
        let scale = f64::from(filter.point_pixel_scale());
        let config = SCStreamConfiguration::new()
            .with_width((bounds_pt.width * scale).round() as u32)
            .with_height((bounds_pt.height * scale).round() as u32)
            .with_shows_cursor(false);
        let image = SCScreenshotManager::capture_image(&filter, &config)?;
        ensure!(
            image.width() > 0 && image.height() > 0,
            "The display returned an empty image"
        );
        Ok(DisplayFrame {
            bounds_pt,
            scale,
            image: Some(image),
        })
    }

    pub fn window_at(&self, p: (f64, f64)) -> Option<WindowAtPoint> {
        self.window_with_review_at(p, None)
    }

    pub(crate) fn window_with_review_at(
        &self,
        p: (f64, f64),
        review_window: Option<u32>,
    ) -> Option<WindowAtPoint> {
        let options =
            CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
        let windows = CGWindowListCopyWindowInfo(options, kCGNullWindowID)?;
        // Quartz returns an ordered CFArray of window dictionaries. Both containers are toll-free bridged.
        let windows = unsafe { &*std::ptr::from_ref(&*windows).cast::<NSArray<NSDictionary>>() };
        windows.iter().find_map(|item| {
            let owner_pid = number(&item, ns_string!("kCGWindowOwnerPID"))? as i32;
            let own_excluded = owner_pid == self.own_pid
                && !review_window.is_some_and(|id| {
                    number(&item, ns_string!("kCGWindowNumber")) == Some(f64::from(id))
                });
            if own_excluded || number(&item, ns_string!("kCGWindowLayer"))? != 0. {
                return None;
            }
            let bounds = item
                .objectForKey(ns_string!("kCGWindowBounds"))?
                .downcast::<NSDictionary>()
                .ok()?;
            let frame_pt = Rect {
                x: number(&bounds, ns_string!("X"))?,
                y: number(&bounds, ns_string!("Y"))?,
                width: number(&bounds, ns_string!("Width"))?,
                height: number(&bounds, ns_string!("Height"))?,
            };
            frame_pt.contains(p).then(|| WindowAtPoint {
                owner_pid,
                frame_pt,
                app_name: string(&item, ns_string!("kCGWindowOwnerName")).unwrap_or_default(),
                title: string(&item, ns_string!("kCGWindowName")).unwrap_or_default(),
            })
        })
    }
}

fn current_display_at(content: &SCShareableContent, p: (f64, f64)) -> Option<(SCDisplay, Rect)> {
    content.displays().into_iter().find_map(|display| {
        let frame = display.frame();
        let cached = Rect {
            x: frame.origin.x,
            y: frame.origin.y,
            width: frame.size.width,
            height: frame.size.height,
        };
        let id = display.display_id();
        if !cached.contains(p) || !CGDisplayIsActive(id) {
            return None;
        }
        // Core Graphics reflects monitor changes before the cached ScreenCaptureKit list does.
        let actual = CGDisplayBounds(id);
        let current = Rect {
            x: actual.origin.x,
            y: actual.origin.y,
            width: actual.size.width,
            height: actual.size.height,
        };
        (current == cached).then_some((display, cached))
    })
}

fn number(dict: &NSDictionary, key: &NSString) -> Option<f64> {
    Some(
        dict.objectForKey(key)?
            .downcast::<NSNumber>()
            .ok()?
            .doubleValue(),
    )
}
fn string(dict: &NSDictionary, key: &NSString) -> Option<String> {
    Some(
        dict.objectForKey(key)?
            .downcast::<NSString>()
            .ok()?
            .to_string(),
    )
}
