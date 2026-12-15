use crate::{Directory, DirectoryEntry, FileJob, Mode, Selection, directory_list, read_directory};
use idea2crate_ui::Text;
use std::path::{Path, PathBuf};

pub(crate) struct EmbeddedDialog {
    mode: Mode,
    directory: PathBuf,
    location: String,
    entries: Vec<DirectoryEntry>,
    selected: Option<PathBuf>,
    name: String,
    error: Option<String>,
    reading: Option<FileJob<Directory>>,
}

impl EmbeddedDialog {
    pub(super) fn new(ctx: &egui::Context, mode: Mode, directory: &Path) -> Self {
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

    pub(super) fn show(&mut self, ctx: &egui::Context) -> Option<Selection> {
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
