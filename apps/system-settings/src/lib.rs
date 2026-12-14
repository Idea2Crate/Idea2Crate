#![cfg(target_arch = "wasm32")]

use eframe::egui;
use idea2crate_ui::{Text, tag};
use idea2crate_virtual_desktop::web::{
    DesktopInfo, DesktopSettings, ScreenCaptureApplication, ScreenCapturePermission,
};
use std::{cell::RefCell, future::Future, rc::Rc};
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
        let settings = Settings::default();
        settings.apply(&cc.egui_ctx, async {
            Ok(Update::Loaded {
                wallpaper: DesktopSettings::wallpaper().await?,
                appearance: DesktopSettings::appearance().await?,
            })
        });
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

enum Update {
    Loaded {
        wallpaper: String,
        appearance: String,
    },
    Wallpaper(String),
    Appearance(String),
    Info(DesktopInfo),
    CapturePermissions(Vec<ScreenCaptureApplication>),
    Security {
        capture_apps: Result<Vec<ScreenCaptureApplication>, JsValue>,
        system_clipboard: Option<bool>,
    },
    SystemClipboard(Option<bool>),
    Unchanged,
}

impl Settings {
    fn apply(
        &self,
        ctx: &egui::Context,
        operation: impl Future<Output = Result<Update, JsValue>> + 'static,
    ) {
        let state = self.state.clone();
        state.borrow_mut().busy = true;
        let ctx = ctx.clone();
        spawn_local(async move {
            let result = operation.await;
            let mut state = state.borrow_mut();
            state.busy = false;
            state.error = None;
            match result {
                Ok(Update::Loaded {
                    wallpaper,
                    appearance,
                }) => {
                    state.wallpaper = wallpaper;
                    state.appearance = appearance;
                }
                Ok(Update::Wallpaper(wallpaper)) => state.wallpaper = wallpaper,
                Ok(Update::Appearance(appearance)) => state.appearance = appearance,
                Ok(Update::Security {
                    capture_apps,
                    system_clipboard,
                }) => {
                    state.system_clipboard = system_clipboard;
                    match capture_apps {
                        Ok(apps) => state.capture_apps = apps,
                        Err(error) => {
                            state.error =
                                Some(error.as_string().unwrap_or_else(|| format!("{error:?}")))
                        }
                    }
                }
                Ok(Update::SystemClipboard(connected)) => state.system_clipboard = connected,
                Ok(Update::Info(info)) => state.info = Some(info),
                Ok(Update::CapturePermissions(apps)) => state.capture_apps = apps,
                Ok(Update::Unchanged) => {}
                Err(error) => {
                    state.error = Some(error.as_string().unwrap_or_else(|| format!("{error:?}")));
                }
            }
            ctx.request_repaint();
        });
    }
}

fn wallpaper_button(
    ui: &mut egui::Ui,
    name: &str,
    colors: [[u8; 3]; 2],
    width: f32,
    selected: bool,
) -> egui::Response {
    let response = ui
        .add_sized([width, 77.0], egui::Button::new("").selected(selected))
        .accessible_name(name);
    let preview = egui::Rect::from_min_max(
        response.rect.min + egui::vec2(5.0, 5.0),
        response.rect.max - egui::vec2(5.0, 24.0),
    );
    if preview.is_positive() {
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
        ui.painter().add(mesh);
    }
    ui.painter().text(
        response.rect.center_bottom() - egui::vec2(0.0, 11.0),
        egui::Align2::CENTER_CENTER,
        name,
        egui::TextStyle::Small.resolve(ui.style()),
        ui.visuals().text_color(),
    );
    response
}

impl eframe::App for Settings {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let previous = self.page;
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
        let navigation = |ui: &mut egui::Ui, page: &mut Page| {
            for (target, title) in [
                (Page::Appearance, Text::Appearance),
                (Page::Security, Text::Security),
                (Page::About, Text::About),
            ] {
                if title
                    .tag(
                        ui.add(
                            egui::Button::new(title.get())
                                .selected(*page == target)
                                .min_size(egui::vec2(80.0, 27.0)),
                        ),
                    )
                    .clicked()
                {
                    *page = target;
                }
            }
        };
        let rail = egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .inner_margin(egui::Margin::symmetric(10, 12));
        if ui.available_width() >= 350.0 {
            egui::Panel::left("settings-navigation")
                .resizable(false)
                .exact_size(120.0)
                .frame(rail)
                .show(ui, |ui| navigation(ui, &mut self.page));
        } else {
            egui::Panel::top("settings-navigation")
                .resizable(false)
                .frame(rail)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| navigation(ui, &mut self.page))
                });
        }
        if self.page == Page::About && self.page != previous {
            self.apply(ui.ctx(), async {
                Ok(Update::Info(DesktopSettings::info().await?))
            });
        } else if self.page == Page::Security
            && !self.state.borrow().busy
            && (DesktopSettings::take_application_change(ui.ctx()) || self.page != previous)
        {
            self.apply(ui.ctx(), async {
                Ok(Update::Security {
                    capture_apps: DesktopSettings::screen_capture_permissions().await,
                    system_clipboard: DesktopSettings::system_clipboard().await?,
                })
            });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 14)))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let state = self.state.borrow();
                        let mut choose = None;
                        let mut appearance = None;
                        let mut choose_file = false;
                        let mut capture_change = None;
                        let mut clipboard_change = None;
                        ui.add_enabled_ui(!state.busy, |ui| match self.page {
                            Page::Appearance => {
                                ui.heading(egui::RichText::new(Text::Appearance.get()).size(20.0));
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(Text::Theme.get());
                                    for (id, label) in [
                                        ("system", Text::System),
                                        ("light", Text::Light),
                                        ("dark", Text::Dark),
                                    ] {
                                        if label
                                            .tag(ui.selectable_label(
                                                state.appearance == id,
                                                label.get(),
                                            ))
                                            .clicked()
                                        {
                                            appearance = Some(id);
                                        }
                                    }
                                });
                                ui.separator();
                                ui.horizontal_wrapped(|ui| {
                                    ui.strong(Text::Wallpaper.get());
                                    ui.weak(Text::CurrentSession.get());
                                });
                                ui.add_space(4.0);
                                let width = ui.available_width();
                                let columns = if width >= 244.0 {
                                    3.0
                                } else if width >= 196.0 {
                                    2.0
                                } else {
                                    1.0
                                };
                                let tile = ((width
                                    - (columns - 1.0) * ui.spacing().item_spacing.x)
                                    / columns)
                                    .floor();
                                ui.horizontal_wrapped(|ui| {
                                    for (id, name, colors) in WALLPAPERS {
                                        if name
                                            .tag(wallpaper_button(
                                                ui,
                                                name.get(),
                                                colors,
                                                tile,
                                                state.wallpaper == id,
                                            ))
                                            .clicked()
                                        {
                                            choose = Some(id);
                                        }
                                    }
                                });
                                ui.add_space(6.0);
                                choose_file = Text::ChooseImage
                                    .tag(
                                        ui.add(
                                            egui::Button::new(Text::ChooseImage.get())
                                                .min_size([0.0, 32.0].into()),
                                        ),
                                    )
                                    .clicked();
                                if state.wallpaper.starts_with("data:") {
                                    ui.weak(Text::CustomImage.get());
                                }
                            }
                            Page::About => {
                                if let Some(info) = &state.info {
                                    ui.heading(
                                        egui::RichText::new(Text::DesktopName.get())
                                            .size(23.0)
                                            .strong(),
                                    );
                                    egui::Frame::new()
                                        .fill(ui.visuals().faint_bg_color)
                                        .corner_radius(8)
                                        .inner_margin(12)
                                        .show(ui, |ui| {
                                            ui.set_min_width(ui.available_width());
                                            egui::Grid::new("desktop-versions").show(ui, |ui| {
                                                ui.weak(Text::Version.get());
                                                ui.label(&info.version);
                                                ui.end_row();
                                                ui.weak(Text::DesktopApi.get());
                                                ui.label(&info.host_api);
                                                ui.end_row();
                                            });
                                        });
                                }
                            }
                            Page::Security => {
                                let mut connected = state.system_clipboard.unwrap_or(false);
                                if Text::SystemClipboard
                                    .tag(ui.add_enabled(
                                        state.system_clipboard.is_some(),
                                        egui::Checkbox::new(
                                            &mut connected,
                                            Text::SystemClipboard.get(),
                                        ),
                                    ))
                                    .changed()
                                {
                                    clipboard_change = Some(connected);
                                }
                                ui.weak(Text::ClipboardHelp.get());
                                ui.separator();
                                ui.heading(
                                    egui::RichText::new(Text::ScreenCapture.get()).size(20.0),
                                );
                                ui.weak(Text::CaptureHelp.get());
                                for app in &state.capture_apps {
                                    ui.separator();
                                    ui.strong(&app.name);
                                    ui.push_id(&app.app_id, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            for (permission, label) in [
                                                (ScreenCapturePermission::Ask, Text::Ask),
                                                (ScreenCapturePermission::Allow, Text::Allow),
                                                (ScreenCapturePermission::Deny, Text::Deny),
                                            ] {
                                                if tag(
                                                    &format!("{}:{}", label.key(), app.app_id),
                                                    ui.selectable_label(
                                                        app.permission == permission,
                                                        label.get(),
                                                    )
                                                    .accessible_name(format!(
                                                        "{} · {}",
                                                        label.get(),
                                                        Text::CaptureFor.with(&app.name)
                                                    )),
                                                )
                                                .clicked()
                                                    && app.permission != permission
                                                {
                                                    capture_change =
                                                        Some((app.app_id.clone(), permission));
                                                }
                                            }
                                        });
                                    });
                                }
                            }
                        });
                        if let Some(error) = &state.error {
                            ui.colored_label(ui.visuals().error_fg_color, error);
                        }
                        drop(state);
                        if let Some((app_id, permission)) = capture_change {
                            self.apply(ui.ctx(), async move {
                                Ok(Update::CapturePermissions(
                                    DesktopSettings::set_screen_capture_permission(
                                        &app_id, permission,
                                    )
                                    .await?,
                                ))
                            });
                        } else if let Some(connected) = clipboard_change {
                            self.apply(ui.ctx(), async move {
                                Ok(Update::SystemClipboard(
                                    DesktopSettings::set_system_clipboard(connected).await?,
                                ))
                            });
                        } else if let Some(appearance) = appearance {
                            self.apply(ui.ctx(), async move {
                                DesktopSettings::set_appearance(appearance).await?;
                                Ok(Update::Appearance(appearance.to_owned()))
                            });
                        } else if let Some(wallpaper) = choose {
                            self.apply(ui.ctx(), async move {
                                DesktopSettings::set_wallpaper(wallpaper).await?;
                                Ok(Update::Wallpaper(wallpaper.to_owned()))
                            });
                        } else if choose_file {
                            self.apply(ui.ctx(), async {
                                let Some(image) = DesktopSettings::pick_wallpaper().await? else {
                                    return Ok(Update::Unchanged);
                                };
                                Ok(Update::Wallpaper(image))
                            });
                        }
                    })
            });
    }
}
