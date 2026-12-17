#![cfg(target_arch = "wasm32")]

use eframe::egui;
use idea2crate_ui::{Text, tag};
use idea2crate_virtual_desktop::web::{
    DesktopInfo, DesktopSettings, ScreenCaptureApplication, ScreenCapturePermission,
};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

const WALLPAPERS: [(&str, Text, [[u8; 3]; 2]); 3] = [
    ("tide", Text::Tide, [[35, 52, 90], [83, 125, 151]]),
    ("dusk", Text::Dusk, [[56, 40, 76], [162, 107, 128]]),
    ("moss", Text::Moss, [[34, 59, 55], [119, 134, 99]]),
];

#[idea2crate_virtual_desktop::wasm_bindgen]
pub fn create_app() -> eframe::AppCreator<'static> {
    Box::new(|cc| {
        idea2crate_ui::setup(&cc.egui_ctx, [624.0, 466.0]);
        let settings = Settings::default();
        settings.apply(&cc.egui_ctx, Action::Load(Page::Appearance));
        Ok(Box::new(settings))
    })
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Page {
    #[default]
    Appearance,
    Security,
    About,
}

#[derive(Default)]
struct Settings {
    page: Page,
    state: Rc<RefCell<State>>,
}

#[derive(Default)]
struct State {
    wallpaper: String,
    appearance: String,
    info: Option<DesktopInfo>,
    capture_apps: Vec<ScreenCaptureApplication>,
    system_clipboard: Option<bool>,
    error: Option<String>,
    busy: bool,
}

enum Action {
    Load(Page),
    Wallpaper(&'static str),
    Theme(&'static str),
    ChooseImage,
    Clipboard(bool),
    Capture(String, ScreenCapturePermission),
}

impl Action {
    async fn run(self, state: &RefCell<State>) -> Result<(), JsValue> {
        match self {
            Action::Load(Page::Appearance) => {
                let wallpaper = DesktopSettings::wallpaper().await?;
                let appearance = DesktopSettings::appearance().await?;
                let mut state = state.borrow_mut();
                state.wallpaper = wallpaper;
                state.appearance = appearance;
            }
            Action::Load(Page::About) => {
                let info = DesktopSettings::info().await?;
                state.borrow_mut().info = Some(info);
            }
            Action::Load(Page::Security) => {
                let connected = DesktopSettings::system_clipboard().await?;
                state.borrow_mut().system_clipboard = connected;
                let apps = DesktopSettings::screen_capture_permissions().await?;
                state.borrow_mut().capture_apps = apps;
            }
            Action::Wallpaper(id) => {
                DesktopSettings::set_wallpaper(id).await?;
                state.borrow_mut().wallpaper = id.to_owned();
            }
            Action::Theme(id) => {
                DesktopSettings::set_appearance(id).await?;
                state.borrow_mut().appearance = id.to_owned();
            }
            Action::ChooseImage => {
                if let Some(image) = DesktopSettings::pick_wallpaper().await? {
                    state.borrow_mut().wallpaper = image;
                }
            }
            Action::Clipboard(connected) => {
                let result = DesktopSettings::set_system_clipboard(connected).await?;
                state.borrow_mut().system_clipboard = result;
            }
            Action::Capture(id, permission) => {
                let apps = DesktopSettings::set_screen_capture_permission(&id, permission).await?;
                state.borrow_mut().capture_apps = apps;
            }
        }
        Ok(())
    }
}

impl Settings {
    fn apply(&self, ctx: &egui::Context, action: Action) {
        let state = self.state.clone();
        state.borrow_mut().busy = true;
        let ctx = ctx.clone();
        spawn_local(async move {
            let result = action.run(&state).await;
            let mut state = state.borrow_mut();
            state.busy = false;
            state.error = result
                .err()
                .map(|e| e.as_string().unwrap_or_else(|| format!("{e:?}")));
            ctx.request_repaint();
        });
    }
}

fn choice(
    ui: &mut egui::Ui,
    title: Text,
    selected: bool,
    width: f32,
    paint: impl FnOnce(&egui::Painter, egui::Rect),
) -> bool {
    let response = title.tag(
        ui.add_sized([width, 88.0], egui::Button::new("").selected(selected))
            .accessible_name(title.get()),
    );
    let preview = egui::Rect::from_min_max(
        response.rect.min + egui::vec2(6.0, 6.0),
        response.rect.max - egui::vec2(6.0, 26.0),
    );
    if preview.is_positive() {
        paint(ui.painter(), preview);
    }
    ui.painter().text(
        response.rect.center_bottom() - egui::vec2(0.0, 13.0),
        egui::Align2::CENTER_CENTER,
        title.get(),
        egui::FontId::proportional(13.0),
        if selected {
            ui.visuals().hyperlink_color
        } else {
            ui.visuals().text_color()
        },
    );
    response.clicked()
}

fn theme_preview(painter: &egui::Painter, rect: egui::Rect, theme: &str) {
    use egui::{Color32, Rect, vec2};
    let center = rect.center().x;
    for dark in [false, true] {
        if (theme == "dark" && !dark) || (theme == "light" && dark) {
            continue;
        }
        let mut clip = rect;
        if theme == "system" {
            if dark {
                clip.min.x = center;
            } else {
                clip.max.x = center;
            }
        }
        let p = painter.with_clip_rect(clip);
        let paper = if dark {
            Color32::from_rgb(35, 43, 61)
        } else {
            Color32::WHITE
        };
        let line = if dark {
            Color32::from_gray(114)
        } else {
            Color32::from_gray(204)
        };
        let desk = if dark {
            Color32::from_rgb(55, 78, 127)
        } else {
            Color32::from_rgb(172, 206, 250)
        };
        p.rect_filled(rect, 4, desk);
        let window = rect.shrink2(vec2(rect.width() * 0.14, 8.0));
        p.rect_filled(window, 4, paper);
        for (i, width) in [0.34, 0.74, 0.58].into_iter().enumerate() {
            let origin = window.min + vec2(7.0, 9.0 + i as f32 * 9.0);
            let bar = Rect::from_min_size(origin, vec2(width * window.width(), 3.0));
            p.rect_filled(
                bar,
                1,
                if i == 0 {
                    Color32::from_rgb(65, 137, 241)
                } else {
                    line
                },
            );
        }
    }
}

fn wallpaper_preview(painter: &egui::Painter, preview: egui::Rect, colors: [[u8; 3]; 2]) {
    let [start, end] = colors.map(|[r, g, b]| egui::Color32::from_rgb(r, g, b));
    let mut mesh = egui::Mesh::default();
    for (point, color) in [
        (preview.left_top(), start),
        (preview.right_top(), start.lerp_to_gamma(end, 0.45)),
        (preview.right_bottom(), end),
        (preview.left_bottom(), start.lerp_to_gamma(end, 0.45)),
    ] {
        mesh.colored_vertex(point, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

impl State {
    fn appearance(&self, ui: &mut egui::Ui) -> Option<Action> {
        let width = ui.available_width();
        let columns = (width / 104.0).floor().clamp(1.0, 3.0);
        let tile = ((width - (columns - 1.0) * ui.spacing().item_spacing.x) / columns).floor();
        let mut action = None;
        ui.heading(Text::Appearance.get());
        ui.strong(Text::Theme.get());
        ui.horizontal_wrapped(|ui| {
            for (id, label) in [
                ("system", Text::System),
                ("light", Text::Light),
                ("dark", Text::Dark),
            ] {
                if choice(ui, label, self.appearance == id, tile, |p, r| {
                    theme_preview(p, r, id)
                }) {
                    action = Some(Action::Theme(id));
                }
            }
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.strong(Text::Wallpaper.get());
            ui.weak(Text::CurrentSession.get());
        });
        ui.horizontal_wrapped(|ui| {
            for (id, name, colors) in WALLPAPERS {
                if choice(ui, name, self.wallpaper == id, tile, |p, r| {
                    wallpaper_preview(p, r, colors)
                }) {
                    action = Some(Action::Wallpaper(id));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if Text::ChooseImage.button(ui).clicked() {
                action = Some(Action::ChooseImage);
            }
            if self.wallpaper.starts_with("data:") {
                ui.weak(Text::CustomImage.get());
            }
        });
        action
    }

    fn security(&self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action = None;
        ui.heading(Text::Security.get());
        let mut connected = self.system_clipboard.unwrap_or(false);
        if Text::SystemClipboard
            .tag(ui.add_enabled(
                self.system_clipboard.is_some(),
                egui::Checkbox::new(&mut connected, Text::SystemClipboard.get()),
            ))
            .changed()
        {
            action = Some(Action::Clipboard(connected));
        }
        ui.weak(Text::ClipboardHelp.get());
        ui.add_space(8.0);
        ui.strong(Text::ScreenCapture.get());
        ui.weak(Text::CaptureHelp.get());
        for app in &self.capture_apps {
            ui.separator();
            ui.strong(&app.name);
            ui.push_id(&app.app_id, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (permission, label) in [
                        (ScreenCapturePermission::Ask, Text::Ask),
                        (ScreenCapturePermission::Allow, Text::Allow),
                        (ScreenCapturePermission::Deny, Text::Deny),
                    ] {
                        let button = ui
                            .selectable_label(app.permission == permission, label.get())
                            .accessible_name(format!(
                                "{} · {}",
                                label.get(),
                                Text::CaptureFor.with(&app.name)
                            ));
                        if tag(&format!("{}:{}", label.key(), app.app_id), button).clicked()
                            && app.permission != permission
                        {
                            action = Some(Action::Capture(app.app_id.clone(), permission));
                        }
                    }
                });
            });
        }
        action
    }

    fn about(&self, ui: &mut egui::Ui) {
        ui.heading(Text::DesktopName.get());
        let Some(info) = &self.info else { return };
        egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .corner_radius(8)
            .inner_margin(12)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                egui::Grid::new("desktop-versions").show(ui, |ui| {
                    for (label, value) in [
                        (Text::Version, &info.version),
                        (Text::DesktopApi, &info.host_api),
                    ] {
                        ui.weak(label.get());
                        ui.label(value);
                        ui.end_row();
                    }
                });
            });
        ui.add_space(6.0);
        ui.strong(Text::InstalledApplications.get());
        for app in &info.applications {
            ui.separator();
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(&app.name).truncate());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak(&app.app_version);
                });
            });
        }
    }
}

impl eframe::App for Settings {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        use egui::{Color32, Key};
        let busy = self.state.borrow().busy;
        let previous = self.page;
        let wide = ui.available_width() >= 476.0;
        let mut navigation = |ui: &mut egui::Ui| {
            if busy {
                ui.disable();
            }
            for (page, label, key, glyph, color) in [
                (
                    Page::Appearance,
                    Text::Appearance,
                    Key::Num1,
                    "◐",
                    [75, 103, 205],
                ),
                (
                    Page::Security,
                    Text::Security,
                    Key::Num2,
                    "✓",
                    [26, 136, 111],
                ),
                (Page::About, Text::About, Key::Num3, "i", [94, 111, 135]),
            ] {
                let [r, g, b] = color;
                let icon = egui::Atom::paint(egui::Vec2::splat(20.0), |ui, args| {
                    ui.painter()
                        .rect_filled(args.rect, 5, Color32::from_rgb(r, g, b));
                    ui.painter().text(
                        args.rect.center(),
                        egui::Align2::CENTER_CENTER,
                        glyph,
                        egui::FontId::proportional(14.0),
                        Color32::WHITE,
                    );
                });
                let shortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, key);
                let button = egui::Button::selectable(
                    self.page == page,
                    (icon, label.get(), egui::Atom::grow()),
                )
                .min_size(egui::vec2(if wide { 138.0 } else { 0.0 }, 34.0));
                let response = label.tag(ui.add(button));
                idea2crate_virtual_desktop::desktop::tooltip(
                    &response,
                    ui.ctx().format_shortcut(&shortcut),
                );
                if response.clicked() || !busy && ui.input_mut(|i| i.consume_shortcut(&shortcut)) {
                    self.page = page;
                }
            }
        };
        let rail = egui::Frame::new()
            .fill(ui.visuals().panel_fill)
            .inner_margin(egui::Margin::symmetric(8, 12))
            .corner_radius(6);
        if wide {
            egui::Panel::left("settings-navigation")
                .resizable(false)
                .exact_size(154.0)
                .frame(rail)
                .show(ui, navigation);
        } else {
            egui::Panel::top("settings-navigation")
                .resizable(false)
                .frame(rail)
                .show(ui, |ui| ui.horizontal_wrapped(&mut navigation));
        }
        if !busy
            && (previous != self.page
                || self.page != Page::Appearance
                    && DesktopSettings::take_application_change(ui.ctx()))
        {
            self.apply(ui.ctx(), Action::Load(self.page));
        }
        let mut action = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 12)))
            .show(ui, |ui| {
                let state = self.state.borrow();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if let Some(error) = &state.error {
                            ui.colored_label(ui.visuals().error_fg_color, error);
                        }
                        if state.busy {
                            ui.disable();
                        }
                        action = match self.page {
                            Page::Appearance => state.appearance(ui),
                            Page::Security => state.security(ui),
                            Page::About => {
                                state.about(ui);
                                None
                            }
                        };
                    });
            });
        if let Some(action) = action {
            self.apply(ui.ctx(), action);
        }
    }
}
