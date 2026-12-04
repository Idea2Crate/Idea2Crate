use eframe::egui;
use idea2crate_file_dialog::{Directory, DirectoryEntry, FileJob, directory_list, read_directory};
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
    pending: Option<FileJob<io::Result<Directory>>>,
}

impl Default for Files {
    fn default() -> Self {
        let mut files = Self {
            directory: ".".into(),
            entries: Vec::new(),
            selected: None,
            error: Rc::default(),
            folder_name: None,
            delete: None,
            pending: None,
        };
        files.open_directory(Path::new("."));
        files
    }
}

impl Files {
    fn open_directory(&mut self, path: &Path) {
        let path = path.to_owned();
        self.work(move || read_directory(&path));
    }

    fn work(&mut self, action: impl FnOnce() -> io::Result<Directory> + Send + 'static) {
        self.error.borrow_mut().take();
        self.pending = Some(FileJob::start(action));
    }

    fn complete(&mut self, ctx: &egui::Context) {
        match FileJob::poll(&mut self.pending, ctx) {
            Ok(Some(Ok((directory, entries)))) => {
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
            Ok(Some(Err(error))) | Err(error) => *self.error.borrow_mut() = Some(error.to_string()),
            Ok(None) => {}
        }
    }

    fn refresh(&mut self) {
        self.open_directory(&self.directory.clone());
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
        self.complete(ui.ctx());
        let mut open = None;
        let toolbar = egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .inner_margin(egui::Margin::symmetric(12, 8));
        egui::Panel::top("files-tools")
            .resizable(false)
            .frame(toolbar)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let parent = self
                        .directory
                        .parent()
                        .filter(|path| path.starts_with("/workspace"));
                    if ui
                        .add_enabled(parent.is_some(), egui::Button::new("Up"))
                        .clicked()
                    {
                        open = parent.map(|path| (path.to_path_buf(), true));
                    }
                    ui.add(egui::Label::new(self.directory.display().to_string()).truncate());
                    ui.separator();
                    if ui.button("New folder…").clicked() {
                        self.folder_name = Some(String::new());
                    }
                    if ui.button("Refresh").clicked() {
                        self.refresh();
                    }
                })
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
                        "1 item".into()
                    } else {
                        format!("{} items", self.entries.len())
                    });
                    if ui
                        .add_enabled(selected.is_some(), egui::Button::new("Open"))
                        .clicked()
                        && let Some(entry) = selected
                    {
                        open = Some((entry.path.clone(), entry.directory));
                    }
                    if ui
                        .add_enabled(selected.is_some(), egui::Button::new("Delete…"))
                        .clicked()
                        && let Some(entry) = selected
                    {
                        self.delete = Some((entry.path.clone(), entry.directory));
                    }
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(12))
            .show(ui, |ui| {
                if let Some(error) = self.error.borrow().as_deref() {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                if self.pending.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak("Loading files…");
                    });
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
                self.open_directory(&path);
            } else {
                self.open_file(&path, ui.ctx());
            }
        }
        if let Some(mut name) = self.folder_name.take() {
            let dialog = egui::Modal::new(egui::Id::unique("create-folder")).show(ui.ctx(), |ui| {
                ui.heading("New folder");
                let label = ui.label("Folder name");
                ui.text_edit_singleline(&mut name).labelled_by(label.id);
                ui.horizontal(|ui| (ui.button("Cancel").clicked(), ui.button("Create").clicked()))
                    .inner
            });
            if dialog.inner.1 {
                let path = Path::new(&name);
                if !matches!(path.components().next(), Some(Component::Normal(value)) if value == path.as_os_str())
                {
                    *self.error.borrow_mut() = Some("Enter one folder name.".into());
                } else {
                    let directory = self.directory.clone();
                    self.work(move || {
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
                ui.heading(format!("Delete {name}?"));
                ui.horizontal(|ui| (ui.button("Cancel").clicked(), ui.button("Delete").clicked()))
                    .inner
            });
            if confirm.inner.1 {
                let listed = self.directory.clone();
                self.work(move || {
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
