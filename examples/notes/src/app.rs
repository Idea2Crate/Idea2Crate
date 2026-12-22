//! A text editor using the same file selection and I/O interface on every host.
use eframe::egui::{
    self, Button, Key, Modifiers, RichText,
    text::{CCursor, CCursorRange},
};
use idea2crate_file_dialog::{FileDialog, FileJob, Mode, Selection};
use idea2crate_ui::{Text, confirm, count};
use idea2crate_virtual_desktop::desktop::tooltip;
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
    search: Option<String>,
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
        idea2crate_ui::setup(&cc.egui_ctx, [600.0, 440.0]);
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

    fn complete(&mut self, ctx: &egui::Context, editor: egui::Id) {
        let (path, status) = match FileJob::take_result(&mut self.pending) {
            Ok(Some(Completed::Opened(path, text))) => {
                self.text = text;
                self.search = None;
                egui::TextEdit::store_state(ctx, editor, Default::default());
                (path, Text::Opened)
            }
            Ok(Some(Completed::Saved(path))) => {
                // A save is a boundary even inside egui's normal typing interval.
                if let Some(mut state) = egui::TextEdit::load_state(ctx, editor) {
                    let mut undo = state.undoer();
                    undo.add_undo(&(
                        state.cursor.char_range().unwrap_or_default(),
                        self.text.clone(),
                    ));
                    state.set_undoer(undo);
                    state.store(ctx, editor);
                }
                (path, Text::Saved)
            }
            Err(error) => {
                self.status = Some(Status::Error(error));
                return;
            }
            Ok(None) => return,
        };
        self.edited = false;
        self.status = Some(Status::Text(status));
        if self.path.as_ref() != Some(&path) {
            self.path = Some(path);
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.title()));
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
                .with_inner_size([548.0, 380.0])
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

fn shortcut(ui: &egui::Ui, modifiers: Modifiers, key: Key) -> bool {
    ui.is_enabled() && ui.input_mut(|i| i.consume_key(modifiers, key))
}

impl Document {
    fn tools(&mut self, ui: &mut egui::Ui, editor: egui::Id) -> (bool, Option<CCursor>) {
        let command = Modifiers::COMMAND;
        let mut new = false;
        let mut find = false;
        ui.horizontal_wrapped(|ui| {
            let action = |ui: &mut egui::Ui, label: Text, modifiers, key| {
                let button = label.tag(ui.add(Button::new(label.get()).frame_when_inactive(false)));
                let hint = ui
                    .ctx()
                    .format_shortcut(&egui::KeyboardShortcut::new(modifiers, key));
                tooltip(&button, format!("{}  {hint}", label.get()));
                button.clicked() || shortcut(ui, modifiers, key)
            };
            let create = Text::New.tag(
                ui.add(
                    Button::new(
                        RichText::new(format!("+  {}", Text::New.get()))
                            .color(egui::Color32::from_rgb(60, 42, 0)),
                    )
                    .fill(egui::Color32::from_rgb(255, 208, 93))
                    .stroke(egui::Stroke::NONE),
                ),
            );
            tooltip(&create, Text::NewNoteWindow.get());
            new = create.clicked() || shortcut(ui, command, Key::N);
            if action(ui, Text::OpenMore, command, Key::O) {
                self.choose(ui.ctx(), Mode::Open);
            }
            let shift_save = command.plus(Modifiers::SHIFT);
            let save_as = shortcut(ui, shift_save, Key::S);
            if let Some(path) = self.path.clone() {
                if action(ui, Text::Save, command, Key::S) {
                    self.save(ui.ctx());
                }
                if action(ui, Text::SaveAs, shift_save, Key::S) || save_as {
                    self.choose(ui.ctx(), Mode::Save);
                }
                if Text::Reopen
                    .tag(ui.add(Button::new(Text::Reopen.get()).frame_when_inactive(false)))
                    .clicked()
                {
                    self.replace_document(ui.ctx(), path);
                }
            } else if action(ui, Text::SaveAs, command, Key::S) || save_as {
                self.choose(ui.ctx(), Mode::Save);
            }
            ui.separator();
            find = action(ui, Text::Find, command, Key::F);
        });
        (new, self.find_bar(ui, editor, find))
    }

    fn find_bar(&mut self, ui: &mut egui::Ui, editor: egui::Id, focus: bool) -> Option<CCursor> {
        let command = Modifiers::COMMAND;
        if focus {
            self.search.get_or_insert_default();
        }
        let query = self.search.as_mut()?;
        let mut close = shortcut(ui, Modifiers::NONE, Key::Escape);
        let mut previous = shortcut(ui, command.plus(Modifiers::SHIFT), Key::G);
        let mut next = shortcut(ui, command, Key::G);
        ui.horizontal_wrapped(|ui| {
            let id = ui.make_persistent_id("find-text");
            if focus {
                ui.memory_mut(|m| m.request_focus(id));
            }
            let field = Text::Search.tag(
                ui.add(
                    egui::TextEdit::singleline(query)
                        .id(id)
                        .hint_text(Text::Find.get())
                        .desired_width((ui.available_width() - 206.0).max(90.0)),
                ),
            );
            if field.lost_focus() && shortcut(ui, Modifiers::NONE, Key::Enter) {
                previous = ui.input(|i| i.modifiers.shift);
                next = !previous;
            }
            let matches = if query.is_empty() {
                0
            } else {
                self.text.matches(query.as_str()).count()
            };
            if matches == 0 && (next || previous) {
                field.request_focus();
            }
            if !query.is_empty() {
                ui.weak(if matches == 0 {
                    Text::NoResults.get().to_owned()
                } else {
                    count(matches, Text::OneMatch, Text::Matches)
                });
            }
            let step = |ui: &mut egui::Ui, label: Text, glyph, keys| {
                let button = label.tag(
                    ui.add_enabled(matches > 0, Button::new(glyph))
                        .accessible_name(label.get()),
                );
                let keys = ui
                    .ctx()
                    .format_shortcut(&egui::KeyboardShortcut::new(keys, Key::G));
                tooltip(&button, format!("{}  {keys}", label.get()));
                button.clicked()
            };
            previous |= step(ui, Text::FindPrevious, "↑", command.plus(Modifiers::SHIFT));
            next |= step(ui, Text::FindNext, "↓", command);
            let dismiss = ui.button("×").accessible_name("Esc");
            tooltip(&dismiss, "Esc");
            close |= dismiss.clicked();
        });
        if close {
            self.search = None;
            ui.memory_mut(|m| m.request_focus(editor));
        } else if (next || previous) && !query.is_empty() {
            return self.select_match(ui, editor, previous);
        }
        None
    }

    fn select_match(&self, ui: &egui::Ui, id: egui::Id, previous: bool) -> Option<CCursor> {
        use egui::TextBuffer;
        let query = self.search.as_deref()?;
        let mut state = egui::TextEdit::load_state(ui.ctx(), id)?;
        let current = state
            .cursor
            .char_range()
            .unwrap_or_default()
            .as_sorted_char_range();
        let cursor = if previous { current.start } else { current.end };
        let byte: usize = self.text.byte_index_from_char_index(cursor).into();
        let found = if previous {
            self.text[..byte]
                .rfind(query)
                .or_else(|| self.text.rfind(query))
        } else {
            self.text[byte..]
                .find(query)
                .map(|offset| byte + offset)
                .or_else(|| self.text.find(query))
        }?;
        let start = CCursor::new(self.text.char_index_from_byte_index(found.into()));
        let end = CCursor::new(start.index + query.chars().count());
        state
            .cursor
            .set_char_range(Some(CCursorRange::two(start, end)));
        state.store(ui.ctx(), id);
        ui.memory_mut(|m| m.request_focus(id));
        Some(start)
    }

    fn show(&mut self, ui: &mut egui::Ui) -> bool {
        let editor = ui.make_persistent_id("note-body");
        self.complete(ui.ctx(), editor);
        let toolbar = idea2crate_ui::toolbar(ui);
        let enabled = self.pending.is_none()
            && self.dialog.is_none()
            && !self.confirm_close
            && self.replace.is_none();
        let (new, found) = egui::Panel::top("notes-tools")
            .frame(toolbar)
            .show(ui, |ui| {
                ui.add_enabled_ui(enabled, |ui| self.tools(ui, editor))
                    .inner
            })
            .inner;
        egui::Panel::bottom("notes-status")
            .frame(toolbar)
            .show(ui, |ui| {
                // A text-only row measures shorter during egui's initial sizing pass.
                ui.set_min_height(ui.spacing().interact_size.y);
                ui.horizontal(|ui| {
                    if let Some(path) = &self.path {
                        let path = path.display().to_string();
                        ui.add_sized(
                            [ui.available_width() * 0.34, 0.0],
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
                        if ui.available_width() > 180.0 {
                            ui.weak("UTF-8");
                            ui.separator();
                        }
                        ui.weak(count(
                            self.text.chars().count(),
                            Text::OneCharacter,
                            Text::Characters,
                        ))
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().window_fill)
                    .inner_margin(egui::Margin::symmetric(24, 18)),
            )
            .show(ui, |ui| {
                let height = ui.available_height();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.pending.is_some() {
                            ui.disable();
                        }
                        let output = egui::TextEdit::multiline(&mut self.text)
                            .id(editor)
                            .font(egui::FontId::proportional(16.0))
                            .desired_width(f32::INFINITY)
                            .min_size(egui::vec2(0.0, height))
                            .margin(0)
                            .frame(egui::Frame::NONE)
                            .hint_text(Text::Note.get())
                            .show(ui);
                        if let Some(cursor) = found {
                            let rect = output
                                .galley
                                .pos_from_cursor(cursor)
                                .translate(output.galley_pos.to_vec2());
                            ui.scroll_to_rect(rect, Some(egui::Align::Center));
                        }
                        let response = Text::NoteText.tag(
                            output
                                .response
                                .response
                                .accessible_name(Text::NoteText.get()),
                        );
                        if response.changed() {
                            self.edited = true;
                            self.status = None;
                        }
                    });
            });
        if self.confirm_close || self.replace.is_some() {
            let decision = confirm(ui.ctx(), Text::Discard, |ui| {
                ui.heading(Text::DiscardChanges.get());
            });
            if decision == Some(true) {
                self.closed = self.confirm_close;
                if let Some(path) = self.replace.take() {
                    self.open(ui.ctx(), ui.ctx().viewport_id(), path);
                }
            }
            if decision.is_some() {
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
