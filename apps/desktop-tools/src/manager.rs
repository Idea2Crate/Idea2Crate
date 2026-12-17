use eframe::egui;
use idea2crate_ui::{ListColumns, Text, confirm, count, tag};
use idea2crate_virtual_desktop::web::DesktopSettings;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::spawn_local;

pub struct Manager {
    installed: bool,
    state: Rc<RefCell<State>>,
    query: String,
    selected: Option<String>,
    confirm: Option<(String, String)>,
}

struct Row {
    id: String,
    name: String,
    status: Text,
    value: String,
}

impl Row {
    fn icon(&self) -> egui::Atom<'_> {
        use egui::Color32;
        egui::Atom::paint(egui::Vec2::splat(24.0), |ui, args| {
            let painter = ui.painter();
            let center = args.rect.center();
            match self.status {
                Text::Running => {
                    painter.circle_filled(center, 4.5, Color32::from_rgb(29, 172, 123));
                }
                Text::Minimized => {
                    painter.circle_stroke(center, 4.5, (1.5, ui.visuals().weak_text_color()));
                }
                _ => {
                    let colors = [
                        [34, 118, 197],
                        [101, 90, 191],
                        [33, 131, 127],
                        [184, 94, 35],
                        [177, 72, 112],
                    ];
                    let [r, g, b] =
                        colors[egui::Id::unique(&self.id).value() as usize % colors.len()];
                    painter.rect_filled(args.rect, 6, Color32::from_rgb(r, g, b));
                    painter.text(
                        center,
                        egui::Align2::CENTER_CENTER,
                        self.name.chars().next().unwrap_or('?'),
                        egui::FontId::proportional(14.0),
                        Color32::WHITE,
                    );
                }
            }
        })
    }
}

#[derive(Default)]
struct State {
    rows: Vec<Row>,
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
        idea2crate_ui::setup(ctx, [584.0, 420.0]);
        let manager = Self {
            installed,
            state: Rc::default(),
            query: String::new(),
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
                let rows: Vec<_> = if installed {
                    DesktopSettings::info()
                        .await?
                        .applications
                        .into_iter()
                        .map(|app| Row {
                            id: app.app_id,
                            name: app.name,
                            status: if app.preinstalled {
                                Text::Preinstalled
                            } else {
                                Text::Installed
                            },
                            value: if app.app_version.is_empty() {
                                "—".into()
                            } else {
                                app.app_version
                            },
                        })
                        .collect()
                } else {
                    DesktopSettings::tasks()
                        .await?
                        .into_iter()
                        .map(|task| Row {
                            id: task.app_id,
                            name: task.name,
                            status: if task.minimized {
                                Text::Minimized
                            } else {
                                Text::Running
                            },
                            value: task.windows.to_string(),
                        })
                        .collect()
                };
                Ok::<_, JsValue>(rows)
            }
            .await;
            let mut state = state.borrow_mut();
            state.busy = false;
            match result {
                Ok(rows) => {
                    state.rows = rows;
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
        let enabled = !state.busy && self.confirm.is_none();
        let bar = idea2crate_ui::toolbar(ui);
        let (title, columns, launch, remove) = if self.installed {
            (
                Text::InstalledApplications,
                [Text::Application, Text::Source, Text::Version],
                Text::Open,
                Text::Uninstall,
            )
        } else {
            (
                Text::RunningApplications,
                [Text::Application, Text::Status, Text::Windows],
                Text::SwitchTo,
                Text::EndApplication,
            )
        };
        let mut editing = false;
        egui::Panel::top("manager-toolbar")
            .resizable(false)
            .frame(bar)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.heading(title.get());
                    if self.installed {
                        let install = egui::Button::new(
                            egui::RichText::new(Text::Install.get())
                                .color(ui.visuals().hyperlink_color),
                        )
                        .fill(ui.visuals().selection.bg_fill);
                        let button = Text::Install.tag(ui.add_enabled(enabled, install));
                        if crate::invoked(button, egui::Modifiers::COMMAND, egui::Key::O) {
                            action = Some(Action::Install);
                        }
                    }
                    if self.confirm.is_some() {
                        ui.disable();
                    }
                    editing = crate::search(ui, &mut self.query);
                });
            });
        let filter = self.query.trim().to_lowercase();
        let rows: Vec<_> = state
            .rows
            .iter()
            .filter(|row| {
                filter.is_empty()
                    || row.name.to_lowercase().contains(&filter)
                    || row.id.to_lowercase().contains(&filter)
            })
            .collect();
        let selected = crate::selection(ui, enabled, &rows, &mut self.selected, |row| &row.id);
        let count = count(rows.len(), Text::OneApplication, Text::ApplicationCount);
        let can_remove = selected.is_some_and(|row| !matches!(row.status, Text::Preinstalled));
        let command = crate::actions(
            ui,
            count,
            editing,
            (launch, enabled && selected.is_some()),
            (remove, enabled && can_remove),
        );
        if let (Some(row), Some(command)) = (selected, command) {
            match command {
                crate::ListAction::Open => action = Some(Action::Launch(row.id.clone())),
                crate::ListAction::Remove if self.installed => {
                    action = Some(Action::Uninstall(row.id.clone()))
                }
                crate::ListAction::Remove => {
                    self.confirm = Some((row.id.clone(), row.name.clone()))
                }
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(10))
            .show(ui, |ui| {
                if let Some(error) = &state.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                if rows.is_empty() && !state.busy {
                    ui.centered_and_justified(|ui| ui.weak(Text::NoResults.get()));
                    return;
                }
                let columns = ListColumns::header(ui, [0.52, 0.27, 0.21], columns);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for row in &rows {
                            let response = tag(
                                &row.id,
                                columns.row(
                                    ui,
                                    38.0,
                                    self.selected.as_ref() == Some(&row.id),
                                    [&row.name, row.status.get(), &row.value],
                                    row.icon(),
                                ),
                            );
                            if response.clicked() {
                                self.selected = Some(row.id.clone());
                                ui.ctx().request_repaint();
                            }
                            if response.double_clicked() && enabled {
                                action = Some(Action::Launch(row.id.clone()));
                            }
                        }
                    });
            });
        drop(state);
        if let Some((id, name)) = self.confirm.take() {
            let decision = confirm(ui.ctx(), Text::EndTask, |ui| {
                ui.heading(Text::EndNamed.with(&name));
                ui.label(Text::UnsavedLost.get());
            });
            if decision == Some(true) {
                action = Some(Action::End(id));
            } else if decision.is_none() {
                self.confirm = Some((id, name));
            }
        }
        if let Some(action) = action {
            self.apply(ui.ctx(), action);
        }
    }
}
