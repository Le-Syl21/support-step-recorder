//! Takes the screenshot of a click without the click: which window does it
//! find under the pointer, and how long does it take?
//!
//! `shot X Y OUT.webp [TIMES]`

use std::time::Instant;

use ssr_core::capture::{encode_webp, Screen};
use ssr_core::writer::Pixels;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [x, y, out, times @ ..] = &args[..] else {
        eprintln!("shot X Y OUT.webp [TIMES]");
        return;
    };
    let pos = x.parse().ok().zip(y.parse().ok());
    // (opens the link to the macOS display server, as a GUI does)
    let _ = xcap::Monitor::all();
    // Pixels of the screen, whatever its scale, as a GUI has them.
    #[cfg(target_os = "windows")]
    // SAFETY: a call without arguments, before any window.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SetProcessDPIAware();
    }
    let screen = Screen::new();
    for _ in 0..times.first().and_then(|n| n.parse().ok()).unwrap_or(1) {
        let start = Instant::now();
        let own = ssr_core::capture::click_on_own_window(pos);
        println!("{} ms, our own window: {own}", start.elapsed().as_millis());
        let capture = screen.capture_for_click(pos);
        let elapsed = start.elapsed().as_millis();
        match capture {
            Some((Pixels::Rgba(image), window)) => {
                println!(
                    "{elapsed} ms, {}x{}, {window:?}",
                    image.width(),
                    image.height()
                );
                std::fs::write(out, encode_webp(&image, 80.0)).expect("writing the picture");
            }
            #[cfg(target_os = "linux")]
            Some((Pixels::Portal(_), _)) => println!("{elapsed} ms, a frame of the portal"),
            None => println!("{elapsed} ms, our own window"),
        }
    }
}
