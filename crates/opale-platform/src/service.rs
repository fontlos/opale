//! Asynchronous, capability-based OS service contracts.

use std::error::Error;
use std::fmt;
use std::path::PathBuf;

/// An error returned by an OS platform service.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceError {
    /// The current platform or host does not support this capability.
    Unsupported,
    /// The user or caller cancelled the operation.
    Cancelled,
    /// The operating system or browser denied permission.
    PermissionDenied,
    /// A platform-specific failure occurred.
    Failed(String),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => write!(f, "platform service is not supported"),
            Self::Cancelled => write!(f, "platform service operation was cancelled"),
            Self::PermissionDenied => write!(f, "platform service permission denied"),
            Self::Failed(message) => write!(f, "platform service failed: {message}"),
        }
    }
}

impl Error for ServiceError {}

/// Completion callback delivered when an async platform service call finishes.
///
/// Callbacks are `Send + 'static` so native desktop portals, background threads,
/// and async browser APIs can complete work without blocking the UI thread.
pub type ServiceCallback<T> = Box<dyn FnOnce(Result<T, ServiceError>) + Send + 'static>;

/// A file extension filter shown in native file dialogs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFilter {
    /// Human-readable filter label (e.g. `"Images"`).
    pub name: String,
    /// Allowed lowercase extensions without leading dots (e.g. `["png", "jpg"]`).
    pub extensions: Vec<String>,
}

/// Options for opening or saving files through a native file dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileDialogOptions {
    /// Optional dialog title.
    pub title: Option<String>,
    /// Optional starting directory.
    pub initial_directory: Option<PathBuf>,
    /// Optional suggested file name.
    pub default_name: Option<String>,
    /// Optional list of file type filters.
    pub filters: Vec<FileFilter>,
    /// Whether multiple files may be selected (open dialog only).
    pub multiple: bool,
}

/// Asynchronous clipboard capability.
pub trait ClipboardService {
    /// Read plain UTF-8 text from the system clipboard.
    fn read_text(&self, on_complete: ServiceCallback<Option<String>>);

    /// Write plain UTF-8 text to the system clipboard.
    fn write_text(&self, text: String, on_complete: ServiceCallback<()>);
}

/// Asynchronous native file dialog capability.
pub trait FileDialogService {
    /// Show an open-file dialog and return selected paths.
    fn open_file(&self, options: FileDialogOptions, on_complete: ServiceCallback<Vec<PathBuf>>);

    /// Show a save-file dialog and return the chosen destination path.
    fn save_file(&self, options: FileDialogOptions, on_complete: ServiceCallback<Option<PathBuf>>);
}

/// Asynchronous external URL opener capability.
pub trait UrlService {
    /// Open `url` in the system's default browser or handler.
    fn open_url(&self, url: &str, on_complete: ServiceCallback<()>);
}

/// An item displayed in a system tray context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayMenuItem {
    /// Application-defined item identifier.
    pub id: u64,
    /// Visible menu label.
    pub label: String,
    /// Whether the item can be activated.
    pub enabled: bool,
}

/// Optional desktop system tray capability.
pub trait TrayService {
    /// Update the tray icon hover tooltip.
    fn set_tooltip(&self, tooltip: Option<&str>) -> Result<(), ServiceError>;

    /// Replace the tray context menu entries.
    fn set_menu(&self, items: &[TrayMenuItem]) -> Result<(), ServiceError>;
}

/// Capability hub exposing optional OS services provided by a host.
///
/// Every capability defaults to `None` so headless test hosts, mobile shells,
/// and sandboxed web targets can omit unsupported desktop services cleanly.
pub trait PlatformServices {
    /// Access the clipboard service, if supported.
    fn clipboard(&self) -> Option<&dyn ClipboardService> {
        None
    }

    /// Access the native file dialog service, if supported.
    fn file_dialog(&self) -> Option<&dyn FileDialogService> {
        None
    }

    /// Access the external URL opener, if supported.
    fn url(&self) -> Option<&dyn UrlService> {
        None
    }

    /// Access the system tray service, if supported.
    fn tray(&self) -> Option<&dyn TrayService> {
        None
    }
}

/// A default [`PlatformServices`] implementation with no capabilities enabled.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopPlatformServices;

impl PlatformServices for NoopPlatformServices {}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    struct MockClipboard(Mutex<Option<String>>);

    impl ClipboardService for MockClipboard {
        fn read_text(&self, on_complete: ServiceCallback<Option<String>>) {
            let value = self.0.lock().expect("lock should not be poisoned").clone();
            on_complete(Ok(value));
        }

        fn write_text(&self, text: String, on_complete: ServiceCallback<()>) {
            *self.0.lock().expect("lock should not be poisoned") = Some(text);
            on_complete(Ok(()));
        }
    }

    struct MockServices {
        clipboard: MockClipboard,
    }

    impl PlatformServices for MockServices {
        fn clipboard(&self) -> Option<&dyn ClipboardService> {
            Some(&self.clipboard)
        }
    }

    #[test]
    fn noop_services_report_all_capabilities_absent() {
        let services: &dyn PlatformServices = &NoopPlatformServices;
        assert!(services.clipboard().is_none());
        assert!(services.file_dialog().is_none());
        assert!(services.url().is_none());
        assert!(services.tray().is_none());
    }

    #[test]
    fn async_clipboard_service_completes_through_callback() {
        let services = MockServices {
            clipboard: MockClipboard(Mutex::new(None)),
        };
        let clipboard = services.clipboard().expect("mock clipboard exists");

        let write_ok = Arc::new(Mutex::new(false));
        let write_flag = Arc::clone(&write_ok);
        clipboard.write_text(
            "hello opale".to_owned(),
            Box::new(move |res| {
                *write_flag.lock().expect("lock ok") = res.is_ok();
            }),
        );
        assert!(*write_ok.lock().expect("lock ok"));

        let read_value = Arc::new(Mutex::new(None));
        let read_slot = Arc::clone(&read_value);
        clipboard.read_text(Box::new(move |res| {
            *read_slot.lock().expect("lock ok") = res.expect("read should succeed");
        }));
        assert_eq!(
            read_value.lock().expect("lock ok").as_deref(),
            Some("hello opale")
        );
    }

    #[test]
    fn service_error_formats_human_readable_messages() {
        assert_eq!(
            ServiceError::Unsupported.to_string(),
            "platform service is not supported"
        );
        assert_eq!(
            ServiceError::Failed("io".to_owned()).to_string(),
            "platform service failed: io"
        );
    }
}
