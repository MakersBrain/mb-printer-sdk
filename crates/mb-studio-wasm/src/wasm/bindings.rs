// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `#[wasm_bindgen]` exports of the Studio module: each wraps a plain
//! function of `src/lib.rs` under the name the printer module exports it by
//! today. `tests/engine_api.rs` reads them.
use wasm_bindgen::prelude::*;

fn set(object: &js_sys::Object, name: &str, value: &JsValue) {
    let _ = js_sys::Reflect::set(object, &JsValue::from_str(name), value);
}

fn sheet_error(error: super::SheetApiError) -> JsValue {
    let value = js_sys::Error::new(&error.message);
    let _ = js_sys::Reflect::set(
        value.as_ref(),
        &JsValue::from_str("code"),
        &JsValue::from_str(error.code),
    );
    if let Ok(json) = serde_json::to_string(&error.details)
        && let Ok(details) = js_sys::JSON::parse(&json)
    {
        let _ = js_sys::Reflect::set(value.as_ref(), &JsValue::from_str("details"), &details);
    }
    value.into()
}
fn materialize_error(error: super::MaterializeApiError) -> JsValue {
    let value = js_sys::Error::new(&error.message);
    let _ = js_sys::Reflect::set(
        value.as_ref(),
        &JsValue::from_str("version"),
        &JsValue::from_f64(f64::from(error.version)),
    );
    let _ = js_sys::Reflect::set(
        value.as_ref(),
        &JsValue::from_str("code"),
        &JsValue::from_str(error.code),
    );
    if let Ok(json) = serde_json::to_string(&error.details)
        && let Ok(details) = js_sys::JSON::parse(&json)
    {
        let _ = js_sys::Reflect::set(value.as_ref(), &JsValue::from_str("details"), &details);
    }
    value.into()
}
/// A page as `renderMonoPage` returns it and the printer module's `plan`
/// takes it: plain numbers, the packed rows as a `Uint8Array` and the media
/// in micrometres.
fn mono_page_value(page: &super::MonoPage) -> JsValue {
    let value = js_sys::Object::new();
    set(&value, "kind", &JsValue::from_str("mono"));
    set(
        &value,
        "width",
        &JsValue::from_f64(f64::from(page.raster.width())),
    );
    set(
        &value,
        "height",
        &JsValue::from_f64(f64::from(page.raster.height())),
    );
    set(&value, "dpi", &JsValue::from_f64(f64::from(page.dpi)));
    set(
        &value,
        "pixels",
        &js_sys::Uint8Array::from(page.raster.bytes()),
    );
    let media = js_sys::Object::new();
    set(
        &media,
        "widthUm",
        &JsValue::from_f64(page.media.width_um as f64),
    );
    set(
        &media,
        "heightUm",
        &JsValue::from_f64(page.media.height_um as f64),
    );
    set(
        &media,
        "continuous",
        &JsValue::from_bool(page.media.continuous),
    );
    set(&value, "media", &media);
    value.into()
}
#[wasm_bindgen(js_name=validateDocument)]
pub fn validate_document(input: &str) -> String {
    super::validate_document_json(input)
}
/// JSON `BuildInfo`: package name and version plus the git commit the
/// WebAssembly module was compiled from.
#[wasm_bindgen(js_name=buildInfo)]
pub fn build_info() -> String {
    super::build_info_json()
}
#[wasm_bindgen(js_name=evaluateTemplate)]
pub fn evaluate_template(input: &str, fields_json: &str) -> Result<String, JsValue> {
    super::evaluate_template_json(input, fields_json).map_err(|e| JsValue::from_str(&e))
}
#[wasm_bindgen(js_name=evaluateTemplateContext)]
pub fn evaluate_template_context(
    input: &str,
    fields_json: &str,
    locale: &str,
    current_date: &str,
) -> Result<String, JsValue> {
    super::evaluate_template_context_json(input, fields_json, locale, current_date)
        .map_err(|e| JsValue::from_str(&e))
}
#[wasm_bindgen(js_name=materializeRecord)]
pub fn materialize_record(
    document_json: &str,
    record_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    super::materialize_record_json(document_json, record_json, options_json)
        .map_err(materialize_error)
}
#[wasm_bindgen(js_name=planZoneBatch)]
pub fn plan_zone_batch(document_json: &str, input_json: &str) -> Result<String, JsValue> {
    super::plan_zone_batch_json(document_json, input_json).map_err(materialize_error)
}
#[wasm_bindgen(js_name=materializeZoneBatch)]
pub fn materialize_zone_batch(
    document_json: &str,
    records_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    super::materialize_zone_batch_json(document_json, records_json, options_json)
        .map_err(materialize_error)
}
#[wasm_bindgen(js_name=renderPacked)]
pub fn render_packed(input: &str) -> Result<Vec<u8>, JsValue> {
    super::render_packed(input).map_err(|e| JsValue::from_str(&e))
}
#[wasm_bindgen(js_name=renderPng)]
pub fn render_png(input: &str) -> Result<Vec<u8>, JsValue> {
    super::render_png(input).map_err(|e| JsValue::from_str(&e))
}
#[wasm_bindgen(js_name=measureDocument)]
pub fn measure_document(input: &str) -> Result<String, JsValue> {
    super::measure_document_json(input).map_err(|e| JsValue::from_str(&e))
}
#[wasm_bindgen(js_name=renderPdf)]
pub fn render_pdf(input: &str) -> Result<Vec<u8>, JsValue> {
    super::render_pdf(input).map_err(|e| JsValue::from_str(&e))
}
#[wasm_bindgen(js_name=renderBatchPdf)]
pub fn render_batch_pdf(input: &str) -> Result<Vec<u8>, JsValue> {
    super::render_batch_pdf(input).map_err(|e| JsValue::from_str(&e))
}
#[wasm_bindgen(js_name=planSheet)]
pub fn plan_sheet(
    plan_input_json: &str,
    layout_json: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    super::plan_sheet_json(plan_input_json, layout_json, options_json).map_err(sheet_error)
}
#[wasm_bindgen(js_name=buildSheetPdf)]
pub fn build_sheet_pdf(
    documents_json: &str,
    layout_json: &str,
    options_json: &str,
) -> Result<Vec<u8>, JsValue> {
    super::build_sheet_pdf_json(documents_json, layout_json, options_json).map_err(sheet_error)
}
#[wasm_bindgen(js_name=normalizePdf)]
pub fn normalize_pdf(bytes: Vec<u8>, dpi: u16, first_page_only: bool) -> Result<String, JsValue> {
    super::normalize_pdf_json(bytes, dpi, first_page_only).map_err(|e| JsValue::from_str(&e))
}
#[wasm_bindgen(js_name=extractLaPostePdf)]
pub fn extract_laposte_pdf(code: &str, bytes: Vec<u8>, dpi: u16) -> Result<String, JsValue> {
    super::extract_laposte_pdf_json(code, bytes, dpi).map_err(|e| JsValue::from_str(&e))
}
#[wasm_bindgen(js_name=renderMonoPage, unchecked_return_type = "MonoPage")]
pub fn render_mono_page(input: &str) -> Result<JsValue, JsValue> {
    let page = super::render_mono_page(input).map_err(|e| JsValue::from_str(&e))?;
    Ok(mono_page_value(&page))
}
