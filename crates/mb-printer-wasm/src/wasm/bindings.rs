// SPDX-License-Identifier: AGPL-3.0-or-later
use super::{ErrorCode, ErrorDetails, PlanBytes, PrinterError};
use mb_printer_core::protocol::Plan;
use mb_printer_executor::{
    Cancellation, ExecuteError, ExecutionOptions, NeverCancelled, Progress, ReferenceTiming,
    execute_with_options,
};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

fn set(object: &js_sys::Object, name: &str, value: &JsValue) {
    let _ = js_sys::Reflect::set(object, &JsValue::from_str(name), value);
}

/// The wire error of section 8.2 (story E2-37): a plain object of
/// `version` 1, the `code`, its fixed `message` and the `details` when there
/// are any, as `PrinterError::wire_json` writes it. The error's text, which
/// can hold request data, stays in WebAssembly.
fn wire(error: &PrinterError) -> JsValue {
    let value = js_sys::Object::new();
    set(&value, "version", &JsValue::from_f64(1.0));
    set(&value, "code", &JsValue::from_str(error.code().as_str()));
    set(&value, "message", &JsValue::from_str(error.message()));
    let details = error.details();
    if !details.is_empty() {
        let object = js_sys::Object::new();
        for (name, index) in [
            ("item", details.item),
            ("page", details.page),
            ("action", details.action),
        ] {
            if let Some(index) = index {
                set(&object, name, &JsValue::from_f64(f64::from(index)));
            }
        }
        if let Some(field) = details.field {
            set(&object, "field", &JsValue::from_str(field));
        }
        set(&value, "details", &object);
    }
    value.into()
}

/// The wire error of `code` for `text`.
fn wire_code(code: ErrorCode, text: &'static str) -> JsValue {
    wire(&PrinterError::new(code, text))
}

/// The plan object of a plan with its writes taken out: its JSON parsed,
/// with each write's `bytes` set to a `Uint8Array` of its bytes, in the
/// order of the actions. The keys keep the order of the plan JSON.
fn plan_object(plan: PlanBytes) -> Result<JsValue, JsValue> {
    let value = js_sys::JSON::parse(&plan.skeleton).map_err(|_| {
        wire_code(
            ErrorCode::PlanTooLarge,
            "encoded output exceeds processing limit",
        )
    })?;
    let actions = get(&value, "actions");
    let mut writes = plan.writes.iter();
    let count = array_length(&actions, ErrorCode::PlanTooLarge, "").unwrap_or(0);
    for index in 0..count {
        let action = element(&actions, index);
        if js_sys::Reflect::has(&action, &JsValue::from_str("bytes")).unwrap_or(false) {
            let Some(write) = writes.next() else { break };
            set(
                action.unchecked_ref(),
                "bytes",
                &js_sys::Uint8Array::from(write.as_slice()),
            );
        }
    }
    Ok(value)
}

fn progress_value(progress: &Progress) -> JsValue {
    let value = js_sys::Object::new();
    set(
        &value,
        "lastCompletedAction",
        &JsValue::from_f64(
            progress
                .last_completed_action
                .map_or(-1.0, |action| action as f64),
        ),
    );
    set(
        &value,
        "bytesWritten",
        &JsValue::from_f64(progress.bytes_written as f64),
    );
    set(
        &value,
        "potentiallyAcceptedWrite",
        &JsValue::from_bool(progress.potentially_accepted_write),
    );
    let responses = js_sys::Array::new();
    for response in &progress.responses {
        responses.push(&js_sys::Uint8Array::from(response.as_slice()));
    }
    set(&value, "responses", &responses);
    value.into()
}

fn execution_value(
    progress: &Progress,
    status: &str,
    error_code: Option<&str>,
    error: Option<&str>,
) -> JsValue {
    let value = progress_value(progress);
    let object: &js_sys::Object = value.unchecked_ref();
    set(object, "status", &JsValue::from_str(status));
    if let Some(code) = error_code {
        set(object, "errorCode", &JsValue::from_str(code));
    }
    if let Some(message) = error {
        set(object, "error", &JsValue::from_str(message));
    }
    value
}

fn map_execution_result(result: Result<Progress, ExecuteError>) -> JsValue {
    match result {
        Ok(progress) => execution_value(&progress, "completed", None, None),
        Err(ExecuteError::Cancelled { progress }) => {
            let status = if progress.bytes_written == 0 {
                "cancelled-before-send"
            } else {
                "cancelled-partial"
            };
            execution_value(&progress, status, Some("cancelled"), None)
        }
        Err(ExecuteError::WriteOutcomeUnknown { progress, source }) => execution_value(
            &progress,
            "outcome-unknown",
            Some("write-outcome-unknown"),
            source.as_ref().map(|error| error.message.as_str()),
        ),
        Err(error) => {
            let (progress, code): (Progress, &'static str) = match &error {
                ExecuteError::AtomicTooLarge { .. } => (Progress::default(), "atomic-too-large"),
                ExecuteError::InvalidPlan { .. } => (Progress::default(), "invalid-plan"),
                ExecuteError::Replay(_) => (Progress::default(), "replay"),
                ExecuteError::ReplayStore { .. } => (Progress::default(), "replay-store"),
                ExecuteError::Transport { progress, .. } => (progress.clone(), "transport"),
                ExecuteError::Timeout { progress } => (progress.clone(), "timeout"),
                ExecuteError::Response { progress, .. } => (progress.clone(), "response"),
                ExecuteError::Cancelled { progress } => (progress.clone(), "cancelled"),
                ExecuteError::WriteOutcomeUnknown { progress, .. } => {
                    (progress.clone(), "write-outcome-unknown")
                }
            };
            execution_value(&progress, "failed", Some(code), Some(&error.to_string()))
        }
    }
}

/// `execute.invalid_timing` for `text`.
fn invalid_timing(text: &'static str) -> JsValue {
    wire_code(ErrorCode::ExecuteInvalidTiming, text)
}

fn timing_value(value: &JsValue, name: &str) -> Result<u64, JsValue> {
    let value = js_sys::Reflect::get(value, &JsValue::from_str(name))
        .map_err(|_| invalid_timing("invalid timing override"))?;
    if value.is_null() || value.is_undefined() {
        return Ok(0);
    }
    let number = value.as_f64().filter(|number| {
        number.is_finite()
            && *number >= 0.0
            && number.fract() == 0.0
            && *number <= js_sys::Number::MAX_SAFE_INTEGER
    });
    number
        .map(|number| number as u64)
        .ok_or_else(|| invalid_timing("invalid timing override"))
}

fn parse_timing(value: &JsValue) -> Result<ReferenceTiming, JsValue> {
    if value.is_null() || value.is_undefined() {
        return Ok(ReferenceTiming::Preserve);
    }
    if !value.is_object() {
        return Err(invalid_timing("timing override must be an object"));
    }
    let increase = timing_value(value, "additionalDelayMs")?;
    let reduction = timing_value(value, "unsafeDiagnosticReductionMs")?;
    match (increase, reduction) {
        (0, 0) => Ok(ReferenceTiming::Preserve),
        (increase, 0) => Ok(ReferenceTiming::IncreaseBy(increase)),
        (0, reduction) => Ok(ReferenceTiming::UnsafeDiagnosticReduceBy(reduction)),
        _ => Err(invalid_timing(
            "timing increase and unsafe reduction are mutually exclusive",
        )),
    }
}

/// A property of a JavaScript value, read with `Reflect.get`: `undefined`
/// when the value is not an object, has no such property, or a getter or
/// proxy trap throws. No JavaScript exception crosses WebAssembly from here.
fn get(object: &JsValue, name: &str) -> JsValue {
    js_sys::Reflect::get(object, &JsValue::from_str(name)).unwrap_or(JsValue::UNDEFINED)
}

/// A JavaScript number that is a whole number from `min` to `max`.
fn whole(value: &JsValue, min: f64, max: f64) -> Option<f64> {
    value
        .as_f64()
        .filter(|number| number.fract() == 0.0 && *number >= min && *number <= max)
}

/// The length of a JavaScript array, read with `Reflect.get`, or the error
/// of `code` and `not_array` unless `Array.isArray` holds and the length is
/// a whole number. `Array.isArray` is called with `Reflect.apply`, because
/// it throws for a revoked proxy.
fn array_length(
    value: &JsValue,
    code: ErrorCode,
    not_array: &'static str,
) -> Result<u32, PrinterError> {
    let check = get(
        &JsValue::from(js_sys::Array::new().constructor()),
        "isArray",
    );
    let is_array = js_sys::Reflect::apply(
        check.unchecked_ref::<js_sys::Function>(),
        &JsValue::UNDEFINED,
        &js_sys::Array::of1(value),
    )
    .is_ok_and(|answer| answer.is_truthy());
    let not_array = || PrinterError::new(code, not_array);
    if !is_array {
        return Err(not_array());
    }
    whole(&get(value, "length"), 0.0, f64::from(u32::MAX))
        .map(|length| length as u32)
        .ok_or_else(not_array)
}

/// An element of a JavaScript array, read with `Reflect.get`: `undefined`
/// when a getter or proxy trap throws.
fn element(array: &JsValue, index: u32) -> JsValue {
    js_sys::Reflect::get_u32(array, index).unwrap_or(JsValue::UNDEFINED)
}

/// The length of a `Uint8Array`, read with `Reflect.get`, or `None` when
/// the value is not one or its length is not a whole number.
fn uint8_array_length(value: &JsValue) -> Option<u32> {
    if !value.is_instance_of::<js_sys::Uint8Array>() {
        return None;
    }
    whole(&get(value, "length"), 0.0, f64::from(u32::MAX)).map(|length| length as u32)
}

/// The bytes of a `Uint8Array` whose length read as `length`. They are first
/// copied into a new plain `Uint8Array` by its constructor, called with
/// `Reflect.construct`, so that neither a subclass nor a proxy runs its own
/// code while WebAssembly copies them. `None` when that copy throws or has
/// another length.
fn uint8_array_bytes(value: &JsValue, length: u32) -> Option<Vec<u8>> {
    let copy: js_sys::Uint8Array = js_sys::Reflect::construct(
        &js_sys::Uint8Array::new_with_length(0).constructor(),
        &js_sys::Array::of1(value),
    )
    .ok()?
    .unchecked_into();
    (copy.length() == length).then(|| copy.to_vec())
}

/// The `count` pages of a `plan` call, each checked and copied out of
/// JavaScript. Every value is read with `Reflect.get`, so that no getter or
/// proxy trap throws through WebAssembly.
///
/// The packed bytes of all the pages together hold at most
/// `PlanLimits::max_total_pixels` dots, counted before each page is copied,
/// and each page at most `PlanLimits::max_page_pixels`.
fn read_pages(
    pages: &JsValue,
    count: u32,
) -> Result<Vec<mb_printer_core::page::Page>, PrinterError> {
    let limits = super::plan_limits();
    let limit = limits.max_total_pixels / 8;
    let mut total = 0u64;
    let mut read = Vec::new();
    for index in 0..count {
        let page = element(pages, index);
        // `page.invalid` with the page's index and the field at fault.
        let invalid = |field: Option<&'static str>, what: &str| {
            PrinterError::new(ErrorCode::PageInvalid, format!("page {index}: {what}")).with_details(
                ErrorDetails {
                    page: Some(index),
                    field,
                    ..ErrorDetails::default()
                },
            )
        };
        if !page.is_object() {
            return Err(invalid(None, "not an object"));
        }
        if get(&page, "kind").as_string().as_deref() != Some("mono") {
            return Err(invalid(Some("/kind"), "only a mono page can be planned"));
        }
        let pixels = get(&page, "pixels");
        let not_bytes = || invalid(Some("/pixels"), "pixels must be a Uint8Array");
        let length = uint8_array_length(&pixels).ok_or_else(not_bytes)?;
        total = total.saturating_add(u64::from(length));
        if total > limit {
            return Err(PrinterError::new(
                ErrorCode::PlanPagesTooLarge,
                "pages exceed processing limit",
            ));
        }
        let dimension = |name: &'static str, field: &'static str| {
            whole(&get(&page, name), 0.0, f64::from(u32::MAX))
                .map(|value| value as u32)
                .ok_or_else(|| {
                    invalid(
                        Some(field),
                        &format!("{name} must be a whole number of dots"),
                    )
                })
        };
        let (width, height) = (
            dimension("width", "/width")?,
            dimension("height", "/height")?,
        );
        let dpi = whole(&get(&page, "dpi"), 1.0, f64::from(u16::MAX))
            .ok_or_else(|| invalid(Some("/dpi"), "dpi must be a whole number from 1 to 65535"))?
            as u16;
        let media = get(&page, "media");
        let micrometres = |name: &'static str, field: &'static str| {
            whole(&get(&media, name), 1.0, js_sys::Number::MAX_SAFE_INTEGER)
                .map(|value| value as i64)
                .ok_or_else(|| {
                    invalid(
                        Some(field),
                        &format!("media.{name} must be a positive whole number of micrometres"),
                    )
                })
        };
        let media = mb_printer_core::page::MediaSpec {
            width_um: micrometres("widthUm", "/media/widthUm")?,
            height_um: micrometres("heightUm", "/media/heightUm")?,
            continuous: get(&media, "continuous").as_bool().ok_or_else(|| {
                invalid(
                    Some("/media/continuous"),
                    "media.continuous must be a boolean",
                )
            })?,
        };
        let bytes = uint8_array_bytes(&pixels, length).ok_or_else(not_bytes)?;
        let raster = mb_printer_core::raster::PackedMonoRaster::try_new(
            width,
            height,
            bytes,
            limits.max_page_pixels,
        )
        .map_err(|error| {
            let field =
                matches!(error, mb_printer_core::raster::RasterError::Length).then_some("/pixels");
            invalid(field, &error.to_string())
        })?;
        read.push(mb_printer_core::page::Page { raster, dpi, media });
    }
    Ok(read)
}

/// The frames of a `parseStatus` call, copied out of JavaScript once their
/// bytes together are within the encoded input limit, read as `read_pages`
/// reads pages. More frames than `PlanLimits::max_status_frames` are refused
/// before any is read.
fn read_frames(frames: &JsValue) -> Result<Vec<Vec<u8>>, PrinterError> {
    let count = array_length(
        frames,
        ErrorCode::RequestInvalidArgument,
        "status frames must be an array",
    )?;
    if count as usize > super::plan_limits().max_status_frames {
        return Err(super::status_frames_too_large());
    }
    let limit = mb_printer_core::limits::WireLimits::default().max_input_bytes;
    let mut total = 0usize;
    let mut read = Vec::new();
    for index in 0..count {
        let frame = element(frames, index);
        let not_bytes = || {
            PrinterError::new(
                ErrorCode::RequestInvalidArgument,
                format!("status frame {index} must be a Uint8Array"),
            )
            .with_details(ErrorDetails {
                item: Some(index),
                ..ErrorDetails::default()
            })
        };
        let length = uint8_array_length(&frame).ok_or_else(not_bytes)?;
        total = total.saturating_add(length as usize);
        if total > limit {
            return Err(super::request_too_large());
        }
        read.push(uint8_array_bytes(&frame, length).ok_or_else(not_bytes)?);
    }
    Ok(read)
}
#[wasm_bindgen(js_name=printerCapabilities)]
pub fn printer_capabilities() -> String {
    super::capabilities_json()
}
/// JSON `BuildInfo`: package name and version plus the git commit the
/// WebAssembly module was compiled from.
#[wasm_bindgen(js_name=buildInfo)]
pub fn build_info() -> String {
    super::build_info_json()
}
#[wasm_bindgen(js_name=protocolPlan)]
pub fn protocol_plan(
    model: &str,
    width_bytes: u16,
    height: u32,
    bytes_json: &str,
) -> Result<String, JsValue> {
    super::protocol_plan_json(model, width_bytes, height, bytes_json).map_err(|e| wire(&e))
}
#[wasm_bindgen(js_name=mediaPresets)]
pub fn media_presets(model: &str) -> Result<String, JsValue> {
    super::media_presets_json(model).map_err(|e| wire(&e))
}
#[wasm_bindgen(js_name=matchMedia)]
pub fn match_media(model: &str, width_mm: f64, height_mm: f64) -> Result<String, JsValue> {
    super::match_media_json(model, width_mm, height_mm).map_err(|e| wire(&e))
}
/// The status plan of a model, each write's bytes a `Uint8Array`.
#[wasm_bindgen(js_name=statusPlan, unchecked_return_type = "StatusPlan")]
pub fn status_plan(model: &str) -> Result<JsValue, JsValue> {
    plan_object(super::status_plan_bytes(model).map_err(|e| wire(&e))?)
}
#[wasm_bindgen(js_name=decodeIpp)]
pub fn decode_ipp(data: &[u8], maximum_message_bytes: usize) -> Result<String, JsValue> {
    super::decode_ipp_json(data, maximum_message_bytes).map_err(|e| wire(&e))
}

#[wasm_bindgen(js_name=encodeIpp)]
pub fn encode_ipp(input: &str, maximum_message_bytes: usize) -> Result<Vec<u8>, JsValue> {
    super::encode_ipp_json(input, maximum_message_bytes).map_err(|e| wire(&e))
}
/// The plan of the pages, each write's bytes a `Uint8Array`.
#[wasm_bindgen(js_name=plan, unchecked_return_type = "ProtocolPlan")]
pub fn plan(
    model: &str,
    #[wasm_bindgen(unchecked_param_type = "MonoPage[]")] pages: JsValue,
    options_json: &str,
) -> Result<JsValue, JsValue> {
    let error = |e: PrinterError| wire(&e);
    let count = array_length(
        &pages,
        ErrorCode::RequestInvalidArgument,
        "pages must be an array",
    )
    .map_err(error)?;
    // `page::plan_pages` refuses more pages than a batch takes in any job.
    // It is given none, so that its count error comes, after the options'
    // errors, without the pages being read.
    let plan = if count as usize > super::plan_limits().max_batch_pages {
        super::plan_bytes(model, &[], options_json)
    } else {
        let pages = read_pages(&pages, count).map_err(error)?;
        super::plan_bytes(model, &pages, options_json)
    };
    plan_object(plan.map_err(error)?)
}
#[wasm_bindgen(js_name=parseStatus)]
pub fn parse_status(
    model: &str,
    #[wasm_bindgen(unchecked_param_type = "Uint8Array[]")] frames: JsValue,
) -> Result<String, JsValue> {
    let frames = read_frames(&frames).map_err(|e| wire(&e))?;
    super::parse_status_json(model, &frames).map_err(|e| wire(&e))
}

/// Executes a serialized core plan through a structural browser transport.
/// All execution policy remains in `mb-printer-executor`; JavaScript only
/// supplies the platform I/O operations.
#[wasm_bindgen(js_name = executePlan, unchecked_return_type = "ExecutionResult")]
pub async fn execute_plan(
    plan_json: &str,
    transport: super::transport::BrowserTransport,
    #[wasm_bindgen(unchecked_param_type = "ReferenceTiming")] timing: JsValue,
    signal: Option<web_sys::AbortSignal>,
    #[wasm_bindgen(unchecked_optional_param_type = "(progress: ExecutionProgress) => void")]
    on_progress: Option<js_sys::Function>,
) -> Result<JsValue, JsValue> {
    let plan: Plan = serde_json::from_str(plan_json)
        .map_err(|_| wire_code(ErrorCode::ExecuteInvalidPlan, "plan JSON is malformed"))?;
    let timing = parse_timing(&timing)?;
    let cancellation = signal
        .clone()
        .map(super::transport::AbortSignalCancellation::new);
    let never = NeverCancelled;
    let cancellation: &dyn Cancellation = cancellation
        .as_ref()
        .map_or(&never, |cancellation| cancellation);
    let mut transport = super::transport::JsTransport::new(transport, signal);
    transport.validate_limits().map_err(|_| {
        wire_code(
            ErrorCode::ExecuteInvalidTransport,
            "browser transport has invalid payload limits",
        )
    })?;
    let result = execute_with_options(
        &plan,
        &mut transport,
        ExecutionOptions {
            timing,
            cancellation,
        },
        |progress| {
            if let Some(callback) = &on_progress {
                let _ = callback.call1(&JsValue::UNDEFINED, &progress_value(progress));
            }
        },
    )
    .await;
    Ok(map_execution_result(result))
}
