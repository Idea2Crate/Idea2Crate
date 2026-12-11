use eframe::egui;
use idea2crate_ui::{Text, tag};
use idea2crate_virtual_desktop::web::{DesktopSettings, DesktopTask, InstalledApplication};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::spawn_local;

pub struct Manager {
    installed: bool,
    state: Rc<RefCell<State>>,
    selected: Option<String>,
    confirm: Option<(String, String)>,
}

#[derive(Default)]
struct State {
    tasks: Vec<DesktopTask>,
    apps: Vec<InstalledApplication>,
    busy: bool,
    error: Option<String>,
}

enum Action {
    Refresh,
    Launch(String),
    End(String),
    Uninstall(String),
    Install,
}

impl Manager {
    fn new(ctx: &egui::Context, installed: bool) -> Self {
        let manager = Self {
            installed,
            state: Rc::default(),
            selected: None,
            confirm: None,
        };
        manager.apply(ctx, Action::Refresh);
        manager
    }

    pub fn tasks(ctx: &egui::Context) -> Self {
        Self::new(ctx, false)
    }

    pub fn applications(ctx: &egui::Context) -> Self {
        Self::new(ctx, true)
    }

    fn apply(&self, ctx: &egui::Context, action: Action) {
        let state = self.state.clone();
        state.borrow_mut().busy = true;
        let installed = self.installed;
        let ctx = ctx.clone();
        spawn_local(async move {
            let result = async {
                match action {
                    Action::Refresh => {}
                    Action::Launch(id) => DesktopSettings::open_app(&id).await?,
                    Action::End(id) => DesktopSettings::stop_app(&id).await?,
                    Action::Uninstall(id) => {
                        DesktopSettings::uninstall(&id).await?;
                    }
                    Action::Install => DesktopSettings::install_package().await?,
                }
                let (tasks, apps) = if installed {
                    (Vec::new(), DesktopSettings::info().await?.applications)
                } else {
                    (DesktopSettings::tasks().await?, Vec::new())
                };
                Ok::<_, JsValue>((tasks, apps))
            }
            .await;
            let mut state = state.borrow_mut();
            state.busy = false;
            match result {
                Ok((tasks, apps)) => {
                    state.tasks = tasks;
                    state.apps = apps;
                    state.error = None;
                }
                Err(error) => {
                    state.error = Some(error.as_string().unwrap_or_else(|| format!("{error:?}")))
                }
            }
            ctx.request_repaint();
        });
    }
}

impl eframe::App for Manager {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if !self.state.borrow().busy && DesktopSettings::take_application_change(ui.ctx()) {
            self.apply(ui.ctx(), Action::Refresh);
        }
        let mut action = None;
        let state = self.state.borrow();
        let bar = egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .inner_margin(egui::Margin::symmetric(12, 8));
        egui::Panel::top("manager-toolbar")
            .resizable(false)
            .frame(bar)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(if self.installed {
                            Text::InstalledApplications.get()
                        } else {
                            Text::RunningApplications.get()
                        })
                        .size(15.0)
                        .strong(),
                    );
                    if self.installed
                        && ui
                            .add_enabled(
                                !state.busy,
                                egui::Button::new(Text::Install.get())
                                    .min_size([76.0, 26.0].into())
                                    .fill(ui.visuals().selection.bg_fill),
                            )
                            .clicked()
                    {
                        action = Some(Action::Install);
                    }
                });
            });
        let selected_app = state
            .apps
            .iter()
            .find(|app| Some(&app.app_id) == self.selected.as_ref());
        let selected_task = state
            .tasks
            .iter()
            .find(|task| Some(&task.app_id) == self.selected.as_ref());
        let target = selected_app
            .map(|app| &app.app_id)
            .or_else(|| selected_task.map(|task| &task.app_id));
        egui::Panel::bottom("manager-status")
            .resizable(false)
            .frame(bar)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let count = state.apps.len() + state.tasks.len();
                    ui.weak(if count == 1 {
                        Text::OneApplication.get().to_owned()
                    } else {
                        Text::ApplicationCount.with(count)
                    });
                    ui.add_enabled_ui(!state.busy, |ui| {
                        if ui
                            .add_enabled(
                                target.is_some(),
                                egui::Button::new(if self.installed {
                                    Text::Open.get()
                                } else {
                                    Text::SwitchTo.get()
                                }),
                            )
                            .clicked()
                            && let Some(id) = target
                        {
                            action = Some(Action::Launch(id.clone()));
                        }
                        if self.installed {
                            if Text::Uninstall
                                .enabled_button(
                                    ui,
                                    selected_app.is_some_and(|app| !app.preinstalled),
                                )
                                .clicked()
                                && let Some(app) = selected_app
                            {
                                action = Some(Action::Uninstall(app.app_id.clone()));
                            }
                        } else if ui
                            .add_enabled(
                                selected_task.is_some(),
                                egui::Button::new(Text::EndApplication.get()),
                            )
                            .clicked()
                            && let Some(task) = selected_task
                        {
                            self.confirm = Some((task.app_id.clone(), task.name.clone()));
                        }
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(12))
            .show(ui, |ui| {
                if let Some(error) = &state.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                let width = (ui.available_width() - ui.spacing().item_spacing.x * 2.0).max(0.0);
                let columns = [width * 0.52, width * 0.27, width * 0.21];
                let cell = |ui: &mut egui::Ui, index: usize, height, text: egui::RichText| {
                    let layout = if index == 2 {
                        egui::Layout::right_to_left(egui::Align::Center)
                    } else {
                        egui::Layout::left_to_right(egui::Align::Center)
                    };
                    ui.allocate_ui_with_layout(egui::vec2(columns[index], height), layout, |ui| {
                        ui.set_min_size(egui::vec2(columns[index], height));
                        ui.add(egui::Label::new(text).truncate());
                    });
                };
                let header = |ui: &mut egui::Ui| {
                    ui.horizontal(|ui| {
                        for (index, label) in [
                            Text::Application.get(),
                            if self.installed {
                                Text::Source.get()
                            } else {
                                Text::Status.get()
                            },
                            if self.installed {
                                Text::Version.get()
                            } else {
                                Text::Windows.get()
                            },
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            cell(ui, index, 24.0, egui::RichText::new(label).weak());
                        }
                    });
                };
                egui::Frame::new()
                    .fill(ui.visuals().faint_bg_color)
                    .corner_radius(5)
                    .show(ui, header);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut row =
                            |ui: &mut egui::Ui, id: &str, name: &str, detail: &str, value: &str| {
                                let selected = self.selected.as_deref() == Some(id);
                                let fill = if selected {
                                    ui.visuals().selection.bg_fill
                                } else {
                                    egui::Color32::TRANSPARENT
                                };
                                egui::Frame::new()
                                    .fill(fill)
                                    .corner_radius(5)
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let response = tag(
                                                id,
                                                ui.add_sized(
                                                    [columns[0], 30.0],
                                                    egui::Button::new((name, egui::Atom::grow()))
                                                        .wrap_mode(egui::TextWrapMode::Truncate)
                                                        .frame(false)
                                                        .selected(selected),
                                                ),
                                            );
                                            if response.clicked() && !selected {
                                                self.selected = Some(id.to_owned());
                                                // The action bar was drawn before the list.
                                                ui.ctx().request_repaint();
                                            }
                                            if response.double_clicked() && !state.busy {
                                                action = Some(Action::Launch(id.to_owned()));
                                            }
                                            cell(ui, 1, 30.0, detail.into());
                                            cell(ui, 2, 30.0, value.into());
                                        });
                                    });
                            };
                        for app in &state.apps {
                            row(
                                ui,
                                &app.app_id,
                                &app.name,
                                if app.preinstalled {
                                    Text::Preinstalled.get()
                                } else {
                                    Text::Installed.get()
                                },
                                if app.app_version.is_empty() {
                                    "—"
                                } else {
                                    &app.app_version
                                },
                            );
                        }
                        for task in &state.tasks {
                            row(
                                ui,
                                &task.app_id,
                                &task.name,
                                if task.minimized {
                                    Text::Minimized.get()
                                } else {
                                    Text::Running.get()
                                },
                                &task.windows.to_string(),
                            );
                        }
                    });
            });
        drop(state);
        if let Some((id, name)) = self.confirm.take() {
            let dialog = egui::Modal::new(egui::Id::unique("end-task")).show(ui.ctx(), |ui| {
                ui.heading(Text::EndNamed.with(&name));
                ui.label(Text::UnsavedLost.get());
                ui.horizontal(|ui| {
                    (
                        Text::Cancel.button(ui).clicked(),
                        Text::EndTask.button(ui).clicked(),
                    )
                })
                .inner
            });
            if dialog.inner.1 {
                action = Some(Action::End(id));
            } else if !dialog.inner.0 && !dialog.should_close() {
                self.confirm = Some((id, name));
            }
        }
        if let Some(action) = action {
            self.apply(ui.ctx(), action);
        }
    }
}
