//! Browser automation observes state and sends normal DOM mouse/keyboard input.
use crate::{BrowserSession, PROTOCOL_VERSION};
use egui::Context;
use wasm_bindgen::{JsCast, prelude::*};
type ClipboardHandler = Closure<dyn Fn(web_sys::ClipboardEvent)>;

#[cfg(feature = "launcher")]
pub(crate) mod host;
#[cfg(feature = "launcher")]
mod launcher;
#[cfg(feature = "launcher")]
pub(crate) use host::DesktopLayer;
#[cfg(feature = "launcher")]
pub(crate) use host::capture_workspace;
#[cfg(feature = "launcher")]
pub use host::{
    DesktopInfo, DesktopSettings, DesktopTask, InstalledApplication, ScreenCaptureApplication,
    ScreenCapturePermission,
};
#[cfg(feature = "launcher")]
pub use launcher::{WebApp, launch, launch_on};
#[cfg(feature = "launcher")]
pub(crate) mod startup;
#[cfg(feature = "launcher")]
pub(crate) mod surface;
#[cfg(feature = "launcher")]
pub(crate) mod viewports;
#[cfg(feature = "launcher")]
pub(crate) mod worker_app;
#[cfg(feature = "launcher")]
mod worker_glyphs;

fn available_document() -> Result<web_sys::Document, JsValue> {
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("window unavailable"))?;
    if js_sys::Reflect::has(&window, &"idea2crateVirtualDesktop".into())? {
        return Err(JsValue::from_str(
            "this page already has a Virtual Desktop bridge",
        ));
    }
    window
        .document()
        .ok_or_else(|| JsValue::from_str("document unavailable"))
}

/// Owns `window.idea2crateVirtualDesktop` for this page. Dropping it removes the bridge.
pub struct AgentBridge {
    _snapshot: Closure<dyn Fn() -> JsValue>,
    document: web_sys::Document,
    key: Closure<dyn Fn(web_sys::KeyboardEvent)>,
    clipboard: Vec<(&'static str, ClipboardHandler)>,
    object: js_sys::Object,
}

#[derive(Default)]
struct Reset {
    generation: u32,
    callback: Option<js_sys::Function>,
}

impl AgentBridge {
    pub fn install(ctx: &Context, sandbox: &BrowserSession) -> Result<Self, JsValue> {
        Self::install_for(ctx, sandbox, Reset::default())
    }

    fn install_for(ctx: &Context, sandbox: &BrowserSession, reset: Reset) -> Result<Self, JsValue> {
        let document = available_document()?;
        let observed = sandbox.clone();
        let snapshot = Closure::wrap(Box::new(move || {
            let json = serde_json::to_string(&observed.0.lock().snapshot);
            json.ok()
                .and_then(|json| js_sys::JSON::parse(&json).ok())
                .unwrap_or(JsValue::NULL)
        }) as Box<dyn Fn() -> JsValue>);
        let bridge = js_sys::Object::new();
        js_sys::Reflect::set(&bridge, &"version".into(), &JsValue::from(PROTOCOL_VERSION))?;
        js_sys::Reflect::set(
            &bridge,
            &"snapshot".into(),
            snapshot.as_ref().unchecked_ref(),
        )?;
        {
            let mut state = sandbox.0.lock();
            state.snapshot.reset_supported = reset.callback.is_some();
            state.snapshot.generation = reset.generation;
        }
        if let Some(callback) = reset.callback {
            js_sys::Reflect::set(&bridge, &"reset".into(), &callback)?;
        }
        let focused = ctx.clone();
        let key = Closure::wrap(Box::new(move |event: web_sys::KeyboardEvent| {
            if focused.input(|input| input.focused)
                && (event.ctrl_key() || event.meta_key())
                && !event.alt_key()
                && !event.shift_key()
                && matches!(event.key().to_ascii_lowercase().as_str(), "c" | "x" | "v")
            {
                // Let eframe receive the key, while preventing OS clipboard access.
                event.prevent_default();
            }
        }) as Box<dyn Fn(web_sys::KeyboardEvent)>);
        let mut bridge = Self {
            _snapshot: snapshot,
            document,
            key,
            clipboard: Vec::new(),
            object: js_sys::Object::freeze(&bridge),
        };
        bridge.document.add_event_listener_with_callback_and_bool(
            "keydown",
            bridge.key.as_ref().unchecked_ref(),
            true,
        )?;
        for name in ["copy", "cut", "paste"] {
            let host = sandbox.clone();
            let focused = ctx.clone();
            let handler = Closure::wrap(Box::new(move |event: web_sys::ClipboardEvent| {
                if !focused.input(|input| input.focused) {
                    return;
                }
                event.prevent_default();
                event.stop_immediate_propagation();
                let input = match name {
                    "copy" => Some(egui::Event::Copy),
                    "cut" => Some(egui::Event::Cut),
                    _ => host.paste_event(),
                };
                if let Some(input) = input {
                    host.0.lock().clipboard_events.push(input);
                    focused.request_repaint();
                }
            }) as Box<dyn Fn(web_sys::ClipboardEvent)>);
            bridge.document.add_event_listener_with_callback_and_bool(
                name,
                handler.as_ref().unchecked_ref(),
                true,
            )?;
            bridge.clipboard.push((name, handler));
        }
        let window = web_sys::window().ok_or_else(|| JsValue::from_str("window unavailable"))?;
        js_sys::Reflect::set(&window, &"idea2crateVirtualDesktop".into(), &bridge.object)?;
        Ok(bridge)
    }
}
impl Drop for AgentBridge {
    fn drop(&mut self) {
        let _ = self.document.remove_event_listener_with_callback_and_bool(
            "keydown",
            self.key.as_ref().unchecked_ref(),
            true,
        );
        for (name, handler) in &self.clipboard {
            let _ = self.document.remove_event_listener_with_callback_and_bool(
                name,
                handler.as_ref().unchecked_ref(),
                true,
            );
        }
        if let Some(window) = web_sys::window()
            && js_sys::Reflect::get(&window, &"idea2crateVirtualDesktop".into())
                .ok()
                .as_ref()
                == Some(self.object.as_ref())
        {
            let _ = js_sys::Reflect::delete_property(&window, &"idea2crateVirtualDesktop".into());
        }
    }
}
