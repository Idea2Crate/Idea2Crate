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
    clipboard: Option<Clipboard>,
    snapshot: Snapshot,
    #[cfg(all(feature = "launcher", target_arch = "wasm32"))]
    hosted: bool,
    #[cfg(all(feature = "launcher", target_arch = "wasm32"))]
    main_window_hidden: bool,
    clipboard_events: Vec<egui::Event>,
}

enum Clipboard {
    Text(String),
    Image(Arc<ColorImage>),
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

    /// Read this context's local test clipboard image without copying its pixels.
    /// Desktop apps receive shared clipboard data through standard egui paste events.
    pub fn image(&self) -> Option<Arc<ColorImage>> {
        match &self.0.lock().clipboard {
            Some(Clipboard::Image(image)) => Some(image.clone()),
            _ => None,
        }
    }
    pub fn set_image(&self, image: Option<Arc<ColorImage>>) {
        self.set_clipboard(image.map(Clipboard::Image));
    }
    /// Read the text in this context's local test clipboard.
    pub fn text(&self) -> Option<String> {
        match &self.0.lock().clipboard {
            Some(Clipboard::Text(text)) => Some(text.clone()),
            _ => None,
        }
    }
    fn paste_event(&self) -> Option<egui::Event> {
        match self.0.lock().clipboard.as_ref()? {
            Clipboard::Image(image) => Some(egui::Event::PasteImage(image.clone())),
            Clipboard::Text(text) => Some(egui::Event::Paste(text.clone())),
        }
    }
    pub fn set_text(&self, text: String) {
        self.set_clipboard(Some(Clipboard::Text(text)));
    }
    fn set_clipboard(&self, clipboard: Option<Clipboard>) {
        let mut state = self.0.lock();
        #[cfg(all(feature = "launcher", target_arch = "wasm32"))]
        if state.hosted {
            drop(state);
            let _ = web::host::write_clipboard(clipboard.as_ref());
            return;
        }
        state.clipboard = clipboard;
    }
    pub fn snapshot(&self) -> Snapshot {
        self.0.lock().snapshot.clone()
    }
}
