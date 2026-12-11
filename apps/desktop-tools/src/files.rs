use eframe::egui;
use idea2crate_file_dialog::{Directory, DirectoryEntry, FileJob, directory_list, read_directory};
use idea2crate_ui::Text;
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
    entries: Vec<DirectoryEntry>,
    selected: Option<PathBuf>,
    error: Rc<RefCell<Option<String>>>,
    folder_name: Option<String>,
    delete: Option<(PathBuf, bool)>,
    pending: Option<FileJob<Directory>>,
}

impl Files {
    pub fn new(ctx: &egui::Context) -> Self {
        Self {
            directory: ".".into(),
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
                if !self
                    .entries
                    .iter()
                    .any(|entry| Some(&entry.path) == self.selected.as_ref())
                {
                    self.selected = None;
                }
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

impl eframe::App for Files {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.complete();
        let mut open = None;
        let toolbar = egui::Frame::new()
            .fill(ui.visuals().panel_fill)
            .inner_margin(egui::Margin::symmetric(14, 8));
        egui::Panel::top("files-tools")
            .resizable(false)
            .frame(toolbar)
            .show(ui, |ui| {
                let path = self.directory.display().to_string();
                let name = self
                    .directory
                    .strip_prefix("/workspace")
                    .ok()
                    .and_then(Path::file_name)
                    .map_or_else(
                        || Text::Workspace.get().into(),
                        |name| name.to_string_lossy(),
                    );
                ui.add(egui::Label::new(egui::RichText::new(name).heading()).truncate());
                ui.horizontal_wrapped(|ui| {
                    let parent = self
                        .directory
                        .parent()
                        .filter(|path| path.starts_with("/workspace"));
                    if ui
                        .add_enabled(parent.is_some(), egui::Button::new(Text::Up.get()))
                        .clicked()
                    {
                        open = parent.map(|path| (path.to_path_buf(), true));
                    }
                    ui.separator();
                    if Text::NewFolderMore.button(ui).clicked() {
                        self.folder_name = Some(String::new());
                    }
                    if Text::Refresh.button(ui).clicked() {
                        self.open_directory(ui.ctx(), &self.directory.clone());
                    }
                });
                egui::Frame::new()
                    .fill(ui.visuals().faint_bg_color)
                    .corner_radius(6)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.add(egui::Label::new(egui::RichText::new(&path).weak()).truncate())
                            .on_hover_text(&path);
                    });
            });
        let selected = self
            .entries
            .iter()
            .find(|entry| Some(&entry.path) == self.selected.as_ref());
        egui::Panel::bottom("files-status")
            .resizable(false)
            .frame(toolbar)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.weak(if self.entries.len() == 1 {
                        Text::OneItem.get().into()
                    } else {
                        Text::ItemCount.with(self.entries.len())
                    });
                    if Text::Open.enabled_button(ui, selected.is_some()).clicked()
                        && let Some(entry) = selected
                    {
                        open = Some((entry.path.clone(), entry.directory));
                    }
                    if ui
                        .add_enabled(
                            selected.is_some(),
                            egui::Button::new(Text::DeleteMore.get()),
                        )
                        .clicked()
                        && let Some(entry) = selected
                    {
                        self.delete = Some((entry.path.clone(), entry.directory));
                    }
                });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().extreme_bg_color)
                    .inner_margin(egui::Margin::symmetric(14, 10)),
            )
            .show(ui, |ui| {
                if let Some(error) = self.error.borrow().as_deref() {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                if self.pending.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(Text::LoadingFiles.get());
                    });
                } else if self.entries.is_empty() {
                    ui.centered_and_justified(|ui| ui.weak(Text::EmptyFolder.get()));
                } else if let Some((index, activate)) = directory_list(
                    ui,
                    &self.entries,
                    self.selected.as_deref(),
                    ui.available_height(),
                ) {
                    let entry = &self.entries[index];
                    self.selected = Some(entry.path.clone());
                    if activate {
                        open = Some((entry.path.clone(), entry.directory));
                    }
                }
            });
        if let Some((path, directory)) = open {
            if directory {
                self.open_directory(ui.ctx(), &path);
            } else {
                self.open_file(&path, ui.ctx());
            }
        }
        if let Some(mut name) = self.folder_name.take() {
            let dialog = egui::Modal::new(egui::Id::unique("create-folder")).show(ui.ctx(), |ui| {
                ui.heading(Text::NewFolder.get());
                let label = ui.label(Text::FolderName.get());
                ui.text_edit_singleline(&mut name).labelled_by(label.id);
                ui.horizontal(|ui| {
                    (
                        Text::Cancel.button(ui).clicked(),
                        Text::Create.button(ui).clicked(),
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
            let confirm = egui::Modal::new(egui::Id::unique("remove-file")).show(ui.ctx(), |ui| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                ui.heading(Text::DeleteFile.with(name));
                ui.horizontal(|ui| {
                    (
                        Text::Cancel.button(ui).clicked(),
                        Text::Delete.button(ui).clicked(),
                    )
                })
                .inner
            });
            if confirm.inner.1 {
                let listed = self.directory.clone();
                self.work(ui.ctx(), move || {
                    if directory {
                        fs::remove_dir(&path)?;
                    } else {
                        fs::remove_file(&path)?;
                    }
                    read_directory(&listed)
                });
            } else if !confirm.inner.0 && !confirm.should_close() {
                self.delete = Some((path, directory));
            }
        }
    }
}
