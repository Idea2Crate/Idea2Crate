mod embedded;

use crate::{Mode, Selection, read_directory};
use embedded::EmbeddedDialog;
use js_sys::{Array, Function, Promise, Reflect};
use std::{
    io,
    path::{Path, PathBuf},
    sync::mpsc,
};
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::{JsFuture, spawn_local};

pub(crate) enum Dialog {
    Desktop(mpsc::Receiver<Selection>),
    Standalone(EmbeddedDialog),
}

impl Dialog {
    pub fn new(ctx: &egui::Context, mode: Mode, directory: &Path) -> Self {
        let global = js_sys::global();
        let Some(choose) = Reflect::get(&global, &"i2appChooseFile".into())
            .ok()
            .and_then(|value| value.dyn_into::<Function>().ok())
        else {
            return Self::Standalone(EmbeddedDialog::new(ctx, mode, directory));
        };
        let list = Closure::wrap(
            Box::new(list_directory) as Box<dyn Fn(String) -> Result<JsValue, JsValue>>
        );
        let result = choose.call3(
            &global,
            &JsValue::from_bool(mode == Mode::Save),
            &JsValue::from_str(&directory.to_string_lossy()),
            list.as_ref(),
        );
        let (sender, receiver) = mpsc::channel();
        let repaint = repaint_after_job(ctx.clone(), ctx.viewport_id());
        spawn_local(async move {
            let result = match result {
                Ok(promise) => JsFuture::from(Promise::resolve(&promise)).await,
                Err(error) => Err(error),
            };
            let selection = match result {
                Ok(value) => value.as_string().map_or(Selection::Cancel, |path| {
                    Selection::File(PathBuf::from(path))
                }),
                Err(error) => {
                    let message = error.as_string().or_else(|| {
                        error
                            .dyn_ref::<js_sys::Error>()
                            .map(|error| error.message().into())
                    });
                    Selection::Failed(io::Error::other(
                        message
                            .unwrap_or_else(|| idea2crate_ui::Text::MissingFileResult.get().into()),
                    ))
                }
            };
            drop(list);
            let _ = sender.send(selection);
            repaint();
        });
        Self::Desktop(receiver)
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<Selection> {
        match self {
            Self::Desktop(receiver) => receiver.try_recv().ok(),
            Self::Standalone(dialog) => dialog.show(ctx),
        }
    }
}

fn list_directory(path: String) -> Result<JsValue, JsValue> {
    let (directory, entries) =
        read_directory(Path::new(&path)).map_err(|error| JsValue::from_str(&error.to_string()))?;
    let files = Array::new();
    for entry in entries {
        files.push(&Array::of2(
            &JsValue::from_str(&entry.name.to_string_lossy()),
            &JsValue::from_bool(entry.directory),
        ));
    }
    Ok(Array::of2(&JsValue::from_str(&directory.to_string_lossy()), &files).into())
}

pub(crate) fn repaint_after_job(
    ctx: egui::Context,
    viewport: egui::ViewportId,
) -> impl FnOnce() + Send + 'static {
    let repaint = move || ctx.request_repaint_of(viewport);
    // eframe's web repaint callback uses Window. Resume on the UI event
    // loop when the worker drops the completion sender.
    let (done, completed) = futures_channel::oneshot::channel::<()>();
    wasm_bindgen_futures::spawn_local(async move {
        let _ = completed.await;
        repaint();
    });
    move || drop(done)
}
