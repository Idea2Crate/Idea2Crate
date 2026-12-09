//! Attach browser observations to an existing egui interface without replacing it.
//! Native services and application fixtures remain the application's responsibility.
use egui::{ColorImage, Context};
use std::sync::Arc;

pub mod desktop;
mod observe;
pub use observe::{Control, ControlRole, PointerSnapshot, Snapshot, WindowSnapshot};
pub const PROTOCOL_VERSION: u32 = 2;
/// Compatibility of the installed-app workspace protocol.
pub const DESKTOP_API_VERSION: &str = "1.0";
#[cfg(all(feature = "web", target_arch = "wasm32"))]
#[path = "platform/browser/mod.rs"]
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

/// One observer and in-memory test environment per egui context.
#[derive(Clone)]
pub struct BrowserSession(Arc<egui::mutex::Mutex<State>>);

#[derive(Default)]
struct State {
    image: Option<Arc<ColorImage>>,
    text: Option<String>,
    snapshot: Snapshot,
    #[cfg(all(feature = "launcher", target_arch = "wasm32"))]
    hosted: bool,
    #[cfg(all(feature = "launcher", target_arch = "wasm32"))]
    main_window_hidden: bool,
    clipboard_events: Vec<egui::Event>,
}

impl BrowserSession {
    pub(crate) fn attached(ctx: &Context) -> Option<Self> {
        ctx.with_plugin::<observe::Observer, _>(|plugin| plugin.0.clone())
    }

    /// Attach once or return the existing instance. No per-frame registration is required.
    pub fn install(ctx: &Context) -> Self {
        if let Some(existing) = Self::attached(ctx) {
            return existing;
        }
        let sandbox = Self(Default::default());
        ctx.enable_accesskit();
        ctx.add_plugin(observe::Observer(sandbox.clone()));
        sandbox
    }

    /// Read the immutable clipboard image without copying its pixels.
    pub fn image(&self) -> Option<Arc<ColorImage>> {
        self.0.lock().image.clone()
    }
    pub fn set_image(&self, image: Option<Arc<ColorImage>>) {
        let mut state = self.0.lock();
        state.image = image;
        state.text = None;
    }
    pub fn text(&self) -> Option<String> {
        self.0.lock().text.clone()
    }
    fn paste_event(&self) -> Option<egui::Event> {
        let state = self.0.lock();
        if let Some(image) = &state.image {
            Some(egui::Event::PasteImage(image.clone()))
        } else {
            state.text.clone().map(egui::Event::Paste)
        }
    }
    pub fn set_text(&self, text: String) {
        let mut state = self.0.lock();
        state.text = Some(text);
        state.image = None;
    }
    pub fn snapshot(&self) -> Snapshot {
        self.0.lock().snapshot.clone()
    }
}
