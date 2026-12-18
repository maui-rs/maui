#![doc = include_str!("../README.md")]

mod scene;
pub use scene::{Activation, Scene, SceneError};

#[cfg(feature = "view")]
mod view;
#[cfg(feature = "view")]
pub use view::{BridgeView, UpdateError};
