use std::{
    sync::{Arc, mpsc},
    time::Duration,
};

use egui::{ColorImage, Context, Rect};

use super::Desktop;
use crate::BrowserSession;

const READBACK_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureError {
    Empty,
    TextureLimit(usize),
    ReadbackFailed,
}

/// The rendered canvas and its window targets in back-to-front paint order.
pub struct CapturedDesktop {
    pub pixels: Arc<ColorImage>,
    pub windows: Vec<Rect>,
}

/// One eframe canvas readback. Dropping the request discards late frames.
#[must_use]
pub struct CaptureRequest {
    result: mpsc::Receiver<CapturedDesktop>,
    deadline: f64,
}

/// Request a desktop capture when hosted, or a canvas screenshot otherwise.
pub fn request_capture(ctx: &Context) -> Result<CaptureRequest, CaptureError> {
    ctx.input(|input| {
        let size: [f32; 2] = (input.viewport_rect().size() * input.pixels_per_point()).into();
        validate_size(
            size.map(|side| side.round() as usize),
            input.max_texture_side,
        )
    })?;

    let (sender, result) = mpsc::sync_channel(1);
    let request = CaptureRequest {
        result,
        deadline: ctx.time() + READBACK_TIMEOUT.as_secs_f64(),
    };
    let desktop = BrowserSession::attached(ctx).map(|sandbox| Desktop { sandbox });
    #[cfg(all(feature = "launcher", target_arch = "wasm32"))]
    if desktop.as_ref().is_some_and(Desktop::is_hosted) {
        crate::web::capture_workspace(ctx, sender);
        return Ok(request);
    }
    let ctx_for_callback = ctx.clone();
    ctx.request_screenshot(move |pixels| {
        let windows = desktop.map_or_else(Vec::new, |desktop| {
            desktop.capture_window_rects(&ctx_for_callback)
        });
        if sender.try_send(CapturedDesktop { pixels, windows }).is_ok() {
            ctx_for_callback.request_repaint();
        }
    });
    Ok(request)
}

impl CaptureRequest {
    /// Poll once per UI pass. A completed result must be consumed only once.
    pub fn poll(&self, ctx: &Context) -> Option<Result<CapturedDesktop, CaptureError>> {
        let remaining = self.deadline - ctx.time();
        let capture = match self.result.try_recv() {
            Ok(capture) if remaining > 0.0 => capture,
            Err(mpsc::TryRecvError::Empty) if remaining > 0.0 => {
                ctx.request_repaint_after(Duration::from_secs_f64(remaining));
                return None;
            }
            _ => return Some(Err(CaptureError::ReadbackFailed)),
        };
        let limit = ctx.input(|input| input.max_texture_side);
        let [width, height] = [capture.pixels.width(), capture.pixels.height()];
        if let Err(error) = validate_size([width, height], limit) {
            return Some(Err(error));
        }
        // A failed WebGL read can return a zero-filled buffer.
        if (0..height).all(|y| (0..width).all(|x| capture.pixels[(x, y)].a() == 0)) {
            return Some(Err(CaptureError::Empty));
        }
        Some(Ok(capture))
    }
}

fn validate_size(size: [usize; 2], limit: usize) -> Result<(), CaptureError> {
    if size.contains(&0) {
        Err(CaptureError::Empty)
    } else if size.into_iter().any(|side| side > limit) {
        Err(CaptureError::TextureLimit(limit))
    } else {
        Ok(())
    }
}
