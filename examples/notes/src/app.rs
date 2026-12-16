//! A text editor using the same file selection and I/O interface on every host.
use eframe::egui;
use idea2crate_file_dialog::{FileDialog, FileJob, Mode, Selection};
use idea2crate_ui::Text;
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

pub struct Notes {
    document: Document,
    windows: BTreeMap<egui::ViewportId, Arc<Mutex<Document>>>,
    next_window: u64,
    new_windows: Arc<AtomicUsize>,
}

#[derive(Default)]
struct Document {
    text: String,
    path: Option<PathBuf>,
    dialog: Option<(Mode, FileDialog)>,
    replace: Option<PathBuf>,
    confirm_close: bool,
    closed: bool,
    edited: bool,
    status: Option<Status>,
    pending: Option<FileJob<Completed>>,
}

enum Completed {
    Opened(PathBuf, String),
    Saved(PathBuf),
}

enum Status {
    Text(Text),
    Error(std::io::Error),
}

impl Notes {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let notes = Self {
            document: Document::default(),
            windows: BTreeMap::new(),
            next_window: 0,
            new_windows: Arc::default(),
        };
        cc.egui_ctx
            .send_viewport_cmd(egui::ViewportCommand::Title(notes.document.title()));
        notes
    }

    fn add_window(&mut self, document: impl FnOnce(egui::ViewportId) -> Document) {
        self.next_window += 1;
        let id = egui::ViewportId::from_hash_of(("notes-document", self.next_window));
        self.windows.insert(id, Arc::new(Mutex::new(document(id))));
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
            && !self.document.edited
            && self.document.pending.is_none()
            && self.document.dialog.is_none()
        {
            self.document.open(ctx, egui::ViewportId::ROOT, path);
        } else {
            self.add_window(|id| {
                let mut document = Document::default();
                document.open(ctx, id, path);
                document
            });
        }
    }
}

impl Document {
    fn choose(&mut self, ctx: &egui::Context, mode: Mode) {
        let directory = self
            .path
            .as_deref()
            .and_then(Path::parent)
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        self.dialog = Some((mode, FileDialog::new(ctx, mode, directory)));
    }

    fn open(&mut self, ctx: &egui::Context, viewport: egui::ViewportId, path: PathBuf) {
        self.pending = Some(FileJob::start(ctx, viewport, move || {
            let text = fs::read_to_string(&path)?;
            Ok(Completed::Opened(path, text))
        }));
    }

    fn complete(&mut self) {
        match FileJob::take_result(&mut self.pending) {
            Ok(Some(Completed::Opened(path, text))) => {
                self.text = text;
                self.path = Some(path);
                self.edited = false;
                self.status = Some(Status::Text(Text::Opened));
            }
            Ok(Some(Completed::Saved(path))) => {
                self.path = Some(path);
                self.edited = false;
                self.status = Some(Status::Text(Text::Saved));
            }
            Err(error) => self.status = Some(Status::Error(error)),
            Ok(None) => {}
        }
    }

    fn save(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.path.clone() {
            let text = self.text.clone();
            self.pending = Some(FileJob::start(ctx, ctx.viewport_id(), move || {
                fs::write(&path, text)?;
                Ok(Completed::Saved(path))
            }));
        }
    }

    fn save_as(&mut self, ctx: &egui::Context, path: PathBuf) {
        let text = self.text.clone();
        self.pending = Some(FileJob::start(ctx, ctx.viewport_id(), move || {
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
            "{} — {}",
            name.map_or_else(
                || Text::Untitled.get().into(),
                |name| name.to_string_lossy()
            ),
            Text::Notes.get()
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
            self.add_window(|_| Document::default());
        }
        if self.document.show(ui) {
            self.add_window(|_| Document::default());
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
                    && Text::CloseDocument.button(ui).clicked()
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
        let title = self.title();
        self.complete();
        let updated_title = self.title();
        if updated_title != title {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Title(updated_title));
        }
        let mut new =
            ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::N));
        let toolbar = egui::Frame::new()
            .fill(ui.visuals().panel_fill)
            .inner_margin(egui::Margin::symmetric(12, 8));
        egui::Panel::top("notes-tools")
            .resizable(false)
            .frame(toolbar)
            .show(ui, |ui| {
                ui.add_enabled_ui(self.pending.is_none() && self.dialog.is_none(), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let action = |ui: &mut egui::Ui, text: Text, primary: bool| {
                            text.tag(
                                ui.add(
                                    egui::Button::new(text.get())
                                        .frame_when_inactive(primary)
                                        .min_size(egui::vec2(0.0, 26.0)),
                                ),
                            )
                        };
                        let create = action(ui, Text::New, false);
                        idea2crate_virtual_desktop::desktop::tooltip(
                            &create,
                            Text::NewNoteWindow.get(),
                        );
                        new |= create.clicked();
                        if action(ui, Text::OpenMore, false).clicked() {
                            self.choose(ui.ctx(), Mode::Open);
                        }
                        ui.separator();
                        if self.path.is_some() && action(ui, Text::Save, true).clicked() {
                            self.save(ui.ctx());
                        }
                        if action(ui, Text::SaveAs, self.path.is_none()).clicked() {
                            self.choose(ui.ctx(), Mode::Save);
                        }
                        if let Some(path) = self.path.clone()
                            && action(ui, Text::Reopen, false).clicked()
                        {
                            self.replace_document(ui.ctx(), path);
                        }
                    });
                });
            });
        egui::Panel::bottom("notes-status")
            .resizable(false)
            .frame(toolbar)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(path) = &self.path {
                        let path = path.display().to_string();
                        ui.add_sized(
                            [ui.available_width() * 0.45, 0.0],
                            egui::Label::new(egui::RichText::new(path).weak())
                                .halign(egui::Align::Min)
                                .truncate(),
                        );
                    }
                    let status = if self.pending.is_some() {
                        Some(&Status::Text(Text::Working))
                    } else if self.edited && self.status.is_none() {
                        Some(&Status::Text(Text::Unsaved))
                    } else {
                        self.status.as_ref()
                    };
                    if let Some(status) = status {
                        match status {
                            Status::Text(text) => {
                                text.tag(ui.weak(text.get()));
                            }
                            Status::Error(error) => {
                                ui.weak(Text::FileOperationFailed.with(error));
                            }
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.weak("UTF-8")
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(egui::Margin::symmetric(24, 18)),
            )
            .show(ui, |ui| {
                let height = ui.available_height();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let response = Text::NoteText.tag(
                            ui.add_enabled(
                                self.pending.is_none(),
                                egui::TextEdit::multiline(&mut self.text)
                                    .font(egui::TextStyle::Body)
                                    .desired_width(f32::INFINITY)
                                    .min_size(egui::vec2(0.0, height))
                                    .margin(0)
                                    .frame(egui::Frame::NONE)
                                    .hint_text(Text::Note.get()),
                            )
                            .accessible_name(Text::NoteText.get()),
                        );
                        if response.changed() {
                            self.edited = true;
                            self.status = None;
                        }
                    });
            });
        if self.confirm_close || self.replace.is_some() {
            let dialog = egui::Modal::new(egui::Id::unique("discard-note")).show(ui.ctx(), |ui| {
                ui.heading(Text::DiscardChanges.get());
                ui.horizontal(|ui| {
                    (
                        Text::Cancel.button(ui).clicked(),
                        Text::Discard.button(ui).clicked(),
                    )
                })
                .inner
            });
            if dialog.inner.1 {
                self.closed = self.confirm_close;
                if let Some(path) = self.replace.take() {
                    self.open(ui.ctx(), ui.ctx().viewport_id(), path);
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
            match result {
                Selection::File(path) => match mode {
                    Mode::Open => self.replace_document(ui.ctx(), path),
                    Mode::Save => self.save_as(ui.ctx(), path),
                },
                Selection::Failed(error) => self.status = Some(Status::Error(error)),
                Selection::Cancel => {}
            }
        }
        new
    }

    fn replace_document(&mut self, ctx: &egui::Context, path: PathBuf) {
        if self.edited && self.path.as_ref() != Some(&path) {
            self.replace = Some(path);
        } else {
            self.open(ctx, ctx.viewport_id(), path);
        }
    }
}
