//! Window decoration and composition for the browser launcher.
use crate::{
    BrowserSession, Clipboard,
    desktop::{CapturedDesktop, Desktop},
};
use egui::{Context, LayerId, Rect, Ui};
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
        // Applications can choose their initial desktop size through egui's style.
        ctx.all_styles_mut(|style| style.spacing.default_area_size = egui::vec2(420.0, 440.0));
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
        let initial = if hosted {
            let size = ui.spacing().default_area_size.min(available.size() * 0.86);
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
        self.sandbox.0.lock().surface.main_window_hidden = !open;
        if !shown {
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
