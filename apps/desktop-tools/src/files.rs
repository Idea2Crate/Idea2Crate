use eframe::egui;
use idea2crate_file_dialog::{Directory, DirectoryEntry, FileJob, directory_list, read_directory};
use idea2crate_ui::{Text, confirm, count};
use idea2crate_virtual_desktop::web::DesktopSettings;
use std::{
    cell::RefCell,
    fs, io,
    path::{Component, Path, PathBuf},
    rc::Rc,
};
use wasm_bindgen_futures::spawn_local;

pub struct Files {
    directory: PathBuf,
    query: String,
    entries: Vec<DirectoryEntry>,
    selected: Option<PathBuf>,
    error: Rc<RefCell<Option<String>>>,
    folder_name: Option<String>,
    delete: Option<(PathBuf, bool)>,
    pending: Option<FileJob<Directory>>,
}

impl Files {
    pub fn new(ctx: &egui::Context) -> Self {
        idea2crate_ui::setup(ctx, [608.0, 436.0]);
        Self {
            directory: ".".into(),
            query: String::new(),
            entries: Vec::new(),
            selected: None,
            error: Rc::default(),
            folder_name: None,
            delete: None,
            pending: Some(FileJob::start(ctx, ctx.viewport_id(), || {
                read_directory(Path::new("."))
            })),
        }
    }

    fn open_directory(&mut self, ctx: &egui::Context, path: &Path) {
        let path = path.to_owned();
        self.work(ctx, move || read_directory(&path));
    }

    fn work(
        &mut self,
        ctx: &egui::Context,
        action: impl FnOnce() -> io::Result<Directory> + Send + 'static,
    ) {
        self.error.borrow_mut().take();
        self.pending = Some(FileJob::start(ctx, ctx.viewport_id(), action));
    }

    fn complete(&mut self) {
        match FileJob::take_result(&mut self.pending) {
            Ok(Some((directory, entries))) => {
                self.directory = directory;
                self.entries = entries;
            }
            Err(error) => *self.error.borrow_mut() = Some(error.to_string()),
            Ok(None) => {}
        }
    }

    fn open_file(&self, path: &Path, ctx: &egui::Context) {
        let path = path.to_string_lossy().into_owned();
        let error = self.error.clone();
        let ctx = ctx.clone();
        spawn_local(async move {
            *error.borrow_mut() = DesktopSettings::open_file(&path)
                .await
                .err()
                .map(|error| error.as_string().unwrap_or_else(|| format!("{error:?}")));
            ctx.request_repaint();
        });
    }
}

fn breadcrumbs(ui: &mut egui::Ui, directory: &Path) -> Option<PathBuf> {
    let root = Path::new("/workspace");
    let paths: Vec<_> = directory
        .ancestors()
        .take_while(|p| p.starts_with(root))
        .collect();
    let mut open = None;
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                for (i, path) in paths.iter().enumerate().rev() {
                    if i > 1 && *path != root {
                        continue;
                    }
                    let name = if *path == root {
                        Text::Workspace.get().into()
                    } else {
                        path.file_name().unwrap_or_default().to_string_lossy()
                    };
                    if i == 0 {
                        ui.add(egui::Label::new(egui::RichText::new(name).strong()).truncate());
                    } else {
                        if ui.link(name).clicked() {
                            open = Some(path.to_path_buf());
                        }
                        ui.weak(if i > 2 { "… /" } else { "/" });
                    }
                }
            });
        });
    open
}

impl eframe::App for Files {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        use egui::{Key, Modifiers};
        self.complete();
        let enabled = self.pending.is_none() && self.folder_name.is_none() && self.delete.is_none();
        let mut open = None;
        let mut create = false;
        let mut editing = false;
        let bar = idea2crate_ui::toolbar(ui);
        egui::Panel::top("files-tools")
            .resizable(false)
            .frame(bar)
            .show(ui, |ui| {
                if !enabled {
                    ui.disable();
                }
                ui.horizontal_wrapped(|ui| {
                    let parent = self
                        .directory
                        .parent()
                        .filter(|path| path.starts_with("/workspace"));
                    let up = Text::Up.enabled_button(ui, parent.is_some());
                    if (crate::invoked(up, Modifiers::ALT, Key::ArrowUp)
                        || enabled
                            && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::ArrowUp)))
                        && let Some(parent) = parent
                    {
                        open = Some((parent.to_owned(), true));
                    }
                    create = crate::invoked(
                        Text::NewFolderMore.button(ui),
                        Modifiers::COMMAND.plus(Modifiers::SHIFT),
                        Key::N,
                    );
                    if crate::invoked(Text::Refresh.button(ui), Modifiers::NONE, Key::F5) {
                        self.open_directory(ui.ctx(), &self.directory.clone());
                    }
                    editing = crate::search(ui, &mut self.query);
                });
                if let Some(path) = breadcrumbs(ui, &self.directory) {
                    open = Some((path, true));
                }
            });
        let filter = self.query.trim().to_lowercase();
        let rows: Vec<_> = self
            .entries
            .iter()
            .filter(|e| {
                filter.is_empty() || e.name.to_string_lossy().to_lowercase().contains(&filter)
            })
            .collect();
        let selected = crate::selection(ui, enabled, &rows, &mut self.selected, |row| &row.path);
        let count = count(rows.len(), Text::OneItem, Text::ItemCount);
        let ready = enabled && selected.is_some();
        let command = crate::actions(
            ui,
            count,
            editing,
            (Text::Open, ready),
            (Text::DeleteMore, ready),
        );
        if let (Some(entry), Some(command)) = (selected, command) {
            let target = Some((entry.path.clone(), entry.directory));
            match command {
                crate::ListAction::Open => open = target,
                crate::ListAction::Remove => self.delete = target,
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(10))
            .show(ui, |ui| {
                if let Some(error) = self.error.borrow().as_deref() {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                if self.pending.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(Text::LoadingFiles.get());
                    });
                } else if rows.is_empty() {
                    let message = if filter.is_empty() {
                        Text::EmptyFolder
                    } else {
                        Text::NoResults
                    };
                    ui.centered_and_justified(|ui| ui.weak(message.get()));
                } else if let Some((index, activate)) = directory_list(
                    ui,
                    rows.iter().copied(),
                    self.selected.as_deref(),
                    ui.available_height(),
                ) {
                    let entry = rows[index];
                    self.selected = Some(entry.path.clone());
                    if activate {
                        open = Some((entry.path.clone(), entry.directory));
                    }
                }
            });
        if let Some((path, directory)) = open {
            if directory {
                self.query.clear();
                self.open_directory(ui.ctx(), &path);
            } else {
                self.open_file(&path, ui.ctx());
            }
        }
        if create {
            self.folder_name = Some(String::new());
        }
        if let Some(mut name) = self.folder_name.take() {
            let dialog = egui::Modal::new(egui::Id::unique("create-folder")).show(ui.ctx(), |ui| {
                ui.heading(Text::NewFolder.get());
                let label = ui.label(Text::FolderName.get());
                let field =
                    Text::FolderName.tag(ui.text_edit_singleline(&mut name).labelled_by(label.id));
                if create {
                    field.request_focus();
                }
                let submit = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.horizontal(|ui| {
                    (
                        Text::Cancel.button(ui).clicked(),
                        Text::Create.button(ui).clicked() || submit,
                    )
                })
                .inner
            });
            if dialog.inner.1 {
                let path = Path::new(&name);
                if !matches!(path.components().next(), Some(Component::Normal(value)) if value == path.as_os_str())
                {
                    *self.error.borrow_mut() = Some(Text::ValidFolderName.get().into());
                } else {
                    self.query.clear();
                    let directory = self.directory.clone();
                    self.work(ui.ctx(), move || {
                        fs::create_dir(directory.join(name))?;
                        read_directory(&directory)
                    });
                }
            } else if !dialog.inner.0 && !dialog.should_close() {
                self.folder_name = Some(name);
            }
        }
        if let Some((path, directory)) = self.delete.take() {
            let decision = confirm(ui.ctx(), Text::Delete, |ui| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                ui.heading(Text::DeleteFile.with(name));
            });
            if decision == Some(true) {
                let listed = self.directory.clone();
                self.work(ui.ctx(), move || {
                    if directory {
                        fs::remove_dir(&path)?;
                    } else {
                        fs::remove_file(&path)?;
                    }
                    read_directory(&listed)
                });
            } else if decision.is_none() {
                self.delete = Some((path, directory));
            }
        }
    }
}
