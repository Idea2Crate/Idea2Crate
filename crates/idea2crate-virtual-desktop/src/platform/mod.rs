//! One backend for the session, including builds without the web launcher.
#[cfg(all(feature = "launcher", target_arch = "wasm32"))]
pub(crate) use crate::web::{
    surface::{Surface, capture, write_clipboard},
    viewports::{drawing_child, pointer},
};

#[cfg(not(all(feature = "launcher", target_arch = "wasm32")))]
mod local;
#[cfg(not(all(feature = "launcher", target_arch = "wasm32")))]
pub(crate) use local::*;
