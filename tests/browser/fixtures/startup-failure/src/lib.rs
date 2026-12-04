//! Browser regression fixture for a failing application constructor.
#![cfg(target_arch = "wasm32")]

use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(inline_js = "export function failure_prefix() { return 'fixture '; }")]
extern "C" {
    fn failure_prefix() -> String;
}

#[wasm_bindgen(module = "/js/nested/failure.mjs")]
extern "C" {
    fn failure_suffix() -> String;
}

#[idea2crate_virtual_desktop::wasm_bindgen]
fn create_app() -> eframe::AppCreator<'static> {
    Box::new(|_| Err(format!("{}{}", failure_prefix(), failure_suffix()).into()))
}
