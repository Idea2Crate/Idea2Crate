use super::{Reset, WebApp, launcher::launch_with_reset};
use wasm_bindgen::{JsCast, JsValue};

pub async fn launch_from_page(
    input: JsValue,
    factory: eframe::AppCreator<'static>,
) -> Result<WebApp, JsValue> {
    let get = |key: &str| js_sys::Reflect::get(&input, &key.into()).ok();
    let reset = Reset {
        generation: get("generation")
            .and_then(|value| value.as_f64())
            .unwrap_or_default() as u32,
        callback: get("reset").and_then(|value| value.dyn_into().ok()),
    };
    launch_with_reset(factory, reset).await
}
