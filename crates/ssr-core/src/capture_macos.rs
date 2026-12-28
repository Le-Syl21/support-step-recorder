//! Backend de capture par-fenêtre natif macOS via ScreenCaptureKit.
//!
//! `SCScreenshotManager::capture_image` est l'API one-shot de SCK (pas de flux à
//! monter/démonter), idéale pour un snapshot au clic. On cible la fenêtre
//! cliquée et on exclut la nôtre.

use image::RgbaImage;
use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CFType, CGRect};
use objc2_core_graphics::{
    kCGWindowBounds, kCGWindowLayer, kCGWindowNumber, kCGWindowOwnerPID,
    CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
};
use screencapturekit::screenshot_manager::{CGImageExt, SCScreenshotManager};
use screencapturekit::shareable_content::SCShareableContent;
use screencapturekit::stream::configuration::SCStreamConfiguration;
use screencapturekit::stream::content_filter::SCContentFilter;

use crate::capture::{draw_click_marker, Grab, GrabError};
use crate::model::WindowInfo;

/// A window on the screen, as the window server lists it.
struct Listed {
    id: u32,
    pid: u32,
    /// 0 for the windows of the applications, more for the menus, the menu bar
    /// and the Dock, whose transparent window covers the screen.
    layer: i64,
    frame: CGRect,
}

/// The windows on the screen, from the front to the back. ScreenCaptureKit has
/// them in no order. xcap leaves out those without a title, and the windows of
/// the other applications as long as the user has not allowed the screenshots.
/// This list needs no permission.
fn windows() -> Vec<Listed> {
    let options =
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(options, 0) else {
        return Vec::new();
    };
    // SAFETY: an array of dictionaries whose keys are strings (CGWindow.h).
    let list = unsafe { list.cast_unchecked::<CFDictionary<CFString, CFType>>() };
    list.iter()
        .filter_map(|window| {
            let number = |key| window.get(key)?.downcast::<CFNumber>().ok()?.as_i64();
            // SAFETY: constants of the system.
            let (id, pid, layer, bounds) = unsafe {
                (
                    kCGWindowNumber,
                    kCGWindowOwnerPID,
                    kCGWindowLayer,
                    kCGWindowBounds,
                )
            };
            let bounds = window.get(bounds)?.downcast::<CFDictionary>().ok()?;
            let mut frame = CGRect::default();
            // SAFETY: a dictionary, and a place for the result.
            if !unsafe { CGRectMakeWithDictionaryRepresentation(Some(&bounds), &mut frame) } {
                return None;
            }
            Some(Listed {
                id: u32::try_from(number(id)?).ok()?,
                pid: u32::try_from(number(pid)?).ok()?,
                layer: number(layer)?,
                frame,
            })
        })
        .collect()
}

/// The window a click is for: the one under the pointer, which may come to the
/// front after the button goes down. A click on a menu of the front
/// application is for its window. So is one on the menu bar or the Dock.
fn clicked_window(windows: &[Listed], pos: Option<(i32, i32)>) -> Option<&Listed> {
    let front = windows.iter().find(|w| w.layer == 0)?;
    let under = pos.and_then(|(x, y)| {
        let (x, y) = (f64::from(x), f64::from(y));
        windows.iter().find(|w| {
            let f = w.frame;
            let inside = x >= f.origin.x
                && y >= f.origin.y
                && x < f.origin.x + f.size.width
                && y < f.origin.y + f.size.height;
            inside && (w.layer == 0 || w.pid == front.pid)
        })
    });
    Some(under.filter(|w| w.layer == 0).unwrap_or(front))
}

/// Whether a click there is for one of our own windows.
pub fn own_window_at(x: i32, y: i32) -> bool {
    clicked_window(&windows(), Some((x, y))).is_some_and(|w| w.pid == std::process::id())
}

/// Capture la fenêtre visée par un clic. `OwnWindow` si c'est la nôtre.
pub fn capture_for_click(pos: Option<(i32, i32)>) -> Grab {
    let windows = windows();
    let target = clicked_window(&windows, pos).ok_or(GrabError::Failed)?;
    if target.pid == std::process::id() {
        return Err(GrabError::OwnWindow);
    }
    let window = SCShareableContent::get()
        .map_err(|_| GrabError::Failed)?
        .windows()
        .into_iter()
        .find(|w| w.window_id() == target.id)
        .ok_or(GrabError::Failed)?;

    let frame = window.frame();
    let info = WindowInfo {
        title: window.title().unwrap_or_default(),
        app_name: window
            .owning_application()
            .map(|a| a.application_name())
            .unwrap_or_default(),
        pid: window
            .owning_application()
            .map(|a| a.process_id() as u32)
            .unwrap_or_default(),
        x: frame.origin.x as i32,
        y: frame.origin.y as i32,
        width: frame.size.width as u32,
        height: frame.size.height as u32,
    };

    let filter = SCContentFilter::create()
        .with_window(&window)
        .build()
        .map_err(|_| GrabError::Failed)?;
    let config = SCStreamConfiguration::new()
        .with_width(frame.size.width as u32)
        .with_height(frame.size.height as u32);

    let cg = SCScreenshotManager::capture_image(&filter, &config).map_err(|_| GrabError::Failed)?;
    let (w, h) = (cg.width() as u32, cg.height() as u32);
    let rgba = cg.rgba_data().map_err(|_| GrabError::Failed)?;

    let mut image = RgbaImage::from_raw(w, h, rgba).ok_or(GrabError::Failed)?;
    if let Some((px, py)) = pos {
        draw_click_marker(&mut image, px - info.x, py - info.y);
    }
    Ok((image, Some(info)))
}
