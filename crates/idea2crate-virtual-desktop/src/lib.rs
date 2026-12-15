//! Attach browser observations to an existing egui interface without replacing it.
//! Native services and application fixtures remain the application's responsibility.
use egui::{ColorImage, Context};
use std::sync::Arc;

pub mod desktop;
mod observe;
mod platform;
pub use observe::{Control, ControlRole, PointerSnapshot, Snapshot, WindowSnapshot};
pub use platform::*;

pub const PROTOCOL_VERSION: u32 = 2;

/// One observer and in-memory test environment per egui context.
#[derive(Clone)]
pub struct BrowserSession(Arc<egui::mutex::Mutex<State>>);

#[derive(Default)]
struct State {
    surface: platform::Surface,
    snapshot: Snapshot,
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
        match &self.0.lock().surface.clipboard {
            Some(Clipboard::Image(image)) => Some(image.clone()),
            _ => None,
        }
    }
    pub fn set_image(&self, image: Option<Arc<ColorImage>>) {
        self.set_clipboard(image.map(Clipboard::Image));
    }
    /// Read the text in this context's local test clipboard.
    pub fn text(&self) -> Option<String> {
        match &self.0.lock().surface.clipboard {
            Some(Clipboard::Text(text)) => Some(text.clone()),
            _ => None,
        }
    }
    fn paste_event(&self) -> Option<egui::Event> {
        match self.0.lock().surface.clipboard.as_ref()? {
            Clipboard::Image(image) => Some(egui::Event::PasteImage(image.clone())),
            Clipboard::Text(text) => Some(egui::Event::Paste(text.clone())),
        }
    }
    pub fn set_text(&self, text: String) {
        self.set_clipboard(Some(Clipboard::Text(text)));
    }
    fn set_clipboard(&self, clipboard: Option<Clipboard>) {
        platform::write_clipboard(self, clipboard);
    }
    pub fn snapshot(&self) -> Snapshot {
        self.0.lock().snapshot.clone()
    }
}
