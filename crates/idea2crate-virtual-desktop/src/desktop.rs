//! The application surface and its capture and composition geometry.
use crate::{BrowserSession, WindowSnapshot};
use egui::{Context, Rect};

mod capture;
pub(crate) use capture::capture_canvas;
pub use capture::{CaptureError, CaptureRequest, CapturedDesktop, request_capture};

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
