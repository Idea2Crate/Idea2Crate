//! A text editor using the same egui picker and file operations on every host.
use eframe::egui;
use idea2crate_file_dialog::{FileDialog, FileJob, Mode, Selection};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

const DRAFT: &str = "notes/draft.txt";

pub struct Notes {
    document: Document,
    windows: BTreeMap<egui::ViewportId, Arc<Mutex<Document>>>,
    next_window: u64,
    new_windows: Arc<AtomicUsize>,
}

#[derive(Default)]
struct Document {
    text: String,
    saved: Option<String>,
    path: Option<PathBuf>,
    dialog: Option<(Mode, FileDialog)>,
    replace: Option<PathBuf>,
    confirm_close: bool,
    closed: bool,
    edited: bool,
    status: String,
    pending: Option<FileJob<io::Result<Completed>>>,
}

enum Completed {
    Opened(PathBuf, String),
    Saved(PathBuf),
}

impl Notes {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self {
            document: Document {
                text: "First note".into(),
                path: Path::new(DRAFT).is_file().then(|| PathBuf::from(DRAFT)),
                ..Default::default()
            },
            windows: BTreeMap::new(),
            next_window: 0,
            new_windows: Arc::default(),
        }
    }

    fn add_window(&mut self, document: Document) {
        self.next_window += 1;
        let id = egui::ViewportId::from_hash_of(("notes-document", self.next_window));
        self.windows.insert(id, Arc::new(Mutex::new(document)));
    }

    fn open_document(&mut self, ctx: &egui::Context, path: PathBuf) {
        if self.document.path.as_ref() == Some(&path) {
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        } else if let Some((&id, _)) = self
            .windows
            .iter()
            .find(|(_, document)| document.lock().unwrap().path.as_ref() == Some(&path))
        {
            ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Focus);
        } else if self.document.path.is_none()
            && self.document.saved.is_none()
            && !self.document.edited
            && self.document.pending.is_none()
            && self.document.dialog.is_none()
        {
            self.document.open(path);
        } else {
            let mut document = Document::default();
            document.open(path);
            self.add_window(document);
        }
    }
}

impl Document {
    fn choose(&mut self, mode: Mode) {
        let directory = self
            .path
            .as_deref()
            .and_then(Path::parent)
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        self.dialog = Some((mode, FileDialog::new(mode, directory)));
    }

    fn open(&mut self, path: PathBuf) {
        self.pending = Some(FileJob::start(move || {
            let text = fs::read_to_string(&path)?;
            Ok(Completed::Opened(path, text))
        }));
    }

    fn complete(&mut self, ctx: &egui::Context) {
        match FileJob::poll(&mut self.pending, ctx) {
            Ok(Some(Ok(Completed::Opened(path, text)))) => {
                self.text = text;
                self.path = Some(path);
                self.edited = false;
                self.status = "Opened".into();
            }
            Ok(Some(Ok(Completed::Saved(path)))) => {
                self.path = Some(path);
                self.edited = false;
                self.status = "Saved".into();
            }
            Ok(Some(Err(error))) | Err(error) => {
                self.status = format!("File operation failed: {error}")
            }
            Ok(None) => {}
        }
    }

    fn save(&mut self) {
        if let Some(path) = self.path.clone() {
            let text = self.text.clone();
            self.pending = Some(FileJob::start(move || {
                fs::write(&path, text)?;
                Ok(Completed::Saved(path))
            }));
        } else {
            self.saved = Some(self.text.clone());
            self.status = "Saved".into();
            self.edited = false;
        }
    }

    fn save_as(&mut self, path: PathBuf) {
        let text = self.text.clone();
        self.pending = Some(FileJob::start(move || {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)?
                .write_all(text.as_bytes())?;
            Ok(Completed::Saved(path))
        }));
    }

    fn title(&self) -> String {
        let name = self.path.as_deref().and_then(Path::file_name);
        format!(
            "{} — Notes",
            name.map_or_else(|| "Untitled".into(), |name| name.to_string_lossy())
        )
    }
}

impl eframe::App for Notes {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let files = ui.input_mut(|input| std::mem::take(&mut input.raw.dropped_files));
        self.windows
            .retain(|_, document| !document.lock().unwrap().closed);
        for file in files {
            self.open_document(&ctx, file.path().to_owned());
        }
        let requested = self.new_windows.swap(0, Ordering::Relaxed);
        for _ in 0..requested {
            self.add_window(Document::default());
        }
        if self.document.show(ui) {
            self.add_window(Document::default());
        }
        for (&id, document) in &self.windows {
            let title = document.lock().unwrap().title();
            let document = document.clone();
            let new_windows = self.new_windows.clone();
            let builder = egui::ViewportBuilder::default()
                .with_title(title.clone())
                .with_inner_size([420.0, 360.0])
                .with_min_inner_size([220.0, 170.0]);
            ctx.show_viewport_deferred(id, builder, move |ui, class| {
                let mut document = document.lock().unwrap();
                let root = || ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                if ui.input(|input| input.viewport().close_requested()) {
                    if document.edited {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::CancelClose);
                        document.confirm_close = true;
                    } else {
                        document.closed = true;
                        root();
                        return;
                    }
                }
                if class == egui::ViewportClass::EmbeddedWindow
                    && ui.button("Close document").clicked()
                {
                    document.confirm_close = document.edited;
                    document.closed = !document.edited;
                }
                let new = document.show(ui);
                if new {
                    new_windows.fetch_add(1, Ordering::Relaxed);
                    ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                }
                if document.closed || document.title() != title {
                    ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                }
            });
        }
    }
}

impl Document {
    fn show(&mut self, ui: &mut egui::Ui) -> bool {
        self.complete(ui.ctx());
        let mut new =
            ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::N));
        let toolbar = egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .inner_margin(egui::Margin::symmetric(12, 8));
        egui::Panel::top("notes-tools")
            .resizable(false)
            .frame(toolbar)
            .show(ui, |ui| {
                ui.add_enabled_ui(self.pending.is_none(), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let action = |label| {
                            egui::Button::new(label)
                                .frame_when_inactive(false)
                                .min_size(egui::vec2(0.0, 26.0))
                        };
                        new |= ui.add(action("New")).clicked();
                        if ui.add(action("Open…")).clicked() {
                            self.choose(Mode::Open);
                        }
                        if ui.add(action("Save")).clicked() {
                            self.save();
                        }
                        if ui.add(action("Save as…")).clicked() {
                            self.choose(Mode::Save);
                        }
                        if (self.path.is_some() || self.saved.is_some())
                            && ui.add(action("Reopen saved")).clicked()
                        {
                            if let Some(path) = &self.path {
                                self.replace_document(path.clone());
                            } else if let Some(saved) = &self.saved {
                                self.text.clone_from(saved);
                                self.edited = false;
                                self.status = "Opened".into();
                            }
                        }
                    });
                });
            });
        egui::Panel::bottom("notes-status")
            .resizable(false)
            .frame(toolbar)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let path = self
                        .path
                        .as_deref()
                        .map_or_else(|| "Untitled".into(), |path| path.display().to_string());
                    let path_width = ui.available_width() * 0.45;
                    ui.add_sized(
                        [path_width, 0.0],
                        egui::Label::new(egui::RichText::new(path).weak())
                            .halign(egui::Align::Min)
                            .truncate(),
                    );
                    let status = if self.pending.is_some() {
                        "Working…"
                    } else if self.edited && self.status.is_empty() {
                        "Unsaved changes"
                    } else {
                        &self.status
                    };
                    if !status.is_empty() {
                        ui.separator();
                        ui.weak(status);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.weak("UTF-8")
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(14))
            .show(ui, |ui| {
                let height = ui.available_height();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let response = ui
                            .add_enabled(
                                self.pending.is_none(),
                                egui::TextEdit::multiline(&mut self.text)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(f32::INFINITY)
                                    .min_size(egui::vec2(0.0, height))
                                    .margin(0)
                                    .frame(egui::Frame::NONE)
                                    .hint_text("Note"),
                            )
                            .accessible_name("Note text");
                        if response.changed() {
                            self.edited = true;
                            self.status.clear();
                        }
                    });
            });
        if self.confirm_close || self.replace.is_some() {
            let dialog = egui::Modal::new(egui::Id::unique("discard-note")).show(ui.ctx(), |ui| {
                ui.heading("Discard unsaved changes?");
                ui.horizontal(|ui| {
                    (
                        ui.button("Cancel").clicked(),
                        ui.button("Discard").clicked(),
                    )
                })
                .inner
            });
            if dialog.inner.1 {
                self.closed = self.confirm_close;
                if let Some(path) = self.replace.take() {
                    self.open(path);
                }
            }
            if dialog.inner.0 || dialog.inner.1 || dialog.should_close() {
                self.confirm_close = false;
                self.replace = None;
            }
        }
        if let Some((mode, dialog)) = &mut self.dialog
            && let Some(result) = dialog.show(ui.ctx())
        {
            let mode = *mode;
            self.dialog = None;
            if let Selection::File(path) = result {
                match mode {
                    Mode::Open => self.replace_document(path),
                    Mode::Save => self.save_as(path),
                }
            }
        }
        new
    }

    fn replace_document(&mut self, path: PathBuf) {
        if self.edited && self.path.as_ref() != Some(&path) {
            self.replace = Some(path);
        } else {
            self.open(path);
        }
    }
}
