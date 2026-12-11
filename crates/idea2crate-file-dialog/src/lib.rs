//! A file chooser for egui, using the desktop that hosts the application.
use idea2crate_ui::{Text, tag};
use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
};

#[cfg(target_arch = "wasm32")]
mod browser;

/// Perform filesystem work outside the UI loop, including virtual desktop I/O.
pub struct FileJob<T>(mpsc::Receiver<io::Result<T>>);

impl<T: Send + 'static> FileJob<T> {
    pub fn start(
        ctx: &egui::Context,
        viewport: egui::ViewportId,
        operation: impl FnOnce() -> io::Result<T> + Send + 'static,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let viewport = if ctx.embed_viewports() {
            ctx.viewport_id()
        } else {
            viewport
        };
        let repaint = repaint_after_job(ctx.clone(), viewport);
        let task = Arc::new(Mutex::new(Some(move || {
            let _repaint = RepaintOnDrop(Some(repaint));
            // Drop the result sender before requesting repaint, including on unwind.
            let sender = sender;
            let _ = sender.send(operation());
        })));
        let run = move || {
            let task = task.lock().unwrap().take();
            if let Some(task) = task {
                task();
            }
        };
        if std::thread::Builder::new().spawn(run.clone()).is_err() {
            // Stock WebAssembly can still use platforms' immediate fallback.
            run();
        }
        Self(receiver)
    }

    pub fn take_result(job: &mut Option<Self>) -> io::Result<Option<T>> {
        let Some(pending) = job else { return Ok(None) };
        match pending.0.try_recv() {
            Ok(result) => {
                *job = None;
                result.map(Some)
            }
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => {
                *job = None;
                Err(io::Error::other(Text::MissingFileResult.get()))
            }
        }
    }
}

struct RepaintOnDrop<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> Drop for RepaintOnDrop<F> {
    fn drop(&mut self) {
        if let Some(repaint) = self.0.take() {
            repaint();
        }
    }
}

fn repaint_after_job(
    ctx: egui::Context,
    viewport: egui::ViewportId,
) -> impl FnOnce() + Send + 'static {
    let repaint = move || ctx.request_repaint_of(viewport);
    #[cfg(target_arch = "wasm32")]
    {
        // eframe's web repaint callback uses Window. Resume on the UI event
        // loop when the worker drops the completion sender.
        let (done, completed) = futures_channel::oneshot::channel::<()>();
        wasm_bindgen_futures::spawn_local(async move {
            let _ = completed.await;
            repaint();
        });
        move || drop(done)
    }
    #[cfg(not(target_arch = "wasm32"))]
    repaint
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Open,
    Save,
}

pub enum Selection {
    File(PathBuf),
    Cancel,
    Failed(io::Error),
}

pub struct FileDialog {
    #[cfg(not(target_arch = "wasm32"))]
    pending: Option<FileJob<Option<PathBuf>>>,
    #[cfg(target_arch = "wasm32")]
    browser: browser::Dialog,
}

impl FileDialog {
    /// Open a dialog for a file path. Call `show` until the selection is ready.
    pub fn new(ctx: &egui::Context, mode: Mode, directory: &Path) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let directory = directory.to_owned();
            let pending = FileJob::start(ctx, ctx.viewport_id(), move || {
                let dialog = rfd::FileDialog::new().set_directory(directory);
                Ok(match mode {
                    Mode::Open => dialog.pick_file(),
                    Mode::Save => dialog.save_file(),
                })
            });
            Self {
                pending: Some(pending),
            }
        }
        #[cfg(target_arch = "wasm32")]
        Self {
            browser: browser::Dialog::new(ctx, mode, directory),
        }
    }

    /// Render the standalone browser fallback or receive the desktop's selection.
    pub fn show(&mut self, _ctx: &egui::Context) -> Option<Selection> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            match FileJob::take_result(&mut self.pending) {
                Ok(result) => result.map(|path| path.map_or(Selection::Cancel, Selection::File)),
                Err(error) => Some(Selection::Failed(error)),
            }
        }
        #[cfg(target_arch = "wasm32")]
        self.browser.show(_ctx)
    }
}

#[cfg(target_arch = "wasm32")]
struct EmbeddedDialog {
    mode: Mode,
    directory: PathBuf,
    location: String,
    entries: Vec<DirectoryEntry>,
    selected: Option<PathBuf>,
    name: String,
    error: Option<String>,
    reading: Option<FileJob<Directory>>,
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
                for (index, name) in [Text::Name.get(), Text::Kind.get(), Text::Size.get()]
                    .into_iter()
                    .enumerate()
                {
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
                            let icon_width = 16.0;
                            let text_width =
                                (columns[0] - icon_width - ui.spacing().item_spacing.x).max(0.0);
                            let (icon, _) = ui.allocate_exact_size(
                                egui::vec2(icon_width, 28.0),
                                egui::Sense::hover(),
                            );
                            directory_icon(ui, icon.center(), entry.directory);
                            let response = ui.add_sized(
                                [text_width, 28.0],
                                egui::Button::new((
                                    entry.name.to_string_lossy(),
                                    egui::Atom::grow(),
                                ))
                                .selected(selected)
                                .frame(false)
                                .wrap_mode(egui::TextWrapMode::Truncate),
                            );
                            let response =
                                tag(&format!("entry:{}", entry.path.display()), response);
                            if response.clicked() {
                                clicked = Some((
                                    index,
                                    response.double_clicked() || response.triple_clicked(),
                                ));
                            }
                            let kind = if entry.directory {
                                Text::Folder.get()
                            } else {
                                Text::File.get()
                            };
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

fn directory_icon(ui: &egui::Ui, center: egui::Pos2, folder: bool) {
    let painter = ui.painter();
    if folder {
        let origin = center - egui::vec2(7.0, 6.0);
        let color = ui.visuals().selection.bg_fill;
        painter.rect_filled(
            egui::Rect::from_min_size(origin, egui::vec2(7.0, 5.0)),
            2,
            color,
        );
        painter.rect_filled(
            egui::Rect::from_min_size(origin + egui::vec2(0.0, 3.0), egui::vec2(14.0, 10.0)),
            2,
            color,
        );
    } else {
        let color = ui.visuals().weak_text_color();
        let page = egui::Rect::from_center_size(center, egui::vec2(10.0, 13.0));
        let stroke = egui::Stroke::new(1.0, color);
        painter.rect_stroke(page, 2, stroke, egui::StrokeKind::Inside);
        painter.hline(center.x - 2.5..=center.x + 2.5, center.y, stroke);
    }
}

#[cfg(target_arch = "wasm32")]
impl EmbeddedDialog {
    fn new(ctx: &egui::Context, mode: Mode, directory: &Path) -> Self {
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
        dialog.browse(ctx, directory);
        dialog
    }

    fn browse(&mut self, ctx: &egui::Context, directory: &Path) {
        let directory = directory.to_owned();
        self.reading = Some(FileJob::start(ctx, ctx.viewport_id(), move || {
            read_directory(&directory)
        }));
    }

    fn receive_directory(&mut self) {
        match FileJob::take_result(&mut self.reading) {
            Ok(Some((directory, entries))) => {
                self.location = directory.display().to_string();
                self.directory = directory;
                self.entries = entries;
                self.selected = None;
                self.error = None;
            }
            Err(error) => {
                self.error = Some(Text::CouldNotOpenFolder.with(error));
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
                matches!(name.components().next(), Some(std::path::Component::Normal(value)) if value == name.as_os_str())
                    .then(|| self.directory.join(name))
            }
        }
    }

    fn show(&mut self, ctx: &egui::Context) -> Option<Selection> {
        self.receive_directory();
        let title = if self.mode == Mode::Open {
            Text::OpenFile
        } else {
            Text::SaveFile
        };
        let mut result = None;
        let dialog = egui::Modal::new(egui::Id::unique("idea2crate-file-dialog")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 32.0).clamp(120.0, 460.0));
            ui.heading(title.get());
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.directory.parent().is_some(),
                        egui::Button::new(Text::Up.get()),
                    )
                    .clicked()
                    && let Some(parent) = self.directory.parent().map(Path::to_owned)
                {
                    self.browse(ctx, &parent);
                }
                let label = ui.label(Text::Folder.get());
                let location = ui
                    .text_edit_singleline(&mut self.location)
                    .labelled_by(label.id);
                if Text::Go.button(ui).clicked()
                    || (location.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter)))
                {
                    self.browse(ctx, &PathBuf::from(&self.location));
                }
            });
            ui.separator();
            let list_height = (ctx.content_rect().height() - 240.0).clamp(64.0, 250.0);
            if let Some((index, activate)) =
                directory_list(ui, &self.entries, self.selected.as_deref(), list_height)
                && self.reading.is_none()
            {
                let entry = &self.entries[index];
                self.selected = Some(entry.path.clone());
                if activate && entry.directory {
                    self.browse(ctx, &entry.path.clone());
                } else if !entry.directory && self.mode == Mode::Save {
                    self.name = entry.name.to_string_lossy().into_owned();
                } else if activate {
                    result = Some(Selection::File(entry.path.clone()));
                }
            }
            if self.mode == Mode::Save {
                let label = ui.label(Text::FileName.get());
                Text::FileName.tag(
                    ui.text_edit_singleline(&mut self.name)
                        .labelled_by(label.id),
                );
            }
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            if self.reading.is_some() {
                ui.weak(Text::LoadingFiles.get());
            }
            ui.horizontal(|ui| {
                if Text::Cancel.button(ui).clicked() {
                    result = Some(Selection::Cancel);
                }
                let selected_folder = self
                    .entries
                    .iter()
                    .find(|entry| entry.directory && Some(&entry.path) == self.selected.as_ref());
                let path = selected_folder
                    .map(|entry| entry.path.clone())
                    .or_else(|| self.selected_file());
                if title.enabled_button(ui, path.is_some()).clicked()
                    && let Some(path) = path
                {
                    if selected_folder.is_some() {
                        self.browse(ctx, &path);
                    } else {
                        result = Some(Selection::File(path));
                    }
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
