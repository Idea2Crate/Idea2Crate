//! An egui file picker for the filesystem exposed to the current process.
use std::{
    ffi::OsString,
    fs, io,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

/// Perform filesystem work outside the UI loop, including virtual desktop I/O.
pub struct FileJob<T>(mpsc::Receiver<T>);

impl<T: Send + 'static> FileJob<T> {
    pub fn start(operation: impl FnOnce() -> T + Send + 'static) -> Self {
        let (sender, receiver) = mpsc::channel();
        let operation = Arc::new(Mutex::new(Some(operation)));
        let run = {
            let operation = operation.clone();
            move || {
                if let Some(operation) = operation.lock().unwrap().take() {
                    let _ = sender.send(operation());
                }
            }
        };
        if std::thread::Builder::new().spawn(run.clone()).is_err() {
            // Stock WebAssembly can still use platforms' immediate fallback.
            run();
        }
        Self(receiver)
    }

    pub fn poll(job: &mut Option<Self>, ctx: &egui::Context) -> io::Result<Option<T>> {
        let Some(pending) = job else { return Ok(None) };
        match pending.0.try_recv() {
            Ok(result) => {
                *job = None;
                Ok(Some(result))
            }
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(16));
                Ok(None)
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                *job = None;
                Err(io::Error::other("File operation ended without a result"))
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Open,
    Save,
}

pub enum Selection {
    File(PathBuf),
    Cancel,
}

pub struct FileDialog {
    mode: Mode,
    directory: PathBuf,
    location: String,
    entries: Vec<DirectoryEntry>,
    selected: Option<PathBuf>,
    name: String,
    error: Option<String>,
    reading: Option<FileJob<io::Result<Directory>>>,
}

pub type Directory = (PathBuf, Vec<DirectoryEntry>);

pub struct DirectoryEntry {
    pub path: PathBuf,
    pub name: OsString,
    pub directory: bool,
    pub size: u64,
}

/// Display a selectable directory listing. The second value indicates activation.
pub fn directory_list(
    ui: &mut egui::Ui,
    entries: &[DirectoryEntry],
    selected: Option<&Path>,
    max_height: f32,
) -> Option<(usize, bool)> {
    let width = (ui.available_width() - ui.spacing().item_spacing.x * 2.0).max(0.0);
    let columns = [width * 0.56, width * 0.23, width * 0.21];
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
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(5)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for (index, name) in ["Name", "Kind", "Size"].into_iter().enumerate() {
                    cell(ui, index, 24.0, egui::RichText::new(name).weak());
                }
            });
        });
    let mut clicked = None;
    egui::ScrollArea::vertical()
        .max_height((max_height - 24.0 - ui.spacing().item_spacing.y).max(0.0))
        .show(ui, |ui| {
            for (index, entry) in entries.iter().enumerate() {
                let selected = selected == Some(entry.path.as_path());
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
                            let response = ui.add_sized(
                                [columns[0], 28.0],
                                egui::Button::new((
                                    entry.name.to_string_lossy(),
                                    egui::Atom::grow(),
                                ))
                                .selected(selected)
                                .frame(false)
                                .wrap_mode(egui::TextWrapMode::Truncate),
                            );
                            if response.clicked() {
                                clicked = Some((
                                    index,
                                    response.double_clicked() || response.triple_clicked(),
                                ));
                            }
                            let kind = if entry.directory { "Folder" } else { "File" };
                            let size = if entry.directory {
                                "—".to_owned()
                            } else if entry.size >= 1024 {
                                format!("{:.1} KiB", entry.size as f64 / 1024.0)
                            } else {
                                format!("{} B", entry.size)
                            };
                            cell(ui, 1, 28.0, kind.into());
                            cell(ui, 2, 28.0, size.into());
                        });
                    });
            }
        });
    clicked
}

impl FileDialog {
    pub fn new(mode: Mode, directory: &Path) -> Self {
        let mut dialog = Self {
            mode,
            directory: directory.to_owned(),
            location: directory.display().to_string(),
            entries: Vec::new(),
            selected: None,
            name: String::new(),
            error: None,
            reading: None,
        };
        dialog.browse(directory);
        dialog
    }

    fn browse(&mut self, directory: &Path) {
        let directory = directory.to_owned();
        self.reading = Some(FileJob::start(move || read_directory(&directory)));
    }

    fn receive_directory(&mut self, ctx: &egui::Context) {
        match FileJob::poll(&mut self.reading, ctx) {
            Ok(Some(Ok((directory, entries)))) => {
                self.location = directory.display().to_string();
                self.directory = directory;
                self.entries = entries;
                self.selected = None;
                self.error = None;
            }
            Ok(Some(Err(error))) | Err(error) => {
                self.error = Some(format!("Could not open folder: {error}"));
            }
            Ok(None) => {}
        }
    }

    fn selected_file(&self) -> Option<PathBuf> {
        if self.reading.is_some() {
            return None;
        }
        match self.mode {
            Mode::Open => self.selected.clone(),
            Mode::Save => {
                let name = Path::new(&self.name);
                matches!(name.components().next(), Some(Component::Normal(value)) if value == name.as_os_str())
                    .then(|| self.directory.join(name))
            }
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<Selection> {
        self.receive_directory(ctx);
        let title = if self.mode == Mode::Open {
            "Open file"
        } else {
            "Save file"
        };
        let mut result = None;
        let dialog = egui::Modal::new(egui::Id::unique("idea2crate-file-dialog")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 32.0).clamp(120.0, 460.0));
            ui.heading(title);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.directory.parent().is_some(), egui::Button::new("Up"))
                    .clicked()
                    && let Some(parent) = self.directory.parent().map(Path::to_owned)
                {
                    self.browse(&parent);
                }
                let label = ui.label("Folder");
                let location = ui
                    .text_edit_singleline(&mut self.location)
                    .labelled_by(label.id);
                if ui.button("Go").clicked()
                    || (location.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter)))
                {
                    self.browse(&PathBuf::from(&self.location));
                }
            });
            ui.separator();
            let list_height = (ctx.content_rect().height() - 240.0).clamp(64.0, 250.0);
            if let Some((index, activate)) =
                directory_list(ui, &self.entries, self.selected.as_deref(), list_height)
                && self.reading.is_none()
            {
                let entry = &self.entries[index];
                if entry.directory {
                    self.browse(&entry.path.clone());
                } else {
                    self.selected = Some(entry.path.clone());
                    if self.mode == Mode::Save {
                        self.name = entry.name.to_string_lossy().into_owned();
                    } else if activate {
                        result = Some(Selection::File(entry.path.clone()));
                    }
                }
            }
            if self.mode == Mode::Save {
                let label = ui.label("File name");
                ui.text_edit_singleline(&mut self.name)
                    .labelled_by(label.id);
            }
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            if self.reading.is_some() {
                ui.spinner();
            }
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    result = Some(Selection::Cancel);
                }
                let path = self.selected_file();
                if ui
                    .add_enabled(path.is_some(), egui::Button::new(title))
                    .clicked()
                    && let Some(path) = path
                {
                    result = Some(Selection::File(path));
                }
            });
        });
        result.or_else(|| dialog.should_close().then_some(Selection::Cancel))
    }
}

pub fn read_directory(path: &Path) -> io::Result<Directory> {
    let path = fs::canonicalize(path)?;
    let mut entries = fs::read_dir(&path)
        .map_err(|error| io::Error::new(error.kind(), format!("list {}: {error}", path.display())))?
        .filter_map(Result::ok)
        .filter_map(|item| {
            let path = item.path();
            let metadata = fs::metadata(&path).ok()?;
            let kind = metadata.file_type();
            (kind.is_dir() || kind.is_file()).then(|| DirectoryEntry {
                path,
                name: item.file_name(),
                directory: kind.is_dir(),
                size: metadata.len(),
            })
        })
        .collect::<Vec<_>>();
    entries.sort_by(|left, right| {
        right
            .directory
            .cmp(&left.directory)
            .then_with(|| left.name.cmp(&right.name))
    });
    Ok((path, entries))
}
