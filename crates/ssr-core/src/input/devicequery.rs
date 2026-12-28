//! Input back end built on `device_query` (X11, Windows, macOS).
//!
//! We read the mouse and the keyboard ourselves, a hundred times a second.
//! The event loop of `device_query` can be started only once in the life of a
//! process and never stops: a second recording could not start, and the
//! keyboard was still read after the first one. This one lives as long as the
//! recording.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use device_query::{DeviceQuery, DeviceState, Keycode, MouseState};

use super::{Button, InputBackend, InputEvent, InputHandle};
use crate::i18n::Lang;

/// Between two readings.
const PERIOD: Duration = Duration::from_millis(10);

/// Reads the state of the mouse and the keyboard, and reports what changed.
pub struct DeviceQueryBackend;

impl InputBackend for DeviceQueryBackend {
    fn name(&self) -> &'static str {
        "device_query (X11/Windows/macOS)"
    }

    fn start(&self, tx: Sender<InputEvent>, lang: Lang) -> io::Result<InputHandle> {
        let stop = Arc::new(AtomicBool::new(false));
        let (ready, opened) = channel();
        let thread = std::thread::Builder::new()
            .name("ssr-input".into())
            .spawn({
                let stop = stop.clone();
                move || {
                    // Made in its thread: under X11 the connection cannot move.
                    let device = DeviceState::checked_new();
                    let _ = ready.send(device.is_some());
                    if let Some(device) = device {
                        watch(&device, &tx, &stop);
                    }
                }
            })?;
        let guard = Watcher {
            stop,
            thread: Some(thread),
        };
        if !opened.recv().unwrap_or(false) {
            return Err(io::Error::other(if cfg!(target_os = "macos") {
                lang.pick(
                    "macOS ne laisse pas cette application suivre la souris et le clavier. \
                     Autorisez-la dans Réglages Système > Confidentialité et sécurité > \
                     Accessibilité, puis recommencez.",
                    "macOS does not let this application follow the mouse and the keyboard. \
                     Allow it in System Settings > Privacy & Security > Accessibility, \
                     then try again.",
                    "macOS no deja que esta aplicación siga el ratón y el teclado. \
                     Autorízala en Ajustes del Sistema > Privacidad y seguridad > \
                     Accesibilidad y vuelve a intentarlo.",
                )
            } else {
                lang.pick(
                    "la souris et le clavier ne peuvent pas être lus",
                    "the mouse and the keyboard cannot be read",
                    "no se pueden leer el ratón y el teclado",
                )
            }));
        }
        Ok(InputHandle::new(guard))
    }
}

/// Stops the thread when the recording ends.
struct Watcher {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn watch(device: &DeviceState, tx: &Sender<InputEvent>, stop: &AtomicBool) {
    // What is already held down when the recording starts is not an action.
    let mut mouse = device.get_mouse();
    let mut keys = device.get_keys();
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(PERIOD);
        let (mouse_now, keys_now) = (device.get_mouse(), device.get_keys());
        let events = mouse_changes(&mouse, &mouse_now)
            .into_iter()
            .chain(key_changes(&keys, &keys_now));
        for event in events {
            if tx.send(event).is_err() {
                return;
            }
        }
        (mouse, keys) = (mouse_now, keys_now);
    }
}

fn mouse_changes(before: &MouseState, now: &MouseState) -> Vec<InputEvent> {
    let pos = Some(now.coords);
    now.button_pressed
        .iter()
        .enumerate()
        .filter_map(|(number, down)| {
            let was_down = before.button_pressed.get(number).copied().unwrap_or(false);
            let button = from_dq_button(number);
            match (was_down, *down) {
                (false, true) => Some(InputEvent::MouseDown { button, pos }),
                (true, false) => Some(InputEvent::MouseUp { button, pos }),
                _ => None,
            }
        })
        .collect()
}

fn key_changes(before: &[Keycode], now: &[Keycode]) -> Vec<InputEvent> {
    let pressed = now.iter().filter(|key| !before.contains(key));
    let released = before.iter().filter(|key| !now.contains(key));
    pressed
        .map(|key| InputEvent::KeyDown(*key))
        .chain(released.map(|key| InputEvent::KeyUp(*key)))
        .collect()
}

fn from_dq_button(number: usize) -> Button {
    match number {
        1 => Button::Left,
        // `device_query` numbers them left, right, middle on macOS only.
        2 if cfg!(target_os = "macos") => Button::Right,
        3 if cfg!(target_os = "macos") => Button::Middle,
        2 => Button::Middle,
        3 => Button::Right,
        other => Button::Other(other as u16),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mouse(coords: (i32, i32), left: bool) -> MouseState {
        MouseState {
            coords,
            button_pressed: vec![false, left, false, false, false, false],
        }
    }

    #[test]
    fn a_click_is_a_press_then_a_release_each_with_its_place() {
        let (up, down) = (mouse((1, 2), false), mouse((3, 4), true));
        assert!(matches!(
            mouse_changes(&up, &down)[..],
            [InputEvent::MouseDown {
                button: Button::Left,
                pos: Some((3, 4))
            }]
        ));
        assert!(mouse_changes(&down, &mouse((9, 9), true)).is_empty());
        assert!(matches!(
            mouse_changes(&down, &mouse((7, 8), false))[..],
            [InputEvent::MouseUp {
                button: Button::Left,
                pos: Some((7, 8))
            }]
        ));
    }

    #[test]
    fn keys_are_reported_when_they_change() {
        use Keycode::{A, B};
        assert!(key_changes(&[A], &[A]).is_empty());
        assert!(matches!(
            key_changes(&[A], &[B])[..],
            [InputEvent::KeyDown(B), InputEvent::KeyUp(A)]
        ));
    }

    /// A second recording in the same run used to be refused (issue #19).
    #[test]
    fn listening_can_start_again() {
        if DeviceState::checked_new().is_none() {
            return; // no display, or no permission: nothing to listen to
        }
        for _ in 0..3 {
            let (tx, rx) = channel();
            let handle = DeviceQueryBackend.start(tx, Lang::En).expect("listening");
            drop(handle);
            // The thread is over: nothing is read between two recordings.
            assert!(rx.iter().next().is_none());
        }
    }
}
