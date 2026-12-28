//! Run an eframe App on the desktop's OffscreenCanvas.
use super::{host, launcher::DesktopApp, worker_glyphs};
use crate::Snapshot;
use eframe::{App as _, Frame, egui, egui_glow, glow};
use std::sync::Arc;
use wasm_bindgen::{JsCast, prelude::*};
use web_sys::{OffscreenCanvas, WebGl2RenderingContext};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = i2appRequestRepaint)]
    fn request_repaint(delay_ms: f64);
}

#[wasm_bindgen]
pub struct WorkerApp {
    canvas: OffscreenCanvas,
    painter: egui_glow::Painter,
    context: egui::Context,
    app: DesktopApp,
    frame: Frame,
    input: egui::RawInput,
}

#[derive(serde::Serialize)]
struct FrameOutput<'a> {
    layers: Vec<host::DesktopLayer>,
    links: Vec<String>,
    snapshot: &'a Snapshot,
    cursor: String,
    ime: Option<[f32; 4]>,
}

impl WorkerApp {
    pub fn start(
        canvas: JsValue,
        title: String,
        generation: u32,
        observe_only: bool,
        factory: eframe::AppCreator<'static>,
    ) -> Result<Self, JsValue> {
        let canvas: OffscreenCanvas = canvas.dyn_into()?;
        let gl: WebGl2RenderingContext = canvas
            .get_context("webgl2")?
            .ok_or("WebGL2 unavailable in app Worker")?
            .dyn_into()?;
        #[allow(clippy::arc_with_non_send_sync)]
        let gl = Arc::new(glow::Context::from_webgl2_context(gl));
        let painter = egui_glow::Painter::new(gl.clone(), "", None, true)
            .map_err(|error| error.to_string())?;
        let context = egui::Context::default();
        // A worker bypasses eframe's web runner. Set the OS before the app reads its shortcuts.
        if let Ok(worker) = js_sys::global().dyn_into::<web_sys::WorkerGlobalScope>()
            && let Ok(agent) = worker.navigator().user_agent()
        {
            context.set_os(egui::os::OperatingSystem::from_user_agent(&agent));
        }
        context.add_glyph_rasterizer(worker_glyphs::rasterizer());
        context.set_request_repaint_callback(|request| {
            request_repaint(request.delay.as_secs_f64() * 1000.0);
        });
        let mut creation = eframe::CreationContext::_new_kittest(context.clone());
        creation.gl = Some(gl);
        let app = DesktopApp::new(&creation, factory, title, |desktop| {
            let mut state = desktop.0.lock();
            state.surface.hosted = true;
            state.snapshot.generation = generation;
            state.snapshot.reset_supported = !observe_only;
        })
        .map_err(|error| error.to_string())?;
        let input = egui::RawInput {
            max_texture_side: Some(painter.max_texture_side()),
            ..Default::default()
        };
        Ok(Self {
            canvas,
            painter,
            context,
            app,
            frame: Frame::_new_kittest(),
            input,
        })
    }

    fn modifiers(&mut self, bits: u8) -> egui::Modifiers {
        let ctrl = bits & 1 != 0;
        let mac_cmd = bits & 2 != 0;
        let modifiers = egui::Modifiers {
            ctrl,
            mac_cmd,
            command: ctrl || mac_cmd,
            shift: bits & 4 != 0,
            alt: bits & 8 != 0,
        };
        self.input
            .events
            .push(egui::Event::ModifiersChanged(modifiers));
        modifiers
    }
}

#[wasm_bindgen]
impl WorkerApp {
    pub fn resize(&mut self, width: u32, height: u32, scale: f32) {
        if self.canvas.width() != width {
            self.canvas.set_width(width);
        }
        if self.canvas.height() != height {
            self.canvas.set_height(height);
        }
        let size = egui::vec2(width as f32, height as f32) / scale;
        self.input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size));
        let viewport = self
            .input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default();
        viewport.native_pixels_per_point = Some(scale);
        viewport.inner_rect = self.input.screen_rect;
    }

    pub fn pointer(&mut self, kind: &str, x: f32, y: f32, button: i16, modifiers: u8) {
        let pos = egui::pos2(x, y) / self.context.zoom_factor();
        let modifiers = self.modifiers(modifiers);
        let event = match kind {
            "move" => egui::Event::PointerMoved(pos),
            "leave" => egui::Event::PointerGone,
            _ => egui::Event::PointerButton {
                pos,
                button: match button {
                    1 => egui::PointerButton::Middle,
                    2 => egui::PointerButton::Secondary,
                    3 => egui::PointerButton::Extra1,
                    4 => egui::PointerButton::Extra2,
                    _ => egui::PointerButton::Primary,
                },
                pressed: kind == "down",
                modifiers,
            },
        };
        self.input.events.push(event);
    }

    pub fn text(&mut self, text: String) {
        self.input.events.push(egui::Event::Text(text));
    }

    pub fn keyboard(
        &mut self,
        name: &str,
        pressed: bool,
        repeat: bool,
        modifiers: u8,
        code: Option<String>,
    ) {
        let modifiers = self.modifiers(modifiers);
        // Older hosts send only the logical key. Match eframe's web fallback when available.
        let physical_key = code.as_deref().and_then(egui::Key::from_name);
        if let Some(key) = egui::Key::from_name(name).or(physical_key) {
            self.input.events.push(egui::Event::Key {
                key,
                physical_key,
                pressed,
                repeat,
                modifiers,
            });
        }
    }

    pub fn focused(&mut self, focused: bool) {
        self.input.focused = focused;
        self.input.events.push(egui::Event::WindowFocused(focused));
    }

    pub fn clipboard(&mut self, operation: &str) {
        self.input.events.extend(match operation {
            "copy" => Some(egui::Event::Copy),
            "cut" => Some(egui::Event::Cut),
            _ => None,
        });
    }

    pub fn paste(&mut self, value: JsValue, viewport: Option<String>) {
        let Some(event) = host::paste_event(value) else {
            return;
        };
        if let Some(viewport) = viewport {
            if let Ok(viewport) = viewport.parse() {
                self.app.viewports.paste_into(viewport, event);
            }
        } else {
            self.input.events.push(event);
        }
    }

    pub fn wheel(&mut self, x: f32, y: f32, mode: u8, modifiers: u8) {
        let modifiers = self.modifiers(modifiers);
        self.input.events.push(egui::Event::MouseWheel {
            unit: match mode {
                1 => egui::MouseWheelUnit::Line,
                2 => egui::MouseWheelUnit::Page,
                _ => egui::MouseWheelUnit::Point,
            },
            delta: egui::vec2(x, y),
            modifiers,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
    }

    pub fn ime(&mut self, phase: &str, text: String) {
        self.input.events.push(egui::Event::Ime(match phase {
            "update" => egui::ImeEvent::Preedit {
                text,
                active_range_chars: None,
            },
            _ => egui::ImeEvent::Commit(text),
        }));
    }

    pub fn command(&self, data: JsValue) {
        host::command(&self.context, &self.app.desktop, &data);
    }

    pub fn frame(&mut self, seconds: f64) -> Result<JsValue, JsValue> {
        let context = &self.context;
        self.input.time = Some(seconds);
        let mut input = self.input.take();
        self.app.raw_input_hook(context, &mut input);
        let mut output = context.run_ui(input, |ui| {
            self.app.logic(ui.ctx(), &mut self.frame);
            self.app.ui(ui, &mut self.frame);
        });
        let primitives = context.tessellate(output.shapes, output.pixels_per_point);
        let size = [self.canvas.width(), self.canvas.height()];
        egui_glow::painter::clear(self.painter.gl(), size, [0.0; 4]);
        self.painter.paint_and_update_textures(
            size,
            output.pixels_per_point,
            &primitives,
            &mut output.textures_delta,
        );
        for viewport in output.viewport_output.values_mut() {
            for command in viewport.commands.drain(..) {
                match command {
                    egui::ViewportCommand::Screenshot(callback) => {
                        callback.complete(Arc::new(self.painter.read_screen_rgba(size)));
                    }
                    egui::ViewportCommand::Icon(icon) => {
                        let _ = host::publish_icon(icon.as_deref());
                    }
                    _ => {}
                }
            }
        }
        let links = output
            .platform_output
            .commands
            .into_iter()
            .filter_map(|command| match command {
                egui::OutputCommand::OpenUrl(link) => Some(link.url),
                _ => None,
            })
            .collect();
        let ime = output
            .platform_output
            .ime
            .map(|ime| crate::observe::rect_array(ime.cursor_rect * context.zoom_factor()));
        let layers = self.app.desktop.composition_layers(context);
        // Serialize the session in place. Release the lock before entering JavaScript.
        let report = serde_json::to_string(&FrameOutput {
            layers,
            links,
            snapshot: &self.app.desktop.0.lock().snapshot,
            cursor: format!("{:?}", output.platform_output.cursor_icon),
            ime,
        })
        .map_err(|error| error.to_string())?;
        js_sys::JSON::parse(&report)
    }
}
