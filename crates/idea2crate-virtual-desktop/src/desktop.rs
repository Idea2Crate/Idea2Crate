//! The application surface and its capture and composition geometry.
use crate::{BrowserSession, WindowSnapshot};
use egui::{Context, Rect};

mod capture;
pub(crate) use capture::capture_canvas;
pub use capture::{CaptureError, CaptureRequest, CapturedDesktop, request_capture};

/// Show an egui text tooltip at the pointer. A deferred window's tooltip is
/// laid out on the desktop, so even a tiny child can display its full hint.
pub fn tooltip(response: &egui::Response, text: impl Into<egui::WidgetText>) {
    crate::platform::tooltip(response, text.into());
}

pub(crate) fn inline_tooltip(response: &egui::Response, text: egui::WidgetText) {
    response
        .clone()
        .on_hover_ui_at_pointer(|ui| tooltip_text(ui, text));
}

pub(crate) fn tooltip_text(ui: &mut egui::Ui, text: egui::WidgetText) {
    // The default tooltip width can exceed a narrow desktop.
    let margin = egui::Frame::popup(ui.style()).total_margin().sum().x;
    let width = (ui.ctx().content_rect().width() - margin).max(1.0);
    ui.set_max_width(width.min(ui.spacing().tooltip_width));
    ui.add(egui::Label::new(text).wrap());
}

#[derive(Clone)]
pub(crate) struct Desktop {
    pub(crate) sandbox: BrowserSession,
}

impl Desktop {
    pub(crate) fn attached(ctx: &Context) -> Option<Self> {
        BrowserSession::attached(ctx).map(|sandbox| Self { sandbox })
    }

    pub(crate) fn visible_layers<T>(
        &self,
        ctx: &Context,
        mut project: impl FnMut(Rect, Option<&WindowSnapshot>, bool) -> Option<T>,
    ) -> Vec<T> {
        let layers = ctx.memory(|memory| {
            memory
                .layer_ids()
                .filter(|layer| {
                    layer.order != egui::Order::Background && memory.areas().is_visible(layer)
                })
                .map(|layer| (layer, memory.to_global.get(&layer).copied()))
                .collect::<Vec<_>>()
        });
        let state = self.sandbox.0.lock();
        layers
            .into_iter()
            .filter_map(|(layer, transform)| {
                let area = egui::AreaState::load(ctx, layer.id)?;
                let rect = area.rect();
                let rect = transform.map_or(rect, |transform| transform * rect);
                let window = state
                    .snapshot
                    .windows
                    .iter()
                    .find(|window| window.layer == Some(layer));
                project(rect, window, area.interactable)
            })
            .collect()
    }

    fn capture_window_rects(&self, ctx: &Context) -> Vec<Rect> {
        self.visible_layers(ctx, |rect, window, _| window.map(|_| rect))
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
        let mut dialog = Rect::NOTHING;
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
                // A custom dialog can expose its own accessibility widget in an Area.
                dialog = egui::Area::new(egui::Id::unique("confirmation"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(pos2(400.0, 200.0))
                    .show(ui.ctx(), |ui| {
                        ui.label("Confirm").widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::accesskit::Role::Dialog,
                                true,
                                "Confirm",
                            )
                        });
                    })
                    .response
                    .rect;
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
        assert_eq!(capture.windows, [ordinary, dialog]);
    }
}
