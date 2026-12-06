use crate::{geom::Rect, imaging::PixelRect};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::NSImage;
use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption, kCGNullWindowID};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSSize, NSString, ns_string};
use screencapturekit::{
    screenshot_manager::{CGImage, CGImageExt, SCScreenshotManager},
    shareable_content::SCShareableContent,
    stream::{configuration::SCStreamConfiguration, content_filter::SCContentFilter},
};

pub struct DisplayFrame {
    pub bounds_pt: Rect,
    pub scale: f64,
    image: Option<CGImage>,
}

impl DisplayFrame {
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
    content: SCShareableContent,
    own_pid: i32,
}

impl Capturer {
    pub fn prefetch() -> Result<Self> {
        let content = SCShareableContent::get()
            .context("Screen Recording access is required for ainotate")?;
        ensure!(
            !content.displays().is_empty(),
            "No display is available to capture"
        );
        Ok(Self {
            content,
            own_pid: std::process::id() as i32,
        })
    }
    pub fn refresh(&mut self) -> Result<()> {
        self.content = SCShareableContent::get()?;
        Ok(())
    }

    pub fn display_at(&self, p: (f64, f64)) -> Result<DisplayFrame> {
        let (display, bounds_pt) = self
            .content
            .displays()
            .into_iter()
            .find_map(|display| {
                let b = display.frame();
                let rect = Rect {
                    x: b.origin.x,
                    y: b.origin.y,
                    width: b.size.width,
                    height: b.size.height,
                };
                rect.contains(p).then_some((display, rect))
            })
            .context("The pointer is outside the available displays")?;
        let apps = self.content.applications();
        let own: Vec<_> = apps
            .iter()
            .filter(|a| a.process_id() == self.own_pid)
            .collect();
        let filter = SCContentFilter::create()
            .with_display(&display)
            .with_excluding_applications(&own, &[])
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
        let options =
            CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
        let windows = CGWindowListCopyWindowInfo(options, kCGNullWindowID)?;
        // Quartz returns an ordered CFArray of window dictionaries. Both containers are toll-free bridged.
        let windows = unsafe { &*std::ptr::from_ref(&*windows).cast::<NSArray<NSDictionary>>() };
        windows.iter().find_map(|item| {
            let owner_pid = number(&item, ns_string!("kCGWindowOwnerPID"))? as i32;
            if owner_pid == self.own_pid || number(&item, ns_string!("kCGWindowLayer"))? != 0. {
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
