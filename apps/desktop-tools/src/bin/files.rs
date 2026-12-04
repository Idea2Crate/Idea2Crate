#![cfg_attr(target_arch = "wasm32", no_main)]

#[cfg(target_arch = "wasm32")]
#[idea2crate_virtual_desktop::wasm_bindgen]
fn create_app() -> eframe::AppCreator<'static> {
    Box::new(|_| Ok(Box::new(virtual_desktop_tools::Files::default())))
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {}
