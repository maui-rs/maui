#![cfg(all(
    any(target_os = "linux", target_os = "freebsd"),
    not(target_env = "ohos")
))]
#![doc = include_str!("../README.md")]

mod linux;

pub use linux::{current_platform, linux_platform};
