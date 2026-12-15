//! App-side commands and requests for the desktop host.
use crate::{
    BrowserSession, Clipboard,
    desktop::{CapturedDesktop, Desktop},
};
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
    pub(crate) mouse_passthrough: bool,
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

pub(super) fn command(ctx: &egui::Context, desktop: &Desktop, data: &JsValue) {
    match value(data, "type").as_deref() {
        Some("show") => {
            super::viewports::focus_from_desktop(ctx, None);
            desktop.show_main_window(ctx);
        }
        Some("focus") => {
            if let Some(id) = value(data, "window").and_then(|id| id.parse().ok()) {
                super::viewports::focus_from_desktop(ctx, Some(id));
                Desktop::activate_window(ctx, id);
            }
        }
        Some("applications-changed") => {
            ctx.data_mut(|state| {
                state.insert_temp(egui::Id::unique("desktop-applications-changed"), true)
            });
            ctx.request_repaint();
        }
        Some("open-file") => {
            if let Some(path) = value(data, "path") {
                ctx.data_mut(|state| {
                    state
                        .get_temp_mut_or_default::<Vec<egui::DroppedFileHandle>>(egui::Id::unique(
                            OPEN_FILES,
                        ))
                        .push(Arc::new(WorkspaceFile(path.into())));
                });
                ctx.request_repaint();
            }
        }
        Some("system-appearance") => {
            let theme = match value(data, "theme").as_deref() {
                Some("light") => egui::Theme::Light,
                Some("dark") => egui::Theme::Dark,
                _ => return,
            };
            ctx.data_mut(|state| state.insert_temp(egui::Id::unique(SYSTEM_APPEARANCE), theme));
            ctx.request_repaint();
        }
        Some("render-capture") => {
            if let Some(id) = value(data, "id") {
                ctx.request_screenshot(move |image| {
                    let _ = post(
                        "capture-frame",
                        image_fields(&image).into_iter().chain([("id", id.into())]),
                    );
                });
            }
        }
        _ => {}
    }
}

fn object(fields: impl IntoIterator<Item = (&'static str, JsValue)>) -> Result<Object, JsValue> {
    let object = Object::new();
    for (key, value) in fields {
        Reflect::set(&object, &key.into(), &value)?;
    }
    Ok(object)
}

fn post(
    kind: &str,
    fields: impl IntoIterator<Item = (&'static str, JsValue)>,
) -> Result<(), JsValue> {
    let message = object([("type", kind.into())].into_iter().chain(fields))?;
    let global = js_sys::global();
    Reflect::get(&global, &"postMessage".into())?
        .dyn_into::<Function>()?
        .call1(&global, &message)?;
    Ok(())
}

fn image_fields(image: &egui::ColorImage) -> [(&'static str, JsValue); 3] {
    let bytes = image
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, a]| {
            egui::Color32::from_rgba_premultiplied(r, g, b, a).to_srgba_unmultiplied()
        })
        .collect::<Vec<_>>();
    [
        ("width", JsValue::from_f64(image.width() as f64)),
        ("height", JsValue::from_f64(image.height() as f64)),
        ("pixels", Uint8Array::from(bytes.as_slice()).into()),
    ]
}

pub(crate) fn write_clipboard(clipboard: Option<&Clipboard>) -> Result<(), JsValue> {
    let value = match clipboard {
        Some(Clipboard::Text(text)) => JsValue::from_str(text),
        Some(Clipboard::Image(image)) => object(image_fields(image))?.into(),
        None => JsValue::NULL,
    };
    post("clipboard-write", [("value", value)])
}

pub(super) fn request_paste(
    session: &BrowserSession,
    viewport: egui::ViewportId,
) -> Option<egui::Event> {
    if !session.0.lock().surface.hosted {
        return session.paste_event();
    }
    let _ = post(
        "clipboard-read",
        [("viewport", viewport.0.value().to_string().into())],
    );
    None
}

pub(super) fn paste_event(value: JsValue) -> Option<egui::Event> {
    value
        .as_string()
        .map(egui::Event::Paste)
        .or_else(|| decode_image(&value, usize::MAX).map(egui::Event::PasteImage))
}

fn decode_image(value: &JsValue, max_side: usize) -> Option<Arc<egui::ColorImage>> {
    let dimension = |key: &str| {
        let value = Reflect::get(value, &key.into()).ok()?.as_f64()?;
        (value >= 1.0 && value <= max_side as f64 && value.fract() == 0.0).then_some(value as usize)
    };
    let size = [dimension("width")?, dimension("height")?];
    let pixels = Reflect::get(value, &"pixels".into())
        .ok()?
        .dyn_into::<Uint8Array>()
        .ok()?;
    let length = size[0].checked_mul(size[1])?.checked_mul(4)?;
    (length == pixels.length() as usize).then(|| {
        Arc::new(egui::ColorImage::from_rgba_unmultiplied(
            size,
            &pixels.to_vec(),
        ))
    })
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
    let global = js_sys::global();
    let bridge =
        Reflect::get(global.as_ref(), &"sandboxCaptureDesktop".into())?.dyn_into::<Function>()?;
    let result = JsFuture::from(Promise::resolve(&bridge.call0(&JsValue::UNDEFINED)?)).await?;
    let pixels = decode_image(&result, ctx.input(|input| input.max_texture_side))
        .ok_or("invalid desktop capture")?;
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
    Ok(CapturedDesktop { pixels, windows })
}

pub(super) fn publish_icon(icon: Option<&egui::IconData>) -> Result<(), JsValue> {
    let Some(icon) = icon else {
        return post("app-icon", []);
    };
    const MAX_SIDE: u32 = 512;
    let (width, height) = (icon.width, icon.height);
    if !(1..=MAX_SIDE).contains(&width)
        || !(1..=MAX_SIDE).contains(&height)
        || icon.rgba.len() != (width * height * 4) as usize
    {
        return Ok(());
    }
    post(
        "app-icon",
        [
            ("width", width.into()),
            ("height", height.into()),
            ("rgba", Uint8Array::from(icon.rgba.as_slice()).into()),
        ],
    )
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
    /// Read the page's system clipboard setting, if supported by the browser.
    pub async fn system_clipboard() -> Result<Option<bool>, JsValue> {
        let value = Self::request("system-clipboard", None).await?;
        Ok(value.parse().ok())
    }

    /// Connect or disconnect the page from the system clipboard.
    pub async fn set_system_clipboard(connected: bool) -> Result<Option<bool>, JsValue> {
        let value = Self::request(
            "system-clipboard",
            Some(if connected { "true" } else { "false" }),
        )
        .await?;
        Ok(value.parse().ok())
    }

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

    pub async fn pick_wallpaper() -> Result<Option<String>, JsValue> {
        let selected = Self::request("pick-wallpaper", None).await?;
        Ok((!selected.is_empty()).then_some(selected))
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
        let bridge = Reflect::get(&js_sys::global(), &"sandboxDesktopSettings".into())?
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
