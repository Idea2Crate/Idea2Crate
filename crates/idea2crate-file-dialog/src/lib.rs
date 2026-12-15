//! A file chooser for egui, using the desktop that hosts the application.
use idea2crate_ui::{Text, tag};
use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
};

mod platform;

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
        let repaint = platform::repaint_after_job(ctx.clone(), viewport);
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

pub struct FileDialog(platform::Dialog);

impl FileDialog {
    /// Open a dialog for a file path. Call `show` until the selection is ready.
    pub fn new(ctx: &egui::Context, mode: Mode, directory: &Path) -> Self {
        Self(platform::Dialog::new(ctx, mode, directory))
    }

    /// Poll the same selection contract for both system and embedded dialogs.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<Selection> {
        self.0.show(ctx)
    }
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
