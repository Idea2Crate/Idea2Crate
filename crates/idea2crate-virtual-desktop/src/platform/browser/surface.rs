//! Window decoration and composition for the browser launcher.
use crate::{
    BrowserSession, Clipboard,
    desktop::{CapturedDesktop, Desktop},
};
use egui::{Context, LayerId, Rect, Ui, emath::GuiRounding as _};
use std::sync::mpsc::SyncSender;

#[derive(Default)]
pub(crate) struct Surface {
    pub(crate) clipboard: Option<Clipboard>,
    pub(crate) hosted: bool,
    pub(crate) main_window_hidden: bool,
}

pub(crate) fn write_clipboard(session: &BrowserSession, clipboard: Option<Clipboard>) {
    let mut state = session.0.lock();
    if state.surface.hosted {
        // The browser callback may reenter the session.
        drop(state);
        let _ = crate::web::host::write_clipboard(clipboard.as_ref());
        return;
    }
    state.surface.clipboard = clipboard;
}

pub(crate) fn capture(
    ctx: &Context,
    desktop: Option<Desktop>,
    sender: SyncSender<CapturedDesktop>,
) -> Option<f64> {
    if desktop.as_ref().is_some_and(Desktop::is_hosted) {
        // The workspace times permission and frame collection separately.
        crate::web::capture_workspace(ctx, sender);
        return None;
    }
    crate::desktop::capture_canvas(ctx, desktop, sender)
}

pub(crate) fn window_edge(ctx: &Context) -> egui::Stroke {
    egui::Stroke::new(
        ctx.pixels_per_point().recip(),
        egui::Color32::from_rgba_unmultiplied(11, 19, 31, 232),
    )
}

// egui registers the window before layout. Its response has this frame's bounds.
pub(super) fn set_window_bounds(node: &mut egui::accesskit::Node, bounds: Rect) {
    node.set_bounds(egui::accesskit::Rect::new(
        f64::from(bounds.min.x),
        f64::from(bounds.min.y),
        f64::from(bounds.max.x),
        f64::from(bounds.max.y),
    ));
}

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

impl Desktop {
    pub(crate) fn install(ctx: &Context) -> Self {
        Self {
            sandbox: BrowserSession::install(ctx),
        }
    }

    pub(crate) fn session(&self) -> &BrowserSession {
        &self.sandbox
    }

    fn main_window() -> LayerId {
        LayerId::new(egui::Order::Middle, egui::Id::unique("sandbox-main-window"))
    }

    pub(crate) fn set_hosted(&self) {
        self.sandbox.0.lock().surface.hosted = true;
    }

    pub(crate) fn is_hosted(&self) -> bool {
        self.sandbox.0.lock().surface.hosted
    }

    pub(crate) fn show_main_window(&self, ctx: &Context) {
        self.sandbox.0.lock().surface.main_window_hidden = false;
        super::viewports::focus_from_desktop(ctx, Self::main_window());
    }

    pub(crate) fn activate_window(&self, ctx: &Context, id: u64) {
        let layer = self
            .sandbox
            .0
            .lock()
            .snapshot
            .windows
            .iter()
            .find(|window| window.id == id)
            .and_then(|window| window.layer);
        if let Some(layer) = layer {
            super::viewports::focus_from_desktop(ctx, layer);
        }
    }

    /// Draw the app's main window. The workspace host manages application shortcuts.
    pub(crate) fn show_workspace(
        &self,
        ui: &mut Ui,
        title: &str,
        mut show_app: impl FnMut(&mut Ui),
    ) {
        let id = Self::main_window().id;
        let (hosted, mut open) = {
            let state = self.sandbox.0.lock();
            (state.surface.hosted, !state.surface.main_window_hidden)
        };
        let available = ui.max_rect();
        let frame = window_frame(ui.ctx());
        // Window::default_size includes the frame, heading and separator.
        let title_height = ui.text_style_height(&egui::TextStyle::Heading)
            + frame.inner_margin.sum().y
            + frame.stroke.width;
        let content = ui
            .spacing()
            .default_area_size
            .round_to_pixels(ui.pixels_per_point());
        let size = (content + frame.total_margin().sum() + egui::vec2(0.0, title_height))
            .min(available.size());
        let mut offset = (available.size() - size) * 0.5;
        if !hosted {
            ui.painter()
                .rect_filled(available, 0.0, ui.visuals().panel_fill);
            offset = offset.min(egui::Vec2::splat(12.0));
        }
        let mut window = egui::Window::new(title)
            .id(id)
            .constrain_to(available)
            .default_rect(Rect::from_min_size(available.min + offset, size))
            .min_size(egui::vec2(160.0, 110.0))
            .max_size(available.size())
            .frame(frame)
            .collapsible(false)
            .fade_in(false)
            .fade_out(false);
        if hosted {
            window = window.open(&mut open);
        }
        let shown = window.show(ui.ctx(), |ui| show_app(ui));
        self.sandbox.0.lock().surface.main_window_hidden = !open;
        if let Some(window) = shown {
            ui.ctx().accesskit_node_builder(window.response.id, |node| {
                set_window_bounds(node, window.response.rect);
            });
        } else {
            // Keep the app running so it can still draw independent windows.
            show_app(&mut ui.new_child(egui::UiBuilder::new().invisible()));
        }
    }

    pub(crate) fn composition_layers(&self, ctx: &Context) -> Vec<crate::web::DesktopLayer> {
        let zoom = ctx.zoom_factor();
        let viewport = ctx.viewport_rect();
        let outline = window_edge(ctx).width;
        self.visible_layers(ctx, |rect, window, interactable| {
            let clip = rect.expand(outline).intersect(viewport);
            let window_rect = rect.intersect(viewport);
            let window = window.filter(|_| window_rect.is_positive());
            clip.is_positive().then(|| crate::web::DesktopLayer {
                rect: crate::observe::rect_array(clip * zoom),
                mouse_passthrough: !interactable,
                window: window.map(|window| window.id.to_string()),
                title: window.map(|window| window.title.clone()),
                window_rect: window.map(|_| crate::observe::rect_array(window_rect * zoom)),
            })
        })
    }
}
