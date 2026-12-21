//! Shared fixtures for platform tests and benchmarks. Keep paths relative to
//! this crate so tests also work when Cargo extracts each package separately.

pub const APP_ICON_PNG: &[u8] = include_bytes!("../examples/image/app-icon.png");
pub const COLOR_FONT: &[u8] = include_bytes!("../test_fonts/MauiTestColor.ttf");
pub const COLOR_V1_FONT: &[u8] = include_bytes!("../test_fonts/MauiTestColorV1.ttf");
pub const FALLBACK_BOLD: &[u8] = include_bytes!("../test_fonts/MauiTestFallback-Bold.ttf");
pub const FALLBACK_REGULAR: &[u8] = include_bytes!("../test_fonts/MauiTestFallback-Regular.ttf");
pub const FEATURES_FONT: &[u8] = include_bytes!("../test_fonts/MauiTestFeatures.ttf");
pub const FORMAT_13_FONT: &[u8] = include_bytes!("../test_fonts/MauiTestFormat13.ttf");
pub const IBM_PLEX: &[u8] = include_bytes!("../assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf");
pub const IBM_PLEX_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/ibm-plex-sans/IBMPlexSans-Italic.ttf");
pub const IBM_PLEX_SEMIBOLD: &[u8] =
    include_bytes!("../assets/fonts/ibm-plex-sans/IBMPlexSans-SemiBold.ttf");
pub const LILEX: &[u8] = include_bytes!("../assets/fonts/lilex/Lilex-Regular.ttf");
pub const LILEX_BOLD: &[u8] = include_bytes!("../assets/fonts/lilex/Lilex-Bold.ttf");
pub const LILEX_ITALIC: &[u8] = include_bytes!("../assets/fonts/lilex/Lilex-Italic.ttf");
pub const NOTO_ARABIC: &[u8] = include_bytes!("../test_fonts/noto/NotoSansArabic-Regular.ttf");
pub const NOTO_HEBREW: &[u8] = include_bytes!("../test_fonts/noto/NotoSansHebrew-Regular.ttf");
pub const VARIABLE_FONT: &[u8] = include_bytes!("../test_fonts/MauiTestVariable.ttf");
pub const WEIGHT_AXIS_FONT: &[u8] = include_bytes!("../test_fonts/MauiTestWeightAxis.ttf");
pub const WITHOUT_M_FONT: &[u8] = include_bytes!("../test_fonts/MauiTestWithoutM.ttf");

// The mmap test needs a file on disk in addition to the embedded bytes.
pub const VARIABLE_FONT_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/test_fonts/MauiTestVariable.ttf"
);
