//! An isolated egui session has no enclosing window compositor.
use crate::{BrowserSession, Clipboard, desktop::CapturedDesktop};
use egui::Context;
use std::sync::mpsc::SyncSender;

#[derive(Default)]
pub(crate) struct Surface {
    pub(crate) clipboard: Option<Clipboard>,
}

pub(crate) fn write_clipboard(session: &BrowserSession, clipboard: Option<Clipboard>) {
    session.0.lock().surface.clipboard = clipboard;
}

pub(crate) fn drawing_child(_: &Context) -> bool {
    false
}

pub(crate) fn pointer(_: &Context) -> Option<crate::PointerSnapshot> {
    None
}

pub(crate) fn capture(ctx: &Context, sender: SyncSender<CapturedDesktop>) {
    let desktop = crate::desktop::Desktop::attached(ctx);
    crate::desktop::capture_canvas(ctx, desktop, sender);
}
