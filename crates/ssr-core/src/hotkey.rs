//! The capture key, kept from the application in front (Windows).
//!
//! An application that gets a key closes the tooltip it shows: a browser at
//! once, File Explorer in a fade. The screenshot came after, without the
//! tooltip it was pressed for. As a hot key of the system, the key reaches no
//! window while the recording lasts, so what is shown stays shown. Our reading
//! of the keyboard still sees it go down, and that is what takes the
//! screenshot, as on the other systems.
//!
//! Elsewhere the key is only read.

#[cfg(target_os = "windows")]
pub use windows::TakenKey;

/// The key is ours as long as this lives. Never made on this system.
#[cfg(not(target_os = "windows"))]
pub struct TakenKey;

#[cfg(not(target_os = "windows"))]
impl TakenKey {
    /// Always `None`: the key is only read.
    pub fn take(_virtual_key: u32) -> Option<Self> {
        None
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use std::sync::mpsc::channel;
    use std::thread::JoinHandle;

    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetMessageW, PostThreadMessageW, MSG, WM_QUIT,
    };

    /// Our hot key among those of its thread.
    const ID: i32 = 1;

    /// The key is ours as long as this lives: no window gets it.
    pub struct TakenKey {
        thread_id: u32,
        thread: Option<JoinHandle<()>>,
    }

    impl TakenKey {
        /// `None` when Windows refuses: another program has this hot key
        /// already, and then no window gets the key either.
        pub fn take(virtual_key: u32) -> Option<Self> {
            let (answer, taken) = channel();
            // A hot key belongs to the thread that asks for it, and lasts as
            // long as that thread does.
            let thread = std::thread::Builder::new()
                .name("ssr-hotkey".into())
                .spawn(move || {
                    // SAFETY: plain Win32 calls; `message` is a place for the
                    // result of `GetMessageW`.
                    unsafe {
                        let ours =
                            RegisterHotKey(std::ptr::null_mut(), ID, MOD_NOREPEAT, virtual_key)
                                != 0;
                        let _ = answer.send(ours.then(|| GetCurrentThreadId()));
                        if !ours {
                            return;
                        }
                        // Each press comes here as a message and goes no
                        // further. `WM_QUIT`, sent when the recording ends,
                        // makes `GetMessageW` return 0.
                        let mut message: MSG = std::mem::zeroed();
                        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {}
                        UnregisterHotKey(std::ptr::null_mut(), ID);
                    }
                })
                .ok()?;
            let Some(thread_id) = taken.recv().ok().flatten() else {
                let _ = thread.join();
                return None;
            };
            Some(Self {
                thread_id,
                thread: Some(thread),
            })
        }
    }

    impl Drop for TakenKey {
        fn drop(&mut self) {
            // SAFETY: a message for a thread of ours, which has its queue
            // since it asked for the hot key.
            let told = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) != 0 };
            // (not told, it would never end: the key is given back with the
            // program then)
            if let (true, Some(thread)) = (told, self.thread.take()) {
                let _ = thread.join();
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// F24: no keyboard has it, so no program of the test machine either.
        const KEY: u32 = 0x87;

        /// One recording after the other takes the key again, and two at once
        /// cannot have it both.
        #[test]
        fn the_key_is_given_back_when_the_recording_ends() {
            let Some(first) = TakenKey::take(KEY) else {
                return; // no desktop (a service, a remote shell): no hot keys
            };
            assert!(TakenKey::take(KEY).is_none(), "taken twice");
            drop(first);
            let again = TakenKey::take(KEY).expect("the key was given back");
            drop(again);
        }
    }
}
