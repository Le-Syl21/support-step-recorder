//! Backend de capture par-fenêtre natif macOS via ScreenCaptureKit.
//!
//! `SCScreenshotManager::capture_image` est l'API one-shot de SCK (pas de flux à
//! monter/démonter), idéale pour un snapshot au clic. On cible la fenêtre
//! cliquée et on exclut la nôtre.

use image::RgbaImage;
use screencapturekit::screenshot_manager::{CGImageExt, SCScreenshotManager};
use screencapturekit::shareable_content::{SCShareableContent, SCWindow};
use screencapturekit::stream::configuration::SCStreamConfiguration;
use screencapturekit::stream::content_filter::SCContentFilter;

use crate::capture::{draw_click_marker, Grab, GrabError};
use crate::model::WindowInfo;

/// The windows on the screen, from the front to the back. ScreenCaptureKit
/// lists them in no order: the list of the window server, which xcap reads,
/// has it.
fn windows() -> Option<Vec<SCWindow>> {
    let order: Vec<u32> = xcap::Window::all()
        .ok()?
        .iter()
        .filter_map(|w| w.id().ok())
        .collect();
    let rank = |w: &SCWindow| order.iter().position(|id| *id == w.window_id());
    let mut windows: Vec<SCWindow> = SCShareableContent::get()
        .ok()?
        .windows()
        .into_iter()
        .filter(|w| w.is_on_screen() && rank(w).is_some())
        .collect();
    windows.sort_by_key(rank);
    Some(windows)
}

/// The window a click is for: the one under the pointer, which may come to the
/// front after the button goes down. The menus of the front application are
/// above the layer of the windows (0): a click on one is for its window. So is
/// one on the menu bar or the Dock.
fn clicked_window(windows: &[SCWindow], pos: Option<(i32, i32)>) -> Option<&SCWindow> {
    let front = windows.iter().find(|w| w.window_layer() == 0)?;
    let under = pos.and_then(|(x, y)| {
        let (x, y) = (f64::from(x), f64::from(y));
        windows.iter().find(|w| {
            let f = w.frame();
            let inside = x >= f.origin.x
                && y >= f.origin.y
                && x < f.origin.x + f.size.width
                && y < f.origin.y + f.size.height;
            inside && (w.window_layer() == 0 || pid(w) == pid(front))
        })
    });
    Some(under.filter(|w| w.window_layer() == 0).unwrap_or(front))
}

fn pid(window: &SCWindow) -> i32 {
    window
        .owning_application()
        .map_or(0, |app| app.process_id())
}

/// Whether a click there is for one of our own windows.
pub fn own_window_at(x: i32, y: i32) -> bool {
    windows().is_some_and(|windows| {
        clicked_window(&windows, Some((x, y))).is_some_and(|w| pid(w) == std::process::id() as i32)
    })
}

/// Capture la fenêtre visée par un clic. `OwnWindow` si c'est la nôtre.
pub fn capture_for_click(pos: Option<(i32, i32)>) -> Grab {
    let windows = windows().ok_or(GrabError::Failed)?;
    let window = clicked_window(&windows, pos).ok_or(GrabError::Failed)?;
    if pid(window) == std::process::id() as i32 {
        return Err(GrabError::OwnWindow);
    }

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
        .with_window(window)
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
