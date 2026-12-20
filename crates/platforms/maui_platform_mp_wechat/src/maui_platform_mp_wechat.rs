#![doc = include_str!("../README.md")]

/// Minimum WeChat base library supported by the MAUI runtime.
pub const MIN_VERSION: &str = "3.7.1";
pub const WASM_TARGET: &str = "wasm32-wasip1";

#[cfg(feature = "runtime")]
mod http;
#[cfg(feature = "runtime")]
mod page;
#[cfg(feature = "runtime")]
mod platform;
#[cfg(feature = "runtime")]
mod session;
#[cfg(feature = "runtime")]
mod text;
#[cfg(feature = "runtime")]
pub use page::*;
#[cfg(feature = "runtime")]
#[doc(hidden)]
pub use session::Session;
#[cfg(all(feature = "runtime", target_arch = "wasm32", target_os = "wasi"))]
mod wasm;

/// Build-time host files are embedded in the platform crate for Cargo packaging.
#[cfg(not(target_family = "wasm"))]
pub const RUNTIME: &[(&str, &str)] = &[
    ("webgl.js", maui_renderer_webgl::RUNTIME),
    ("page.js", include_str!("../runtime/page.js")),
    ("wasi.js", include_str!("../runtime/wasi.js")),
];

/// Package-relative page path, without a leading slash or query.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Route(String);

impl Route {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Check a path from app.json or the page host.
    pub fn parse(path: String) -> Result<Self, &'static str> {
        if path.split('/').all(|p| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
        }) {
            Ok(Self(path))
        } else {
            Err("invalid WeChat page route")
        }
    }
}
