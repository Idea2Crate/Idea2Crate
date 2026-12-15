//! The UI and file worker use the same backend for selection and wakeups.
#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(not(target_arch = "wasm32"))]
mod native;

#[cfg(target_arch = "wasm32")]
pub(super) use browser::{Dialog, repaint_after_job};
#[cfg(not(target_arch = "wasm32"))]
pub(super) use native::{Dialog, repaint_after_job};
