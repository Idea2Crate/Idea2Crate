#![cfg_attr(target_arch = "wasm32", no_main)]

mod app;

/// The application factory is shared by native and browser hosts.
#[cfg_attr(target_arch = "wasm32", idea2crate_virtual_desktop::wasm_bindgen)]
fn create_app() -> eframe::AppCreator<'static> {
    Box::new(|cc| Ok(Box::new(app::Notes::new(cc))))
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    eframe::run_native("Notes", eframe::NativeOptions::default(), create_app())
}
