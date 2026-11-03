//! System appearance and accessibility theme preferences.

/// The operating system's preferred light or dark appearance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Appearance {
    /// Light mode.
    #[default]
    Light,
    /// Dark mode.
    Dark,
}

/// System-wide theme and accessibility preferences reported by the host.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SystemTheme {
    /// Preferred light or dark appearance.
    pub appearance: Appearance,
    /// Optional OS accent color as sRGB RGBA8 bytes.
    pub accent_color: Option<[u8; 4]>,
    /// Whether the user prefers reduced motion animations.
    pub reduced_motion: bool,
}
