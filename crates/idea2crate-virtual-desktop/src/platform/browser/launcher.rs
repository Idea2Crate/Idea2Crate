//! Run the standard eframe App inside the shared browser desktop.
use super::{AgentBridge, Reset, available_document, viewports::Viewports};
use crate::desktop::Desktop;
use eframe::{App, Frame, egui};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{JsCast, prelude::*};
use web_sys::HtmlCanvasElement;

/// A running browser app. Keep the returned JavaScript object alive until unmount.
/// `destroy()` and the generated `free()` both release renderer and bridge resources.
#[wasm_bindgen]
pub struct WebApp {
    runner: eframe::WebRunner,
    bridge: Rc<RefCell<Option<AgentBridge>>>,
}

#[wasm_bindgen]
impl WebApp {
    /// Stop this app. Repeated calls are harmless, including after another app starts.
    pub fn destroy(&self) {
        self.runner.destroy();
        self.bridge.borrow_mut().take();
    }

    pub fn has_panicked(&self) -> bool {
        self.runner.has_panicked()
    }
}

impl Drop for WebApp {
    fn drop(&mut self) {
        self.destroy();
    }
}

/// Start an App on the standard page's `#canvas` using eframe's default WebOptions.
///
/// The factory receives the actual CreationContext and keeps its App lifecycle.
/// The desktop provides the root window and shared surface for child windows.
pub async fn launch(app_creator: eframe::AppCreator<'static>) -> Result<WebApp, JsValue> {
    launch_with_reset(app_creator, Reset::default()).await
}

pub(super) async fn launch_with_reset(
    app_creator: eframe::AppCreator<'static>,
    reset: Reset,
) -> Result<WebApp, JsValue> {
    let canvas = available_document()?
        .get_element_by_id("canvas")
        .ok_or_else(|| JsValue::from_str("canvas #canvas unavailable"))?
        .dyn_into::<HtmlCanvasElement>()
        .map_err(|_| JsValue::from_str("element #canvas is not a canvas"))?;
    launch_canvas(canvas, eframe::WebOptions::default(), app_creator, reset).await
}

/// Start on an existing canvas with project-specific renderer options.
pub async fn launch_on(
    canvas: HtmlCanvasElement,
    options: eframe::WebOptions,
    app_creator: eframe::AppCreator<'static>,
) -> Result<WebApp, JsValue> {
    launch_canvas(canvas, options, app_creator, Reset::default()).await
}

async fn launch_canvas(
    canvas: HtmlCanvasElement,
    options: eframe::WebOptions,
    app_creator: eframe::AppCreator<'static>,
    reset: Reset,
) -> Result<WebApp, JsValue> {
    let document = available_document()?;
    let app = WebApp {
        runner: eframe::WebRunner::new(),
        bridge: Rc::new(RefCell::new(None)),
    };
    let bridge = app.bridge.clone();
    app.runner
        .start(
            canvas,
            options,
            Box::new(move |cc| {
                let title = document
                    .query_selector("meta[name='application-name']")
                    .ok()
                    .flatten()
                    .and_then(|meta| meta.get_attribute("content"))
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| document.title());
                let page_links = document.get_element_by_id("app-links").and_then(|links| {
                    let label = links.get_attribute("data-keyboard-link")?;
                    let target = if document.get_element_by_id("download").is_some() {
                        "#download"
                    } else {
                        "#app-links"
                    };
                    Some((label, target))
                });
                let mut app = DesktopApp::new(cc, app_creator, title, |_| {})?;
                app.page_links = page_links;
                *bridge.borrow_mut() = Some(
                    AgentBridge::install_for(&cc.egui_ctx, app.desktop.session(), reset)
                        .map_err(|error| format!("Virtual Desktop bridge: {error:?}"))?,
                );
                Ok(Box::new(app))
            }),
        )
        .await?;
    Ok(app)
}

pub(super) struct DesktopApp {
    instance: Box<dyn App>,
    pub(super) desktop: Desktop,
    pub(super) viewports: Viewports,
    title: String,
    page_links: Option<(String, &'static str)>,
}

impl DesktopApp {
    pub(super) fn new(
        creation: &eframe::CreationContext<'_>,
        app_creator: eframe::AppCreator<'static>,
        title: String,
        configure: impl FnOnce(&Desktop),
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        // Compose child viewports before the observer reads the finished frame.
        let viewports = Viewports::install(&creation.egui_ctx);
        let desktop = Desktop::install(&creation.egui_ctx);
        configure(&desktop);
        Ok(Self {
            instance: app_creator(creation)?,
            desktop,
            viewports,
            title,
            page_links: None,
        })
    }
}

impl App for DesktopApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        if let Some(title) = super::viewports::take_root_title(ui.ctx()) {
            self.title = title;
        }
        self.desktop.show_workspace(ui, &self.title, |ui| {
            if let Some((label, target)) = &self.page_links {
                egui::Panel::bottom("sandbox-page-links")
                    .resizable(false)
                    .show(ui, |ui| {
                        ui.hyperlink_to(label, *target);
                    });
            }
            self.instance.ui(ui, frame);
        });
        self.viewports.show(ui.ctx(), self.desktop.session());
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut Frame) {
        self.instance.logic(ctx, frame);
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.instance.on_exit(gl);
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        self.instance.as_any_mut()
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        self.instance.clear_color(visuals)
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        super::host::apply_system_appearance(ctx, input);
        self.viewports
            .route_input(ctx, input, self.desktop.session());
        super::host::receive_open_files(ctx, input);
        self.instance.raw_input_hook(ctx, input);
    }
}
