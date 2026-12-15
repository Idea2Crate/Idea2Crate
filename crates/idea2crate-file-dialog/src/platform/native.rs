use crate::{FileJob, Mode, Selection};
use std::path::{Path, PathBuf};

pub(crate) struct Dialog {
    pending: Option<FileJob<Option<PathBuf>>>,
}

impl Dialog {
    pub fn new(ctx: &egui::Context, mode: Mode, directory: &Path) -> Self {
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

    pub fn show(&mut self, _ctx: &egui::Context) -> Option<Selection> {
        match FileJob::take_result(&mut self.pending) {
            Ok(result) => result.map(|path| path.map_or(Selection::Cancel, Selection::File)),
            Err(error) => Some(Selection::Failed(error)),
        }
    }
}

pub(crate) fn repaint_after_job(
    ctx: egui::Context,
    viewport: egui::ViewportId,
) -> impl FnOnce() + Send {
    move || ctx.request_repaint_of(viewport)
}
