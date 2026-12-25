//! Runtime identity of the host operating system and application target.
//!
//! Host conventions are independent of the backend delivering the application:
//! a browser on macOS follows Mac keyboard conventions without native Mac APIs.
//! Backends provide this identity; consumers read it through the application.

/// The host operating system and the kind of application delivering the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlatformInfo {
    /// The operating system whose input conventions the application follows.
    pub os: OperatingSystem,
    /// How the application is delivered, independently of its host OS.
    pub target: PlatformTarget,
}

/// The host operating system, including when the application runs in a browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OperatingSystem {
    /// Apple's desktop operating system.
    Mac,
    /// Microsoft Windows.
    Windows,
    /// Linux, including browser hosts running ChromeOS.
    Linux,
    /// FreeBSD.
    FreeBsd,
    /// iOS and iPadOS.
    Ios,
    /// Apple TV.
    Tvos,
    /// Apple Watch.
    Watchos,
    /// Android.
    Android,
    /// HarmonyOS and OpenHarmony.
    Ohos,
    /// The backend could not identify the host operating system.
    Unknown,
}

/// The kind of application delivering the UI, independently of its host OS.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlatformTarget {
    /// A native application, including headless execution.
    Native,
    /// An application running in a browser.
    Web,
    /// A WeChat Mini Program with its own embedded window.
    MpWechat,
}

impl PlatformInfo {
    /// Incoming URLs passed to a desktop process by its launcher. Ordinary
    /// command-line options and Windows drive paths are never URL events.
    #[doc(hidden)]
    pub fn launch_urls(args: impl IntoIterator<Item = std::ffi::OsString>) -> Vec<String> {
        args.into_iter()
            .filter_map(|a| a.into_string().ok())
            .filter(|s| {
                !s.contains(['\\', '\n', '\r'])
                    && url::Url::parse(s).is_ok_and(|u| {
                        u.scheme().len() > 1 && s.starts_with(|c: char| c.is_ascii_alphabetic())
                    })
            })
            .collect()
    }

    /// Whether the host operating system is macOS.
    pub fn is_mac(self) -> bool {
        self.os == OperatingSystem::Mac
    }
}

bitflags::bitflags! {
    /// Native integrations that the current window actually implements.
    /// This query never reads the clipboard or prompts for permission.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct WindowCapabilities: u32 {
        /// Text editing, including marked composition.
        const TEXT_INPUT = 1;
        /// Requesting an on-screen keyboard.
        const SOFT_KEYBOARD = 1 << 1;
        /// Text clipboard reads and writes, subject to user permission.
        const CLIPBOARD = 1 << 2;
        /// System UI and keyboard occlusion.
        const INSETS = 1 << 3;
        /// Native assistive technology can consume the semantics tree.
        const ACCESSIBILITY = 1 << 4;
        /// The OS supplies a back gesture or button.
        const SYSTEM_BACK = 1 << 5;
        /// The application can opt into handling the system back action.
        const BACK_INTERCEPTION = 1 << 6;
        /// Application foreground and background events.
        const APP_LIFECYCLE = 1 << 7;
        /// The host reports memory pressure.
        const MEMORY_WARNING = 1 << 8;
        /// The OS forwards incoming URLs.
        const OPEN_URLS = 1 << 9;
        /// The host reports light and dark appearance.
        const SYSTEM_THEME = 1 << 10;
        /// Keyboard events beyond editing shortcuts.
        const KEYBOARD = 1 << 11;
        /// Multiple top-level application windows.
        const MULTI_WINDOW = 1 << 12;
        /// Native child view composition.
        const NATIVE_VIEW = 1 << 13;
        /// Native host can resize the application window on request.
        const RESIZE = 1 << 14;
        /// The host reports the user's preferred text scale.
        const TEXT_SCALE = 1 << 15;
        /// A host text control submits edits without marked ranges.
        const TEXT_ENTRY = 1 << 16;
        /// Unhandled direction keys move focus between visible tab stops.
        const DIRECTIONAL_FOCUS = 1 << 17;
        /// The host forwards URL arguments on process startup.
        const LAUNCH_URLS = 1 << 18;
        /// An existing application can be reopened by the system.
        const REOPEN = 1 << 19;
        /// System cursor shapes.
        const CURSOR = 1 << 20;
        /// Minimize the current window.
        const MINIMIZE = 1 << 21;
        /// Maximize or restore the current window.
        const MAXIMIZE = 1 << 22;
        /// Enter and exit system fullscreen.
        const FULLSCREEN = 1 << 23;
        /// The host reports a preference for higher contrast.
        const HIGH_CONTRAST = 1 << 24;
        /// The host reports a preference for reduced motion.
        const REDUCE_MOTION = 1 << 25;
        /// A user interface locale is available.
        const LOCALE = 1 << 26;
        /// The host provides an explicit reading direction or a locale to infer it from.
        const LAYOUT_DIRECTION = 1 << 27;
        /// Pointer and touch input can be restricted to a region of this window.
        const INPUT_REGION = 1 << 28;
        /// The app can match system bar icons to the background it draws.
        const SYSTEM_BAR_APPEARANCE = 1 << 29;
        /// The host reports a preference for opaque surfaces.
        const REDUCE_TRANSPARENCY = 1 << 30;
    }
}

impl WindowCapabilities {
    /// Common window services of the desktop backends.
    pub const DESKTOP: Self = Self::TEXT_INPUT
        .union(Self::TEXT_ENTRY)
        .union(Self::CLIPBOARD)
        .union(Self::ACCESSIBILITY)
        .union(Self::KEYBOARD)
        .union(Self::MULTI_WINDOW)
        .union(Self::SYSTEM_THEME)
        .union(Self::RESIZE)
        .union(Self::CURSOR)
        .union(Self::MINIMIZE)
        .union(Self::MAXIMIZE)
        .union(Self::FULLSCREEN);
}

/// Per-window system preferences, independent of screen pixel density.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemPreferences {
    /// User interface language, when reported by the host.
    pub locale: Option<String>,
    /// Direction for logical row order and navigation.
    pub right_to_left: bool,
    /// Requested font size multiplier.
    pub text_scale: f32,
    /// Prefer non-animated transitions.
    pub reduce_motion: bool,
    /// Prefer opaque backgrounds instead of translucent materials.
    pub reduce_transparency: bool,
    /// The user asked for enhanced contrast.
    pub high_contrast: bool,
}

impl Default for SystemPreferences {
    fn default() -> Self {
        Self {
            locale: None,
            right_to_left: false,
            text_scale: 1.,
            reduce_motion: false,
            reduce_transparency: false,
            high_contrast: false,
        }
    }
}

impl SystemPreferences {
    /// Normalize a host locale and infer reading direction when it hasn't been set explicitly.
    pub fn from_locale(locale: Option<String>) -> Self {
        let locale = locale
            .map(|s| s.trim().replace('_', "-"))
            .filter(|s| !s.is_empty() && s != "C" && s != "POSIX");
        let right_to_left = locale.as_deref().is_some_and(|locale| {
            let normalized = locale.to_ascii_lowercase();
            let mut parts = normalized.split('-');
            let language = parts.next().unwrap_or_default();
            // An explicit BCP 47 script overrides the common direction of the language.
            if let Some(script) = parts
                .next()
                .filter(|s| s.len() == 4 && s.bytes().all(|c| c.is_ascii_alphabetic()))
            {
                return matches!(
                    script,
                    "arab" | "hebr" | "thaa" | "nkoo" | "adlm" | "rohg" | "syrc" | "samr" | "mand"
                );
            }
            matches!(
                language,
                "ar" | "fa"
                    | "he"
                    | "iw"
                    | "ur"
                    | "ps"
                    | "yi"
                    | "dv"
                    | "ckb"
                    | "sd"
                    | "ug"
                    | "ks"
                    | "syr"
            )
        });
        Self {
            locale,
            right_to_left,
            ..Self::default()
        }
    }
}

/// Runtime availability of a built-in operation. Permissions are checked on use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityStatus {
    /// The host has yet to report support.
    Pending,
    /// The window has no implementation for at least one requested capability.
    Unsupported,
    /// The host implements the operation but cannot service it right now.
    Inactive,
    /// The integration is available. The underlying operation may still fail.
    Available,
}

/// A consistent view of the integrations and their current availability.
/// Permission checks remain part of the actual operation.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct CapabilityState {
    /// Integrations implemented by this host.
    pub supported: WindowCapabilities,
    /// Supported integrations temporarily blocked by window or host state.
    pub inactive: WindowCapabilities,
    /// Integrations for which the host has not reported support yet.
    pub pending: WindowCapabilities,
}

impl CapabilityState {
    /// Classify a request for one or more integrations.
    pub fn status(self, requested: WindowCapabilities) -> CapabilityStatus {
        if !(self.supported | self.pending).contains(requested) {
            CapabilityStatus::Unsupported
        } else if self.pending.intersects(requested) {
            CapabilityStatus::Pending
        } else if self.inactive.intersects(requested) {
            CapabilityStatus::Inactive
        } else {
            CapabilityStatus::Available
        }
    }

    pub(crate) fn new(
        supported: WindowCapabilities,
        pending: WindowCapabilities,
        mut inactive: WindowCapabilities,
        active: bool,
    ) -> Self {
        use WindowCapabilities as C;
        if !active {
            inactive |= C::TEXT_ENTRY
                | C::TEXT_INPUT
                | C::SOFT_KEYBOARD
                | C::KEYBOARD
                | C::SYSTEM_BACK
                | C::BACK_INTERCEPTION
                | C::DIRECTIONAL_FOCUS;
        }
        Self {
            supported,
            inactive: inactive & supported,
            pending: pending - supported,
        }
    }
}

#[test]
fn capability_queries_require_all_bits_without_probing_permissions() {
    use WindowCapabilities as C;
    let implemented = CapabilityState::new(
        C::TEXT_ENTRY | C::CLIPBOARD,
        C::INSETS | C::TEXT_ENTRY,
        C::empty(),
        false,
    );
    assert_eq!(implemented.status(C::INSETS), CapabilityStatus::Pending);
    assert_eq!(
        implemented.status(C::INSETS | C::KEYBOARD),
        CapabilityStatus::Unsupported
    );
    assert_eq!(
        implemented.status(C::TEXT_ENTRY | C::CLIPBOARD),
        CapabilityStatus::Inactive
    );
    assert_eq!(
        implemented.status(C::TEXT_INPUT | C::TEXT_ENTRY),
        CapabilityStatus::Unsupported
    );
    assert_eq!(
        implemented.status(C::TEXT_ENTRY),
        CapabilityStatus::Inactive
    );
    assert_eq!(
        implemented.status(C::CLIPBOARD),
        CapabilityStatus::Available
    );
    assert!(SystemPreferences::from_locale(Some("ar_EG".into())).right_to_left);
}

#[test]
fn incoming_urls_ignore_options_paths_and_non_urls() {
    assert_eq!(
        PlatformInfo::launch_urls(
            [
                "--option",
                "C:/tmp",
                "readme",
                "maui://open/file",
                "https://maui.rs"
            ]
            .map(Into::into)
        ),
        ["maui://open/file", "https://maui.rs"]
    );
}

#[test]
fn explicit_locale_scripts_override_the_default_direction() {
    let parse = |s: &str| SystemPreferences::from_locale(Some(s.into()));
    assert!(parse("az_Arab_IR").right_to_left);
    assert!(parse("HE").right_to_left);
    assert!(!parse("ar-Latn").right_to_left);
    assert!(!parse("en-US-u-ca-hebrew").right_to_left);
    assert_eq!(parse("  ").locale, None);
}
