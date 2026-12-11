//! Resolve missing egui glyphs using the browser's system fonts in a Worker.

use std::cell::OnceCell;

use eframe::egui::{
    ColorImage, FontFamily, GlyphBitmap, GlyphRasterizer, GlyphRasterizerRequest, MAX_GLYPH_SIZE,
    RasterizedGlyph, has_emoji_presentation, vec2,
};
use wasm_bindgen::JsCast as _;
use web_sys::{ContextAttributes2d, OffscreenCanvas, OffscreenCanvasRenderingContext2d};

// Leave room for antialiasing and subpixel offsets around the measured ink.
const MARGIN: f64 = 2.0;
const MISSING_GLYPH: &str = "\u{0378}";

thread_local! {
    // Canvas handles belong to their Worker, while egui's callback is Send + Sync.
    static CANVAS: OnceCell<Option<OffscreenCanvasRenderingContext2d>> = const { OnceCell::new() };
}

pub(super) fn rasterizer() -> GlyphRasterizer {
    GlyphRasterizer::new("i2app::worker_glyphs", |request| {
        CANVAS.with(|canvas| rasterize(canvas.get_or_init(create_context).as_ref()?, request))
    })
}

fn create_context() -> Option<OffscreenCanvasRenderingContext2d> {
    let options = ContextAttributes2d::new();
    options.set_will_read_frequently(true);
    OffscreenCanvas::new(1, 1)
        .ok()?
        .get_context_with_context_options("2d", options.as_ref())
        .ok()??
        .dyn_into()
        .ok()
}

fn rasterize(
    context: &OffscreenCanvasRenderingContext2d,
    request: &GlyphRasterizerRequest<'_>,
) -> Option<RasterizedGlyph> {
    if request.cluster.trim().is_empty()
        || !request.font_size_px.is_finite()
        || request.font_size_px <= 0.0
    {
        return None;
    }
    let family = match request.family {
        FontFamily::Monospace => "monospace",
        _ => "system-ui",
    };
    let font = format!("{}px {family}", request.font_size_px);
    context.set_font(&font);
    let metrics = context.measure_text(request.cluster).ok()?;
    let x = MARGIN + metrics.actual_bounding_box_left();
    let y = MARGIN + metrics.actual_bounding_box_ascent();
    let width = (x + metrics.actual_bounding_box_right() + MARGIN).ceil() as u32;
    let height = (y + metrics.actual_bounding_box_descent() + MARGIN).ceil() as u32;
    let size = [width as usize, height as usize];
    if size.iter().any(|&side| side == 0 || side > MAX_GLYPH_SIZE) {
        return None;
    }

    let canvas = context.canvas();
    if width > canvas.width() {
        canvas.set_width(width);
    }
    if height > canvas.height() {
        canvas.set_height(height);
    }
    context.set_font(&font);
    let draw = |text, color| {
        context.clear_rect(0.0, 0.0, f64::from(width), f64::from(height));
        context.set_fill_style_str(color);
        context
            .fill_text(text, x + f64::from(request.subpixel_offset_px), y)
            .ok()?;
        let pixels = context
            .get_image_data(0.0, 0.0, f64::from(width), f64::from(height))
            .ok()?;
        Some(pixels.data().0)
    };

    let pixels = draw(request.cluster, "white")?;
    if pixels == draw(MISSING_GLYPH, "white")?
        || pixels.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0)
    {
        return None;
    }
    // Colored emoji ignore the canvas fill color and must retain their colors in egui.
    let is_color =
        has_emoji_presentation(request.cluster) && pixels == draw(request.cluster, "black")?;
    Some(RasterizedGlyph {
        bitmap: GlyphBitmap {
            image: ColorImage::from_rgba_unmultiplied(size, &pixels),
            offset_px: vec2(-x as f32, -y as f32),
            is_color,
        },
        advance_px: metrics.width() as f32,
    })
}
