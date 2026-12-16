//! One backend for the session, including builds without the web launcher.

/// Compatibility of the installed-app workspace protocol.
pub const DESKTOP_API_VERSION: &str = "1.0";

#[cfg(all(feature = "web", target_arch = "wasm32"))]
#[path = "browser/mod.rs"]
pub mod web;

#[cfg(feature = "launcher")]
pub use idea2crate_virtual_desktop_macros::wasm_bindgen;

#[cfg(all(feature = "launcher", target_arch = "wasm32"))]
#[doc(hidden)]
pub mod __private {
    pub use crate::web::startup::launch_from_page;
    pub use crate::web::worker_app::WorkerApp;
    pub use {js_sys, wasm_bindgen, wasm_bindgen_futures};
}

#[cfg(all(feature = "launcher", target_arch = "wasm32"))]
pub(crate) use web::{
    surface::{Surface, capture, write_clipboard},
    viewports::{drawing_child, pointer, tooltip},
};

#[cfg(not(all(feature = "launcher", target_arch = "wasm32")))]
mod local;
#[cfg(not(all(feature = "launcher", target_arch = "wasm32")))]
pub(crate) use local::*;
