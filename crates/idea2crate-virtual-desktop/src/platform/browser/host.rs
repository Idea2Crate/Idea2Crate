//! Transport used by the ordinary launcher when the desktop owns the page.
use crate::desktop::{CapturedDesktop, Desktop};
use eframe::egui;
use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use serde::Serialize;
use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, mpsc::SyncSender},
};
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Document, MessageEvent, Window};

const SYSTEM_APPEARANCE: &str = "virtual-desktop-system-appearance";
const OPEN_FILES: &str = "virtual-desktop-open-files";

pub(super) fn apply_system_appearance(ctx: &egui::Context, input: &mut egui::RawInput) {
    if let Some(theme) = ctx.data_mut(|data| data.get_temp(egui::Id::unique(SYSTEM_APPEARANCE))) {
        input.system_theme = Some(theme);
    }
}

pub(super) fn receive_open_files(ctx: &egui::Context, input: &mut egui::RawInput) {
    if let Some(files) = ctx.data_mut(|data| {
        data.remove_temp::<Vec<egui::DroppedFileHandle>>(egui::Id::unique(OPEN_FILES))
    }) {
        input.dropped_files.extend(files);
    }
}

#[derive(Debug)]
struct WorkspaceFile(PathBuf);

impl egui::DroppedFile for WorkspaceFile {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes_async(&self) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, String>> + '_>> {
        Box::pin(async { std::fs::read(self.path()).map_err(|error| error.to_string()) })
    }
}

#[derive(Serialize)]
pub(crate) struct DesktopLayer {
    pub(crate) rect: [f32; 4],
    pub(crate) window: Option<String>,
    pub(crate) title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) window_rect: Option<[f32; 4]>,
}

fn value(object: &JsValue, key: &str) -> Option<String> {
    Reflect::get(object, &JsValue::from_str(key))
        .ok()?
        .as_string()
}

fn parent(window: &Window) -> Option<Window> {
    window.parent().ok().flatten()
}

pub(super) struct Hosted {
    window: Window,
    message: Closure<dyn Fn(MessageEvent)>,
}

impl Hosted {
    pub(super) fn install(
        document: &Document,
        ctx: &egui::Context,
        desktop: &Desktop,
    ) -> Result<Option<Self>, JsValue> {
        let Some(origin) = document
            .query_selector("meta[name='sandbox-host']")?
            .and_then(|element| element.get_attribute("content"))
        else {
            return Ok(None);
        };
        let window = web_sys::window().ok_or("no hosted window")?;
        let ctx_for_input = ctx.clone();
        let desktop_for_input = desktop.clone();
        let source = origin.clone();
        let message = Closure::new(move |event: MessageEvent| {
            if event.origin() != source {
                return;
            }
            match value(&event.data(), "type").as_deref() {
                Some("show") => {
                    super::viewports::focus_from_desktop(&ctx_for_input, None);
                    desktop_for_input.show_main_window(&ctx_for_input);
                }
                Some("focus") => {
                    if let Some(id) = value(&event.data(), "window").and_then(|id| id.parse().ok())
                    {
                        super::viewports::focus_from_desktop(&ctx_for_input, Some(id));
                        Desktop::activate_window(&ctx_for_input, id);
                    }
                }
                Some("applications-changed") => {
                    ctx_for_input.data_mut(|data| {
                        data.insert_temp(egui::Id::unique("desktop-applications-changed"), true);
                    });
                    ctx_for_input.request_repaint();
                }
                Some("open-file") => {
                    if let Some(path) = value(&event.data(), "path") {
                        ctx_for_input.data_mut(|data| {
                            data.get_temp_mut_or_default::<Vec<egui::DroppedFileHandle>>(
                                egui::Id::unique(OPEN_FILES),
                            )
                            .push(Arc::new(WorkspaceFile(path.into())));
                        });
                        ctx_for_input.request_repaint();
                    }
                }
                Some("system-appearance") => {
                    let theme = match value(&event.data(), "theme").as_deref() {
                        Some("light") => egui::Theme::Light,
                        Some("dark") => egui::Theme::Dark,
                        _ => return,
                    };
                    ctx_for_input.data_mut(|data| {
                        data.insert_temp(egui::Id::unique(SYSTEM_APPEARANCE), theme);
                    });
                    ctx_for_input.request_repaint();
                }
                Some("render-capture") => {
                    if let Some(id) = value(&event.data(), "id") {
                        let origin = source.clone();
                        ctx_for_input
                            .request_screenshot(move |pixels| send_pixels(&origin, &id, &pixels));
                    }
                }
                _ => {}
            }
        });
        window.add_event_listener_with_callback("message", message.as_ref().unchecked_ref())?;
        if let Some(parent) = parent(&window) {
            let ready = Object::new();
            Reflect::set(&ready, &"type".into(), &"appearance-ready".into())?;
            let _ = parent.post_message(&ready, &origin);
        }
        desktop.set_hosted();
        ctx.add_plugin(HostOutput {
            desktop: desktop.clone(),
            origin,
            last: String::new(),
        });
        Ok(Some(Self { window, message }))
    }
}

fn send_pixels(origin: &str, id: &str, image: &egui::ColorImage) {
    let Some(parent) = web_sys::window().and_then(|window| parent(&window)) else {
        return;
    };
    let bytes = image
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| {
            egui::Color32::from_rgba_premultiplied(pixel[0], pixel[1], pixel[2], pixel[3])
                .to_srgba_unmultiplied()
        })
        .collect::<Vec<_>>();
    let pixels = Uint8Array::from(bytes.as_slice());
    let message = Object::new();
    for (name, value) in [
        ("type", JsValue::from_str("capture-frame")),
        ("id", JsValue::from_str(id)),
        ("width", JsValue::from_f64(image.width() as f64)),
        ("height", JsValue::from_f64(image.height() as f64)),
        ("pixels", pixels.into()),
    ] {
        let _ = Reflect::set(&message, &JsValue::from_str(name), &value);
    }
    let _ = parent.post_message(&message, origin);
}

pub(crate) fn capture_workspace(ctx: &egui::Context, sender: SyncSender<CapturedDesktop>) {
    let ctx = ctx.clone();
    wasm_bindgen_futures::spawn_local(async move {
        if let Ok(frame) = receive_workspace(&ctx).await {
            let _ = sender.try_send(frame);
        }
        drop(sender);
        ctx.request_repaint();
    });
}

async fn receive_workspace(ctx: &egui::Context) -> Result<CapturedDesktop, JsValue> {
    let window = web_sys::window().ok_or("no hosted window")?;
    let bridge =
        Reflect::get(window.as_ref(), &"sandboxCaptureDesktop".into())?.dyn_into::<Function>()?;
    let result = JsFuture::from(Promise::resolve(&bridge.call0(&JsValue::UNDEFINED)?)).await?;
    let dimension = |key: &str| -> Option<usize> {
        let value = Reflect::get(&result, &JsValue::from_str(key))
            .ok()?
            .as_f64()?;
        (value >= 1.0 && value <= ctx.input(|input| input.max_texture_side) as f64)
            .then_some(value as usize)
    };
    let width = dimension("width").ok_or("invalid capture width")?;
    let height = dimension("height").ok_or("invalid capture height")?;
    let pixels = Reflect::get(&result, &"pixels".into())?
        .dyn_into::<Uint8Array>()?
        .to_vec();
    if pixels.len() != width * height * 4 {
        return Err("invalid capture buffer".into());
    }
    let zoom = ctx.zoom_factor();
    let windows = Array::from(&Reflect::get(&result, &"windows".into())?)
        .iter()
        .filter_map(|value| {
            let rect = Array::from(&value);
            let at = |i| rect.get(i).as_f64().map(|point| point as f32 / zoom);
            Some(egui::Rect::from_min_max(
                egui::pos2(at(0)?, at(1)?),
                egui::pos2(at(2)?, at(3)?),
            ))
        })
        .collect();
    Ok(CapturedDesktop {
        pixels: Arc::new(egui::ColorImage::from_rgba_unmultiplied(
            [width, height],
            &pixels,
        )),
        windows,
    })
}

impl Drop for Hosted {
    fn drop(&mut self) {
        let _ = self
            .window
            .remove_event_listener_with_callback("message", self.message.as_ref().unchecked_ref());
    }
}

struct HostOutput {
    desktop: Desktop,
    origin: String,
    last: String,
}

fn publish_icon(
    parent: &Window,
    origin: &str,
    icon: Option<&egui::IconData>,
) -> Result<(), JsValue> {
    let message = Object::new();
    Reflect::set(&message, &"type".into(), &"app-icon".into())?;
    if let Some(icon) = icon {
        const MAX_SIDE: u32 = 512;
        let (width, height) = (icon.width, icon.height);
        if !(1..=MAX_SIDE).contains(&width)
            || !(1..=MAX_SIDE).contains(&height)
            || icon.rgba.len() != (width * height * 4) as usize
        {
            return Ok(());
        }
        Reflect::set(&message, &"width".into(), &width.into())?;
        Reflect::set(&message, &"height".into(), &height.into())?;
        Reflect::set(
            &message,
            &"rgba".into(),
            &Uint8Array::from(icon.rgba.as_slice()),
        )?;
    }
    parent.post_message(&message, origin)
}

impl egui::plugin::Plugin for HostOutput {
    fn debug_name(&self) -> &'static str {
        "sandbox-desktop-composition"
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        if super::viewports::drawing_child(ctx) {
            return;
        }
        let Some(parent) = web_sys::window().and_then(|window| parent(&window)) else {
            return;
        };
        if let Some(root) = output.viewport_output.get_mut(&egui::ViewportId::ROOT) {
            let mut latest = None;
            root.commands.retain(|command| {
                if let egui::ViewportCommand::Icon(icon) = command {
                    latest = Some(icon.clone());
                    return false;
                }
                true
            });
            if let Some(icon) = latest {
                let _ = publish_icon(&parent, &self.origin, icon.as_deref());
            }
        }
        let layers = self.desktop.composition_layers(ctx);
        let message = serde_json::json!({
            "type": "layers",
            "layers": layers,
            "api": crate::DESKTOP_API_VERSION,
        });
        let text = message.to_string();
        if text == self.last {
            return;
        }
        self.last = text;
        if let Ok(message) = js_sys::JSON::parse(&self.last) {
            let _ = parent.post_message(&message, &self.origin);
        }
    }
}

/// Desktop appearance for apps granted the desktop-settings permission.
pub struct DesktopSettings;

#[derive(serde::Deserialize)]
pub struct DesktopInfo {
    pub version: String,
    pub host_api: String,
    pub applications: Vec<InstalledApplication>,
}

#[derive(serde::Deserialize)]
pub struct InstalledApplication {
    pub app_id: String,
    pub name: String,
    pub app_version: String,
    #[serde(default)]
    pub preinstalled: bool,
}

#[derive(serde::Deserialize)]
pub struct DesktopTask {
    pub app_id: String,
    pub name: String,
    pub windows: usize,
    pub minimized: bool,
}

#[derive(Clone, Copy, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenCapturePermission {
    Ask,
    Allow,
    Deny,
}

#[derive(serde::Deserialize)]
pub struct ScreenCaptureApplication {
    pub app_id: String,
    pub name: String,
    pub permission: ScreenCapturePermission,
}

impl DesktopSettings {
    /// Consume an application or window-list change reported by the desktop.
    pub fn take_application_change(ctx: &egui::Context) -> bool {
        ctx.data_mut(|data| {
            data.remove_temp::<bool>(egui::Id::unique("desktop-applications-changed"))
                .unwrap_or(false)
        })
    }

    /// Read the current wallpaper preset or local image data URL.
    pub async fn wallpaper() -> Result<String, JsValue> {
        Self::request("wallpaper", None).await
    }

    /// Set the wallpaper preset or a PNG, JPEG or WebP data URL for this session.
    pub async fn set_wallpaper(wallpaper: &str) -> Result<(), JsValue> {
        Self::request("wallpaper", Some(wallpaper))
            .await
            .map(|_| ())
    }

    /// Read the current session appearance: system, light or dark.
    pub async fn appearance() -> Result<String, JsValue> {
        Self::request("appearance", None).await
    }

    /// Set the system appearance for this desktop session.
    pub async fn set_appearance(appearance: &str) -> Result<(), JsValue> {
        Self::request("appearance", Some(appearance))
            .await
            .map(|_| ())
    }

    /// Read the host version and installed packages.
    pub async fn info() -> Result<DesktopInfo, JsValue> {
        serde_json::from_str(&Self::request("info", None).await?)
            .map_err(|error| JsValue::from_str(&error.to_string()))
    }

    /// List running apps, including development apps.
    pub async fn tasks() -> Result<Vec<DesktopTask>, JsValue> {
        serde_json::from_str(&Self::request("tasks", None).await?)
            .map_err(|error| JsValue::from_str(&error.to_string()))
    }

    /// Read the desktop page's per-application screen capture permissions.
    pub async fn screen_capture_permissions() -> Result<Vec<ScreenCaptureApplication>, JsValue> {
        serde_json::from_str(&Self::request("screen-capture-permissions", None).await?)
            .map_err(|error| JsValue::from_str(&error.to_string()))
    }

    /// Update the permission for an installed or development app in this page.
    pub async fn set_screen_capture_permission(
        app_id: &str,
        permission: ScreenCapturePermission,
    ) -> Result<Vec<ScreenCaptureApplication>, JsValue> {
        let value = serde_json::json!({ "app_id": app_id, "permission": permission }).to_string();
        serde_json::from_str(&Self::request("screen-capture-permissions", Some(&value)).await?)
            .map_err(|error| JsValue::from_str(&error.to_string()))
    }

    pub async fn open_app(id: &str) -> Result<(), JsValue> {
        Self::request("open", Some(id)).await.map(|_| ())
    }

    /// Open a shared workspace file with the desktop's text editor.
    pub async fn open_file(path: &str) -> Result<(), JsValue> {
        Self::request("open-file", Some(path)).await.map(|_| ())
    }

    pub async fn stop_app(id: &str) -> Result<(), JsValue> {
        Self::request("stop", Some(id)).await.map(|_| ())
    }

    pub async fn install_package() -> Result<(), JsValue> {
        Self::request("install", None).await.map(|_| ())
    }

    /// Ask the desktop to confirm and uninstall a user-installed application.
    pub async fn uninstall(id: &str) -> Result<bool, JsValue> {
        Ok(Self::request("uninstall", Some(id)).await? == "true")
    }

    async fn request(action: &str, value: Option<&str>) -> Result<String, JsValue> {
        let window = web_sys::window().ok_or("desktop settings are unavailable")?;
        let bridge = Reflect::get(window.as_ref(), &"sandboxDesktopSettings".into())?
            .dyn_into::<Function>()
            .map_err(|_| {
                JsValue::from_str("desktop settings are available in the virtual desktop")
            })?;
        let value = value.map_or(JsValue::UNDEFINED, JsValue::from_str);
        let result = bridge.call2(&JsValue::UNDEFINED, &JsValue::from_str(action), &value)?;
        let response = JsFuture::from(Promise::resolve(&result)).await?;
        response
            .as_string()
            .ok_or_else(|| JsValue::from_str("invalid desktop settings response"))
    }
}
