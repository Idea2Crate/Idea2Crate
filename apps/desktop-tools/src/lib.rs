#![cfg(target_arch = "wasm32")]

mod files;
mod manager;

pub use files::Files;
pub use manager::Manager;
