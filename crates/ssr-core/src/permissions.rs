//! What the system must allow before a recording is complete. Only macOS asks
//! the user: elsewhere everything is allowed (Wayland asks through its portal
//! when the recording starts).

/// What the system allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permissions {
    /// The pictures of the other windows. Without it they show the desktop.
    pub screen: bool,
    /// The text typed in the other applications. The clicks take no permission.
    pub typing: bool,
}

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn CGPreflightListenEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
}

impl Permissions {
    pub const ALL: Self = Self {
        screen: true,
        typing: true,
    };

    #[cfg(not(target_os = "macos"))]
    pub fn get() -> Self {
        Self::ALL
    }

    #[cfg(target_os = "macos")]
    pub fn get() -> Self {
        // SAFETY: queries without arguments.
        unsafe {
            Self {
                screen: CGPreflightScreenCaptureAccess(),
                typing: CGPreflightListenEventAccess(),
            }
        }
    }

    /// What is allowed; macOS asks the user for the rest, and puts the
    /// application in the lists of its settings.
    pub fn ask() -> Self {
        let allowed = Self::get();
        #[cfg(target_os = "macos")]
        // SAFETY: calls without arguments; the user answers later.
        unsafe {
            if !allowed.screen {
                CGRequestScreenCaptureAccess();
            }
            if !allowed.typing {
                CGRequestListenEventAccess();
            }
        }
        allowed
    }
}
