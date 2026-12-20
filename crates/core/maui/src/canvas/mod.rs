//! Portable draw commands and retained textures for canvas-based renderers.
//! Each backend consumes the same ordered batches produced by MAUI's scene.
mod atlas;
mod path;
mod scene;
pub use atlas::Atlas;
pub use scene::Frame;
