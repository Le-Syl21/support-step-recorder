//! Backend de capture natif Windows : copie de l'écran à l'instant du clic, ou
//! Windows.Graphics.Capture pour une fenêtre que d'autres recouvrent.
//!
//! `windows-capture` gère sa propre boucle WinRT + pompe de messages en interne
//! (`start` est bloquant et se termine quand `capture_control.stop()` est appelé),
//! ce qui évite le blocage du thread consumer qu'on avait avec la capture xcap.

use std::sync::{Arc, Mutex};

use image::RgbaImage;
use windows_capture::capture::{Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
};
use windows_capture::window::Window;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC,
    GetMonitorInfoW, MonitorFromPoint, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassNameW, GetForegroundWindow, GetSystemMetrics, GetTopWindow, GetWindow,
    GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    WindowFromPoint, GA_ROOT, GA_ROOTOWNER, GWL_EXSTYLE, GWL_STYLE, GW_HWNDNEXT,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WS_CAPTION,
    WS_EX_TRANSPARENT,
};

use crate::capture::{draw_click_marker, Grab, GrabError};
use crate::model::WindowInfo;

type Slot = Arc<Mutex<Option<RgbaImage>>>;

/// Handler qui capture UNE frame RGBA puis arrête la session.
struct OneShot {
    slot: Slot,
}

impl GraphicsCaptureApiHandler for OneShot {
    type Flags = Slot;
    type Error = std::convert::Infallible;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self { slot: ctx.flags })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        capture_control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        if let Ok(fb) = frame.buffer() {
            let (w, h) = (fb.width(), fb.height());
            let mut scratch = Vec::new();
            let rgba = fb.as_nopadding_buffer(&mut scratch);
            if let Some(img) = RgbaImage::from_raw(w, h, rgba.to_vec()) {
                if let Ok(mut slot) = self.slot.lock() {
                    *slot = Some(img);
                }
            }
        }
        capture_control.stop();
        Ok(())
    }
}

/// The window a click is for: the one under the pointer. When the button goes
/// down, Windows has not brought it to the front yet, and the foreground
/// window is still the previous one. A menu, a list or a tooltip belongs to
/// the window that shows it.
fn clicked_window(pos: Option<(i32, i32)>) -> Option<HWND> {
    // SAFETY (here and below): plain Win32 queries; a handle that is stale by
    // now makes them fail, not misbehave.
    let window = unsafe {
        let front = GetForegroundWindow();
        let under = pos.map_or(std::ptr::null_mut(), |(x, y)| {
            GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT)
        });
        if under.is_null() || (!front.is_null() && shown_by(under, front)) {
            front
        } else {
            under
        }
    };
    (!window.is_null()).then_some(window)
}

/// Whether `popup` is a part of `front`: a window without a title bar, of the
/// same owner or the same process. The taskbar and the desktop are windows of
/// their own, though File Explorer has the same process.
fn shown_by(popup: HWND, front: HWND) -> bool {
    if popup == front {
        return true;
    }
    // SAFETY: see `clicked_window`.
    let (style, same_owner) = unsafe {
        (
            GetWindowLongPtrW(popup, GWL_STYLE) as u32,
            GetAncestor(popup, GA_ROOTOWNER) == GetAncestor(front, GA_ROOTOWNER),
        )
    };
    style & WS_CAPTION != WS_CAPTION
        && !matches!(
            class(popup).as_str(),
            "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Progman" | "WorkerW"
        )
        && (same_owner || process(popup) == process(front))
}

fn class(window: HWND) -> String {
    let mut name = [0u16; 64];
    // SAFETY: the buffer and its length.
    let len = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
    String::from_utf16_lossy(&name[..len.max(0) as usize])
}

fn process(window: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: see `clicked_window`.
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    pid
}

/// The rectangle of a window as the user sees it, without the invisible
/// borders `GetWindowRect` counts.
fn frame(window: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    // SAFETY: a place for the result, of the size the attribute has.
    let seen = unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&raw mut rect).cast(),
            size_of::<RECT>() as u32,
        ) == 0
            || GetWindowRect(window, &mut rect) != 0
    };
    (seen && width(&rect) > 0 && height(&rect) > 0).then_some(rect)
}

fn width(r: &RECT) -> i32 {
    r.right - r.left
}

fn height(r: &RECT) -> i32 {
    r.bottom - r.top
}

/// The part two rectangles share, possibly empty.
fn common(a: &RECT, b: &RECT) -> RECT {
    RECT {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    }
}

/// Not a window the user sees as one: a strip of shadow, the edge of a hidden
/// taskbar.
const THIN: i32 = 24;

fn thin(r: &RECT) -> bool {
    width(r) < THIN || height(r) < THIN
}

/// The menus, lists and tooltips `window` shows, or `None` when another window
/// covers a part of it.
fn popups(window: HWND, rect: &RECT) -> Option<Vec<RECT>> {
    let mut popups = Vec::new();
    // SAFETY: see `clicked_window`.
    let mut above = unsafe { GetTopWindow(std::ptr::null_mut()) };
    // (the list may change while it is read: it is not followed for ever)
    for _ in 0..4096 {
        if above.is_null() || above == window {
            return Some(popups);
        }
        if let Some(r) = visible_frame(above).filter(|r| !thin(r)) {
            if shown_by(above, window) {
                popups.push(r);
            } else if !thin(&common(&r, rect)) {
                return None;
            }
        }
        // SAFETY: see `clicked_window`.
        above = unsafe { GetWindow(above, GW_HWNDNEXT) };
    }
    None
}

/// The rectangle of a window that is on the screen: neither hidden, nor
/// reduced, nor on another virtual desktop, nor an overlay that lets the
/// clicks through.
fn visible_frame(window: HWND) -> Option<RECT> {
    // SAFETY: see `clicked_window`; a place of the size of the attribute.
    let visible = unsafe {
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED as u32,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        IsWindowVisible(window) != 0
            && IsIconic(window) == 0
            && cloaked == 0
            && GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT == 0
    };
    visible.then(|| frame(window)).flatten()
}

/// The picture of a window copied from the screen, with its menus and its
/// tooltips, and the place of its corner. This is instantaneous, when
/// Windows.Graphics.Capture takes the time for the application to show its next
/// page. `None` when another window covers it.
fn copy_from_screen(window: HWND, rect: &RECT) -> Option<(RgbaImage, i32, i32)> {
    let screen = virtual_screen();
    let near = RECT {
        left: rect.left - 64,
        top: rect.top - 64,
        right: rect.right + 64,
        bottom: rect.bottom + 64,
    };
    let mut parts = vec![common(rect, &screen)];
    let popups = popups(window, rect)?.into_iter();
    parts.extend(
        popups
            .map(|p| common(&p, &screen))
            .filter(|p| !thin(&common(p, &near))),
    );
    let all = parts.iter().skip(1).fold(parts[0], |a, b| RECT {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    });
    let copy = screen_picture(&all)?;
    if parts[0].left == all.left
        && parts[0].top == all.top
        && parts[0].right == all.right
        && parts[0].bottom == all.bottom
    {
        return Some((copy, all.left, all.top));
    }
    // A menu hangs out of the window: what is around it is not ours to show.
    let mut image = RgbaImage::from_pixel(copy.width(), copy.height(), image::Rgba([238; 4]));
    for p in &parts {
        let (x, y) = ((p.left - all.left) as u32, (p.top - all.top) as u32);
        let (w, h) = (width(p) as u32, height(p) as u32);
        let part = image::imageops::crop_imm(&copy, x, y, w, h).to_image();
        image::imageops::replace(&mut image, &part, x.into(), y.into());
    }
    Some((image, all.left, all.top))
}

/// All the screens together.
fn virtual_screen() -> RECT {
    // SAFETY: queries without a pointer.
    let (x, y, w, h) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

/// The screen a point is on.
fn monitor_at(x: i32, y: i32) -> Option<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: a structure that says its size.
    let found = unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info) != 0
    };
    found.then_some(info.rcMonitor)
}

/// What a part of the screen shows now.
fn screen_picture(r: &RECT) -> Option<RgbaImage> {
    let (w, h) = (width(r), height(r));
    if w <= 0 || h <= 0 {
        return None;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // from the top down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: each object is used while it lives and freed once; the pixels
    // are read while their bitmap exists, over its size (32 bits a pixel).
    let mut pixels = unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let memory = CreateCompatibleDC(screen);
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(
            screen,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        let mut pixels = Vec::new();
        if !bitmap.is_null() && !bits.is_null() {
            let before = SelectObject(memory, bitmap);
            if BitBlt(memory, 0, 0, w, h, screen, r.left, r.top, SRCCOPY) != 0 {
                GdiFlush();
                let size = w as usize * h as usize * 4;
                pixels = std::slice::from_raw_parts(bits.cast::<u8>(), size).to_vec();
            }
            SelectObject(memory, before);
        }
        DeleteObject(bitmap);
        DeleteDC(memory);
        ReleaseDC(std::ptr::null_mut(), screen);
        pixels
    };
    // Windows has them blue first, and leaves the fourth byte empty.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    RgbaImage::from_raw(w as u32, h as u32, pixels)
}

/// Capture la fenêtre visée par un clic. `OwnWindow` si c'est notre
/// propre fenêtre (l'IHM du recorder), `Failed` si la capture échoue. Appelée
/// depuis un thread surveillé (timeout) : `start` peut ne jamais rendre la main.
pub fn capture_for_click(pos: Option<(i32, i32)>) -> Grab {
    let handle = clicked_window(pos).ok_or(GrabError::Failed)?;

    // Ne jamais capturer notre propre fenêtre (Stop, panneau de revue…).
    let pid = process(handle);
    if pid == std::process::id() {
        return Err(GrabError::OwnWindow);
    }
    // Fenêtre réduite (Windows la range à -32000) ou vide : WGC ne livrerait
    // jamais de frame. On laisse le repli capturer l'écran.
    let rect = frame(handle)
        .filter(|r| r.left > -30_000 && r.top > -30_000 && width(r) >= 8 && height(r) >= 8)
        .ok_or(GrabError::Failed)?;

    // At once, before the application reacts to the click; the rest can wait.
    let copy = if matches!(class(handle).as_str(), "Progman" | "WorkerW") {
        // The desktop spreads under all the windows and over all the screens:
        // the screen clicked, as the user sees it.
        pos.and_then(|(x, y)| monitor_at(x, y))
            .and_then(|m| Some((screen_picture(&m)?, m.left, m.top)))
    } else {
        copy_from_screen(handle, &rect)
    };

    let window = Window::from_raw_hwnd(handle);
    let info = WindowInfo {
        title: window.title().unwrap_or_default(),
        app_name: window.process_name().unwrap_or_default(),
        pid,
        x: rect.left,
        y: rect.top,
        width: width(&rect) as u32,
        height: height(&rect) as u32,
    };
    let (mut image, left, top) = match copy {
        Some(copy) => copy,
        None => (window_picture(window)?, rect.left, rect.top),
    };
    if let Some((px, py)) = pos {
        draw_click_marker(&mut image, px - left, py - top);
    }
    Ok((image, Some(info)))
}

/// The picture of a window that others cover, by Windows.Graphics.Capture.
fn window_picture(window: Window) -> Result<RgbaImage, GrabError> {
    let slot: Slot = Arc::new(Mutex::new(None));
    let settings = Settings::new(
        window,
        CursorCaptureSettings::WithoutCursor,
        DrawBorderSettings::WithoutBorder,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Default,
        DirtyRegionSettings::Default,
        ColorFormat::Rgba8,
        slot.clone(),
    );

    // Bloque jusqu'à ce que `on_frame_arrived` appelle `stop()` (une frame).
    OneShot::start(settings).map_err(|_| GrabError::Failed)?;

    let mut slot = slot.lock().map_err(|_| GrabError::Failed)?;
    slot.take().ok_or(GrabError::Failed)
}
