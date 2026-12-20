#![cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
//! Metal rendering for MAUI on macOS, iOS, iPadOS and tvOS.

mod metal_atlas;
mod metal_renderer;

pub use metal_renderer::*;
