//! An isolated egui session has no enclosing window compositor.
pub(crate) use crate::desktop::{capture_canvas as capture, inline_tooltip as tooltip};
use crate::{BrowserSession, Clipboard};
use egui::Context;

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
