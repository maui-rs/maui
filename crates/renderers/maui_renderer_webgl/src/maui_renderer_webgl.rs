#![doc = include_str!("../README.md")]

/// Host adapter packaged by the CLI without linking the windowing system.
#[cfg(not(target_family = "wasm"))]
pub const RUNTIME: &str = concat!(
    include_str!("../runtime/paint.js"),
    "\n",
    include_str!("../runtime/shaders.js"),
    "\n",
    include_str!("../runtime/webgl.js"),
    "\n",
    include_str!("../runtime/canvas.js"),
);

#[cfg(feature = "scene")]
mod scene;
#[cfg(feature = "scene")]
pub use scene::Frame;
#[cfg(feature = "scene")]
mod atlas;
#[cfg(feature = "scene")]
pub use atlas::Atlas;
#[cfg(feature = "scene")]
mod path;
