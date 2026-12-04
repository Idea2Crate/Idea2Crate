//! The application surface and its capture and composition geometry.
use crate::{BrowserSession, WindowSnapshot};
use egui::{Context, Rect};
#[cfg(all(feature = "launcher", target_arch = "wasm32"))]
use egui::{LayerId, Ui};

mod capture;
pub use capture::{CaptureError, CaptureRequest, CapturedDesktop, request_capture};

#[cfg(all(feature = "launcher", target_arch = "wasm32"))]
pub(crate) fn window_edge(ctx: &Context) -> egui::Stroke {
    egui::Stroke::new(
        ctx.pixels_per_point().recip(),
        egui::Color32::from_rgba_unmultiplied(11, 19, 31, 232),
    )
}

#[cfg(all(feature = "launcher", target_arch = "wasm32"))]
pub(crate) fn window_frame(ctx: &Context) -> egui::Frame {
    let style = ctx.global_style();
    let (surface, line) = if style.visuals.dark_mode {
        ([24, 31, 44], [53, 63, 80])
    } else {
        ([255, 255, 255], [170, 186, 208])
    };
    let rgb = |[r, g, b]: [u8; 3]| egui::Color32::from_rgb(r, g, b);
    egui::Frame::window(&style)
        .fill(rgb(surface))
        .stroke(egui::Stroke::new(window_edge(ctx).width, rgb(line)))
        .corner_radius(9)
        .shadow(egui::Shadow::NONE)
}

#[derive(Clone)]
pub(crate) struct Desktop {
    sandbox: BrowserSession,
}

impl Desktop {
    #[cfg(all(feature = "launcher", target_arch = "wasm32"))]
    pub(crate) fn install(ctx: &Context) -> Self {
        Self {
            sandbox: BrowserSession::install(ctx),
        }
    }

    #[cfg(all(feature = "launcher", target_arch = "wasm32"))]
    pub(crate) fn session(&self) -> &BrowserSession {
        &self.sandbox
    }

    #[cfg(all(feature = "launcher", target_arch = "wasm32"))]
    fn main_window() -> LayerId {
        LayerId::new(egui::Order::Middle, egui::Id::unique("sandbox-main-window"))
    }

    #[cfg(all(feature = "launcher", target_arch = "wasm32"))]
    pub(crate) fn set_hosted(&self) {
        self.sandbox.0.lock().hosted = true;
    }

    #[cfg(all(feature = "launcher", target_arch = "wasm32"))]
    pub(crate) fn is_hosted(&self) -> bool {
        self.sandbox.0.lock().hosted
    }

    #[cfg(all(feature = "launcher", target_arch = "wasm32"))]
    pub(crate) fn show_main_window(&self, ctx: &Context) {
        self.sandbox.0.lock().main_window_hidden = false;
        ctx.move_to_top(Self::main_window());
        ctx.request_repaint();
    }

    #[cfg(all(feature = "launcher", target_arch = "wasm32"))]
    pub(crate) fn activate_window(ctx: &Context, id: u64) {
        if let Some(layer) = ctx.memory(|memory| {
            memory
                .layer_ids()
                .find(|layer| layer.id.with("move").value() == id)
        }) {
            ctx.move_to_top(layer);
            ctx.request_repaint();
        }
    }

    /// Draw the app's main window. The workspace host manages application shortcuts.
    #[cfg(all(feature = "launcher", target_arch = "wasm32"))]
    pub(crate) fn show_workspace(
        &self,
        ui: &mut Ui,
        title: &str,
        mut show_app: impl FnMut(&mut Ui),
    ) {
        let id = Self::main_window().id;
        let (hosted, mut open) = {
            let state = self.sandbox.0.lock();
            (state.hosted, !state.main_window_hidden)
        };
        let available = ui.max_rect();
        let initial = if hosted {
            let size = egui::vec2(420.0, 440.0).min(available.size() * 0.86);
            Rect::from_center_size(available.center(), size)
        } else {
            ui.painter()
                .rect_filled(available, 0.0, ui.visuals().panel_fill);
            let inset = available.shrink(12.0);
            let size = egui::vec2(460.0, 620.0).min(inset.size().max(egui::Vec2::ZERO));
            Rect::from_min_size(inset.min, size)
        };
        let mut window = egui::Window::new(title)
            .id(id)
            .constrain_to(available)
            .default_pos(initial.min)
            .default_size(initial.size())
            .min_size(egui::vec2(160.0, 110.0))
            .max_size(available.size())
            .frame(window_frame(ui.ctx()))
            .collapsible(false)
            .fade_in(false)
            .fade_out(false);
        if hosted {
            window = window.open(&mut open);
        }
        let shown = window.show(ui.ctx(), |ui| show_app(ui)).is_some();
        self.sandbox.0.lock().main_window_hidden = !open;
        if !shown {
            // Keep the app running so it can still draw independent windows.
            show_app(&mut ui.new_child(egui::UiBuilder::new().invisible()));
        }
    }

    fn visible_layers<T>(
        &self,
        ctx: &Context,
        mut project: impl FnMut(Rect, Option<&WindowSnapshot>) -> Option<T>,
    ) -> Vec<T> {
        let state = self.sandbox.0.lock();
        let layers = ctx.memory(|memory| {
            memory
                .layer_ids()
                .filter_map(|layer| {
                    if layer.order == egui::Order::Background || !memory.areas().is_visible(&layer)
                    {
                        return None;
                    }
                    // egui 0.37 reports a Window's accessibility node on the
                    // Area's move response. The Area also supplies bounds for popups.
                    let id = layer.id.with("move").value();
                    let window = state.snapshot.windows.iter().find(|window| window.id == id);
                    Some((layer, memory.area_rect(layer.id)?, window))
                })
                .collect::<Vec<_>>()
        });
        layers
            .into_iter()
            .filter_map(|(layer, rect, window)| {
                let rect = ctx
                    .layer_transform_to_global(layer)
                    .map_or(rect, |transform| transform * rect);
                project(rect, window)
            })
            .collect()
    }

    fn capture_window_rects(&self, ctx: &Context) -> Vec<Rect> {
        self.visible_layers(ctx, |rect, window| window.map(|_| rect))
    }

    #[cfg(all(feature = "launcher", target_arch = "wasm32"))]
    pub(crate) fn composition_layers(&self, ctx: &Context) -> Vec<crate::web::DesktopLayer> {
        let zoom = ctx.zoom_factor();
        let viewport = ctx.viewport_rect();
        let outline = window_edge(ctx).width;
        self.visible_layers(ctx, |rect, window| {
            let clip = rect.expand(outline).intersect(viewport);
            let window_rect = rect.intersect(viewport);
            let window = window.filter(|_| window_rect.is_positive());
            clip.is_positive().then(|| crate::web::DesktopLayer {
                rect: crate::observe::rect_array(clip * zoom),
                window: window.map(|window| window.id.to_string()),
                title: window.map(|window| window.title.clone()),
                window_rect: window.map(|_| crate::observe::rect_array(window_rect * zoom)),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, ViewportCommand, pos2};
    use std::sync::Arc;

    #[test]
    fn capture_and_focus_use_the_visible_window_bounds() {
        let ctx = Context::default();
        let session = BrowserSession::install(&ctx);
        let mut ordinary = Rect::NOTHING;
        let mut text = String::new();
        let mut request = None;
        for frame in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_max(Pos2::ZERO, pos2(800.0, 600.0))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let window = egui::Window::new("Document")
                    .fixed_pos(pos2(20.0, 30.0))
                    .show(ui.ctx(), |ui| {
                        ui.text_edit_singleline(&mut text).request_focus()
                    })
                    .unwrap();
                ordinary = window.response.rect;
                if frame == 1 && request.is_none() {
                    request = Some(request_capture(ui.ctx()).unwrap());
                }
            });
            output.textures_delta.clear();
            for viewport in output.viewport_output.into_values() {
                for command in viewport.commands {
                    if let ViewportCommand::Screenshot(callback) = command {
                        callback.complete(Arc::new(egui::ColorImage::filled(
                            [800, 600],
                            egui::Color32::WHITE,
                        )));
                    }
                }
            }
        }
        let snapshot = session.snapshot();
        let document = snapshot
            .windows
            .iter()
            .find(|window| window.title == "Document")
            .unwrap();
        assert_eq!(snapshot.focused_window, Some(document.id.to_string()));
        let capture = request.unwrap().poll(&ctx).unwrap().unwrap();
        assert_eq!(capture.windows, [ordinary]);
    }
}
