// SPDX-License-Identifier: AGPL-3.0-or-later
use super::{ErrorCode, ErrorDetails, PlanBytes, PrinterError};
use mb_printer_core::protocol::{Action, Plan};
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

/// The intrinsic getters of `%TypedArray%.prototype` that `own_view`
/// calls: `Symbol.toStringTag`, `buffer`, `byteOffset` and `length`, with
/// the `Uint8Array` constructor. They are read once, from the prototype of
/// a `Uint8Array` the module makes, so that a value's own properties, its
/// prototype or a proxy trap cannot stand in for them.
struct TypedArrayIntrinsics {
    tag: js_sys::Function,
    buffer: js_sys::Function,
    byte_offset: js_sys::Function,
    length: js_sys::Function,
    constructor: js_sys::Function,
}

impl TypedArrayIntrinsics {
    fn read() -> Option<Self> {
        let instance = js_sys::Uint8Array::new_with_length(0);
        let prototype = js_sys::Reflect::get_prototype_of(&instance).ok()?;
        let typed_array = js_sys::Reflect::get_prototype_of(&prototype).ok()?;
        let getter = |key: &JsValue| {
            let descriptor =
                js_sys::Reflect::get_own_property_descriptor(&typed_array, key).ok()?;
            get(&descriptor, "get").dyn_into::<js_sys::Function>().ok()
        };
        Some(Self {
            tag: getter(&js_sys::Symbol::to_string_tag().into())?,
            buffer: getter(&JsValue::from_str("buffer"))?,
            byte_offset: getter(&JsValue::from_str("byteOffset"))?,
            length: getter(&JsValue::from_str("length"))?,
            constructor: instance.constructor(),
        })
    }
}

thread_local! {
    static TYPED_ARRAY: Option<TypedArrayIntrinsics> = TypedArrayIntrinsics::read();
}

/// A plain `Uint8Array` over the bytes of `value` when `value` is itself a
/// `Uint8Array` (a subclass's instance included), without copying them; `None`
/// for anything else, a proxy included. Only the intrinsic getters run, which
/// throw or answer `undefined` for a value that is not a typed array, so no
/// code of the value's runs. A view of no bytes is copied by the constructor
/// instead, which throws, so that this is `None`, for a view whose buffer was
/// transferred (detached) or shrunk under it (out of bounds): the intrinsic
/// `length` reads 0 for those too, and they must be refused, never written as
/// no bytes.
fn own_view(value: &JsValue) -> Option<js_sys::Uint8Array> {
    TYPED_ARRAY.with(|intrinsics| {
        let intrinsics = intrinsics.as_ref()?;
        let call = |getter: &js_sys::Function| {
            js_sys::Reflect::apply(getter, value, &js_sys::Array::new()).ok()
        };
        if call(&intrinsics.tag)?.as_string().as_deref() != Some("Uint8Array") {
            return None;
        }
        let length = call(&intrinsics.length)?.as_f64()?;
        if length == 0.0 {
            return js_sys::Reflect::construct(&intrinsics.constructor, &js_sys::Array::of1(value))
                .ok()
                .map(JsCast::unchecked_into);
        }
        let arguments = js_sys::Array::of3(
            &call(&intrinsics.buffer)?,
            &call(&intrinsics.byte_offset)?,
            &JsValue::from_f64(length),
        );
        js_sys::Reflect::construct(&intrinsics.constructor, &arguments)
            .ok()
            .map(JsCast::unchecked_into)
    })
}

/// The bytes of a `Uint8Array` whose length read as `length`, copied once
/// into WebAssembly from a plain view over them (`own_view`). Any other value
/// that passed `uint8_array_length`, such as a proxy, is first copied into a
/// new plain `Uint8Array` by its constructor, called with
/// `Reflect.construct`. Either way neither a subclass nor a proxy runs its
/// own code while WebAssembly copies them. `None` when that copy throws or
/// the bytes have another length.
fn uint8_array_bytes(value: &JsValue, length: u32) -> Option<Vec<u8>> {
    let copy = match own_view(value) {
        Some(view) => view,
        None => js_sys::Reflect::construct(
            &js_sys::Uint8Array::new_with_length(0).constructor(),
            &js_sys::Array::of1(value),
        )
        .ok()?
        .unchecked_into(),
    };
    (copy.length() == length).then(|| copy.to_vec())
}

/// The bytes of a write of a plan object whose length read as `length`
/// (story E2-45b): only a `Uint8Array` itself, a subclass's instance
/// included, copied once into WebAssembly from a plain view over them
/// (`own_view`). Unlike `uint8_array_bytes`, a value that only passed
/// `uint8_array_length`, such as a proxy, is refused: no code of the value's
/// runs while a plan is read. `None` too when the bytes have another length.
fn own_bytes(value: &JsValue, length: u32) -> Option<Vec<u8>> {
    let view = own_view(value)?;
    (view.length() == length).then(|| view.to_vec())
}

/// `request.invalid_argument` for `text`.
fn invalid_argument(text: &'static str) -> JsValue {
    wire_code(ErrorCode::RequestInvalidArgument, text)
}

/// A string argument, or `request.invalid_argument` for `text` when the
/// value is not a string. wasm-bindgen does not check a `&str` argument in a
/// release build, so the exports take each one as a `JsValue`.
fn string_argument(value: &JsValue, text: &'static str) -> Result<String, JsValue> {
    value.as_string().ok_or_else(|| invalid_argument(text))
}

/// A whole-number argument from `min` to `max`, or `request.invalid_argument`
/// for `text`. A `u16`, `u32` or `usize` argument of wasm-bindgen would wrap
/// any other value instead.
fn whole_argument(value: &JsValue, min: f64, max: f64, text: &'static str) -> Result<f64, JsValue> {
    whole(value, min, max).ok_or_else(|| invalid_argument(text))
}

/// A number argument, or `request.invalid_argument` for `text` when the
/// value is not a number.
fn number_argument(value: &JsValue, text: &'static str) -> Result<f64, JsValue> {
    value.as_f64().ok_or_else(|| invalid_argument(text))
}

/// The bytes of a `Uint8Array` argument, or `request.invalid_argument` for
/// `text`.
fn bytes_argument(value: &JsValue, text: &'static str) -> Result<Vec<u8>, JsValue> {
    uint8_array_length(value)
        .and_then(|length| uint8_array_bytes(value, length))
        .ok_or_else(|| invalid_argument(text))
}

/// The JSON text of a JavaScript value, as `JSON.stringify` writes it, which
/// catches what a getter, proxy trap or `toJSON` throws; `None` for a value
/// JSON leaves out, such as `undefined`.
fn json_text(value: &JsValue) -> Result<Option<String>, ()> {
    Ok(js_sys::JSON::stringify(value).map_err(|_| ())?.as_string())
}

/// The own string keys of an object, with the value of each, read with
/// `Reflect`, so that no getter or proxy trap throws through WebAssembly.
fn entries(object: &JsValue) -> Result<Vec<(String, JsValue)>, ()> {
    let keys = js_sys::Reflect::own_keys(object).map_err(|_| ())?;
    let mut read = Vec::new();
    for key in keys.iter() {
        let Some(name) = key.as_string() else {
            continue;
        };
        let value = js_sys::Reflect::get(object, &key).map_err(|_| ())?;
        read.push((name, value));
    }
    Ok(read)
}

/// A JavaScript number as the JSON value serde reads from the text
/// `JSON.stringify` writes for it, without that text below 2^53: `null` for
/// one that is not finite, a whole number as an integer (`-0` as 0) and any
/// other as a floating-point number. From 2^53 on, `JSON.stringify` writes
/// the shortest digits that read back as the same number (2^60 as
/// 1152921504606847000), which serde reads as a different integer, so those
/// go through that text.
fn number_value(value: &JsValue, number: f64) -> Result<serde_json::Value, ()> {
    const TWO_POW_53: f64 = 9_007_199_254_740_992.0;
    if !number.is_finite() {
        return Ok(serde_json::Value::Null);
    }
    if number.abs() >= TWO_POW_53 {
        let text = json_text(value)?.ok_or(())?;
        return serde_json::from_str(&text).map_err(|_| ());
    }
    if number.fract() == 0.0 {
        return Ok(if number >= 0.0 {
            (number as u64).into()
        } else {
            (number as i64).into()
        });
    }
    Ok(serde_json::Number::from_f64(number).map_or(serde_json::Value::Null, Into::into))
}

/// A JavaScript value as the JSON value of the text `JSON.stringify` writes
/// for it, without that text for a string, boolean, number below 2^53 or
/// `null`; `None`
/// for a value JSON leaves out, such as `undefined`. Any other value (an
/// array, an object) is written by `JSON.stringify`, which catches what a
/// getter, proxy trap or `toJSON` throws, and parsed.
fn json_value(value: &JsValue) -> Result<Option<serde_json::Value>, ()> {
    if let Some(text) = value.as_string() {
        // A lone surrogate, which serde refuses in JSON text, reads as
        // U+FFFD here. Only a string that holds U+FFFD is checked, since
        // `is_valid_utf16` reads the string one code unit at a time.
        if text.contains('\u{FFFD}') && !value.unchecked_ref::<js_sys::JsString>().is_valid_utf16()
        {
            return Err(());
        }
        return Ok(Some(text.into()));
    }
    if let Some(flag) = value.as_bool() {
        return Ok(Some(flag.into()));
    }
    if let Some(number) = value.as_f64() {
        return number_value(value, number).map(Some);
    }
    if value.is_null() {
        return Ok(Some(serde_json::Value::Null));
    }
    if value.is_undefined() || value.is_function() || value.is_symbol() {
        return Ok(None);
    }
    let Some(text) = json_text(value)? else {
        return Ok(None);
    };
    serde_json::from_str(&text).map(Some).map_err(|_| ())
}

/// One action of a plan object, read by serde from its members, each as
/// `json_value` reads it, so that it is checked as an action of plan JSON is;
/// a member JSON leaves out is left out. The `Uint8Array` of `bytes` is
/// copied once into WebAssembly (`own_bytes`) and becomes the write's bytes,
/// standing in the members as an empty array; `bytes` given as an array of
/// numbers is read by serde from its JSON text straight into the bytes, as
/// plan JSON is, without a JSON value for each number.
fn read_action(action: &JsValue) -> Result<Action, ()> {
    if !action.is_object() {
        return Err(());
    }
    let mut fields = serde_json::Map::new();
    let mut bytes = None;
    for (name, value) in entries(action)? {
        if name == "bytes"
            && let Some(length) = uint8_array_length(&value)
        {
            bytes = Some(own_bytes(&value, length).ok_or(())?);
            fields.insert(name, serde_json::Value::Array(Vec::new()));
        } else if name == "bytes" && array_length(&value, ErrorCode::ExecuteInvalidPlan, "").is_ok()
        {
            let text = json_text(&value)?.ok_or(())?;
            bytes = Some(serde_json::from_str(&text).map_err(|_| ())?);
            fields.insert(name, serde_json::Value::Array(Vec::new()));
        } else if let Some(value) = json_value(&value)? {
            fields.insert(name, value);
        }
    }
    let mut read: Action =
        serde_json::from_value(serde_json::Value::Object(fields)).map_err(|_| ())?;
    if let Some(bytes) = bytes {
        match &mut read {
            Action::CommandWrite { bytes: slot, .. } | Action::RasterWrite { bytes: slot, .. } => {
                *slot = bytes;
            }
            // serde refuses `bytes` on any other action.
            _ => return Err(()),
        }
    }
    Ok(read)
}

/// The plan of an `executePlan` argument (story E2-45b): plan JSON, parsed
/// by serde; or a plan object as `plan` and `statusPlan` return it, read
/// straight into the plan without JSON text, each write's `Uint8Array`
/// copied once, so that both execute the same bytes. A plan object's writes
/// may also be arrays of numbers, as `JSON.parse` of plan JSON gives them. A
/// status plan has no `source_commit`, which a plan to execute names, so an
/// object without one gets the module's. Anything else is
/// `execute.invalid_plan`.
fn read_plan(plan: &JsValue) -> Result<Plan, JsValue> {
    if let Some(text) = plan.as_string() {
        return serde_json::from_str(&text)
            .map_err(|_| wire_code(ErrorCode::ExecuteInvalidPlan, "plan JSON is malformed"));
    }
    let invalid = || {
        wire_code(
            ErrorCode::ExecuteInvalidPlan,
            "plan must be plan JSON or a plan object",
        )
    };
    if !plan.is_object() || array_length(plan, ErrorCode::ExecuteInvalidPlan, "").is_ok() {
        return Err(invalid());
    }
    let mut fields = serde_json::Map::new();
    let mut actions = Vec::new();
    for (name, value) in entries(plan).map_err(|_| invalid())? {
        if name == "actions" {
            let count =
                array_length(&value, ErrorCode::ExecuteInvalidPlan, "").map_err(|_| invalid())?;
            // The length is the object's own, read before any action is
            // checked: a sparse array of 2^32 - 1 holes would reserve more
            // than the module's memory. Each action read grows the vector.
            for index in 0..count {
                actions.push(read_action(&element(&value, index)).map_err(|_| invalid())?);
            }
            fields.insert(name, serde_json::Value::Array(Vec::new()));
        } else if let Some(value) = json_value(&value).map_err(|_| invalid())? {
            fields.insert(name, value);
        }
    }
    fields
        .entry("source_commit")
        .or_insert_with(|| mb_printer_core::protocol::SOURCE_COMMIT.into());
    let mut read: Plan =
        serde_json::from_value(serde_json::Value::Object(fields)).map_err(|_| invalid())?;
    read.actions = actions;
    Ok(read)
}

/// What a page is read for: `plan` takes packed mono pages only; `prepare`
/// takes colour, grey and mono pages, and refuses a page with its own code.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PageCall {
    Plan,
    Prepare,
}

/// The form of a page's pixels, from its `kind`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PageKind {
    Rgba,
    Grey,
    Mono,
}

/// A page read from JavaScript: its kind, size, dpi, media and the bytes of
/// its pixels, each of its type, not yet checked against each other.
struct ReadPage {
    kind: PageKind,
    width: u32,
    height: u32,
    dpi: u16,
    media: mb_printer_core::page::MediaSpec,
    bytes: Vec<u8>,
}

/// `page.invalid` for a page of `plan`, `prepare.invalid_page` for a page of
/// `prepare`, with the page's index and the field at fault.
fn invalid_page(
    call: PageCall,
    index: u32,
    field: Option<&'static str>,
    what: &str,
) -> PrinterError {
    // The texts differ as the codes do: a text stands for one code.
    match call {
        PageCall::Plan => {
            PrinterError::new(ErrorCode::PageInvalid, format!("page {index}: {what}")).with_details(
                ErrorDetails {
                    page: Some(index),
                    field,
                    ..ErrorDetails::default()
                },
            )
        }
        PageCall::Prepare => super::prepare_page_fault(index, field, what),
    }
}

/// The page at `index` of a `plan` or `prepare` call, checked and its pixels
/// copied out of JavaScript. Every value is read with `Reflect.get`, so that
/// no getter or proxy trap throws through WebAssembly. The page's pixel
/// bytes are added to `total` before they are copied, and `too_large` is
/// the error once it passes `limit`.
fn read_page(
    page: &JsValue,
    index: u32,
    call: PageCall,
    total: &mut u64,
    limit: u64,
    too_large: &dyn Fn() -> PrinterError,
) -> Result<ReadPage, PrinterError> {
    let invalid = |field: Option<&'static str>, what: &str| invalid_page(call, index, field, what);
    if !page.is_object() {
        return Err(invalid(None, "not an object"));
    }
    let kind = match (call, get(page, "kind").as_string().as_deref()) {
        (_, Some("mono")) => PageKind::Mono,
        (PageCall::Prepare, Some("grey")) => PageKind::Grey,
        (PageCall::Prepare, Some("rgba")) => PageKind::Rgba,
        (PageCall::Plan, _) => {
            return Err(invalid(Some("/kind"), "only a mono page can be planned"));
        }
        (PageCall::Prepare, _) => {
            return Err(invalid(
                Some("/kind"),
                "only an rgba, grey or mono page can be prepared",
            ));
        }
    };
    let pixels = get(page, "pixels");
    let not_bytes = || invalid(Some("/pixels"), "pixels must be a Uint8Array");
    let length = uint8_array_length(&pixels).ok_or_else(not_bytes)?;
    *total = total.saturating_add(u64::from(length));
    if *total > limit {
        return Err(too_large());
    }
    let dimension = |name: &'static str, field: &'static str| {
        whole(&get(page, name), 0.0, f64::from(u32::MAX))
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
    let dpi = whole(&get(page, "dpi"), 1.0, f64::from(u16::MAX))
        .ok_or_else(|| invalid(Some("/dpi"), "dpi must be a whole number from 1 to 65535"))?
        as u16;
    let media = get(page, "media");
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
    Ok(ReadPage {
        kind,
        width,
        height,
        dpi,
        media,
        bytes,
    })
}

/// The `count` pages of a `plan` call, each checked and copied out of
/// JavaScript (`read_page`).
///
/// The packed bytes of all the pages together hold at most
/// `PlanLimits::max_total_pixels` dots, counted before each page is copied,
/// and each page at most `PlanLimits::max_page_pixels`.
fn read_pages(
    pages: &JsValue,
    count: u32,
) -> Result<Vec<mb_printer_core::page::Page>, PrinterError> {
    let limits = super::plan_limits();
    let too_large = || {
        PrinterError::new(
            ErrorCode::PlanPagesTooLarge,
            "pages exceed processing limit",
        )
    };
    let mut total = 0u64;
    let mut read = Vec::new();
    for index in 0..count {
        let page = read_page(
            &element(pages, index),
            index,
            PageCall::Plan,
            &mut total,
            limits.max_total_pixels / 8,
            &too_large,
        )?;
        let raster = mb_printer_core::raster::PackedMonoRaster::try_new(
            page.width,
            page.height,
            page.bytes,
            limits.max_page_pixels,
        )
        .map_err(|error| raster_error(PageCall::Plan, index, error))?;
        read.push(mb_printer_core::page::Page {
            raster,
            dpi: page.dpi,
            media: page.media,
        });
    }
    Ok(read)
}

/// The error of a page whose pixels do not make a raster of its size, or
/// whose size is over the page pixels: the field is `/pixels` for pixels of
/// the wrong length.
fn raster_error(
    call: PageCall,
    index: u32,
    error: mb_printer_core::raster::RasterError,
) -> PrinterError {
    let field = matches!(error, mb_printer_core::raster::RasterError::Length).then_some("/pixels");
    invalid_page(call, index, field, &error.to_string())
}

/// The `count` pages of a `prepare` call, each checked and copied out of
/// JavaScript (`read_page`), with the regions of a colour or grey page
/// (`read_regions`).
///
/// The pixel bytes of all the pages together are at most
/// `PREPARE_INPUT_BYTES`, counted before each page is copied, and each page
/// holds at most `PlanLimits::max_page_pixels` pixels.
fn read_printer_pages(
    pages: &JsValue,
    count: u32,
) -> Result<Vec<mb_printer_core::raster::PrinterPage>, PrinterError> {
    use mb_printer_core::raster::{GrayRaster, PackedMonoRaster, PageForm, RgbaRaster};
    let max_pixels = super::plan_limits().max_page_pixels;
    let mut total = 0u64;
    let mut regions = 0usize;
    let mut read = Vec::new();
    for index in 0..count {
        let item = element(pages, index);
        let page = read_page(
            &item,
            index,
            PageCall::Prepare,
            &mut total,
            super::PREPARE_INPUT_BYTES as u64,
            &super::prepare_too_many_bytes,
        )?;
        let fault = |error| raster_error(PageCall::Prepare, index, error);
        let (width, height, bytes) = (page.width, page.height, page.bytes);
        let form = match page.kind {
            PageKind::Mono => PageForm::Mono(
                PackedMonoRaster::try_new(width, height, bytes, max_pixels).map_err(fault)?,
            ),
            PageKind::Grey => PageForm::Grey {
                raster: GrayRaster::from_pixels(width, height, bytes, max_pixels).map_err(fault)?,
                regions: read_regions(&item, index, &mut regions)?,
            },
            PageKind::Rgba => PageForm::Rgba {
                raster: RgbaRaster::from_pixels(width, height, bytes, max_pixels).map_err(fault)?,
                regions: read_regions(&item, index, &mut regions)?,
            },
        };
        read.push(mb_printer_core::raster::PrinterPage {
            form,
            dpi: page.dpi,
            media: page.media,
        });
    }
    Ok(read)
}

/// The regions of a colour or grey page of `prepare`: none when `regions` is
/// left out (`undefined`), else an array whose length is read before any
/// region and added to `total`, the regions of the call so far, which is at
/// most `PREPARE_MAX_REGIONS` (`prepare.pages_too_large`). Each region is an
/// object read member by member (`settings_object`) into a `RasterRegion`
/// (`raster_region`), which refuses another member, a member of another
/// type or range, and a setting that is `null`. A fault is
/// `prepare.invalid_page` at `/regions`, with the region's index as `item`;
/// a `regions` getter or proxy trap that throws is one.
fn read_regions(
    page: &JsValue,
    index: u32,
    total: &mut usize,
) -> Result<Vec<mb_printer_core::raster::RasterRegion>, PrinterError> {
    let not_array = || super::prepare_region_fault(index, None, "regions must be an array");
    let regions =
        js_sys::Reflect::get(page, &JsValue::from_str("regions")).map_err(|_| not_array())?;
    if regions.is_undefined() {
        return Ok(Vec::new());
    }
    let count =
        array_length(&regions, ErrorCode::PrepareInvalidPage, "").map_err(|_| not_array())?;
    *total = total.saturating_add(count as usize);
    if *total > super::PREPARE_MAX_REGIONS {
        return Err(super::prepare_too_many_regions(index));
    }
    let mut read = Vec::with_capacity(count as usize);
    for item in 0..count {
        let region = element(&regions, item);
        let fault = |what: &str| super::prepare_region_fault(index, Some(item), what);
        if !region.is_object() || array_length(&region, ErrorCode::PrepareInvalidPage, "").is_ok() {
            return Err(fault("not an object"));
        }
        let value = settings_object(&region, &REGION_MEMBERS).map_err(fault)?;
        read.push(super::raster_region(&value, index, item)?);
    }
    Ok(read)
}

/// The members of a region (`raster::RasterRegion`).
const REGION_MEMBERS: [&str; 6] = ["x", "y", "width", "height", "dither", "threshold"];

/// The members of raster settings (`raster::RasterSettings`).
const RASTER_MEMBERS: [&str; 2] = ["dither", "threshold"];

/// The longest member name `settings_object` reads, in UTF-16 code units.
const MEMBER_NAME_UNITS: u32 = 32;

/// The longest string member `settings_object` reads, in UTF-16 code units:
/// the longest the schema allows is `"floyd-steinberg"`.
const MEMBER_STRING_UNITS: u32 = 64;

/// A settings object of `prepare`, raster settings or a region, as the JSON
/// object serde reads, its members read one by one with `Reflect`, never
/// through `JSON.stringify`, so that nothing larger than the members need is
/// copied into WebAssembly. A member whose value JSON leaves out
/// (`undefined`, a function, a symbol) is left out; a string, boolean,
/// number or `null` is read as `json_value` reads it; an array or object
/// stands as an empty one, which serde refuses for its type. The first
/// member that is not one of `members` is kept, with `null`, and ends the
/// reading, so that serde names it as another member however many follow. A
/// member name over `MEMBER_NAME_UNITS` or a string over
/// `MEMBER_STRING_UNITS` is refused without being copied, and so is an object
/// whose keys or members a getter or proxy trap cannot give.
fn settings_object(object: &JsValue, members: &[&str]) -> Result<serde_json::Value, &'static str> {
    const UNREADABLE: &str = "a member could not be read";
    let keys = js_sys::Reflect::own_keys(object).map_err(|_| UNREADABLE)?;
    let mut map = serde_json::Map::new();
    for key in keys.iter() {
        let Some(units) = key
            .dyn_ref::<js_sys::JsString>()
            .map(js_sys::JsString::length)
        else {
            continue;
        };
        if units > MEMBER_NAME_UNITS {
            return Err("a member name over 32 characters");
        }
        let Some(name) = key.as_string() else {
            continue;
        };
        if !members.contains(&name.as_str()) {
            map.insert(name, serde_json::Value::Null);
            break;
        }
        let value = js_sys::Reflect::get(object, &key).map_err(|_| UNREADABLE)?;
        let read = if value.is_undefined() || value.is_function() || value.is_symbol() {
            continue;
        } else if let Some(text) = value.dyn_ref::<js_sys::JsString>() {
            if text.length() > MEMBER_STRING_UNITS {
                return Err("a string member over 64 characters");
            }
            json_value(&value).map_err(|_| UNREADABLE)?
        } else if value.as_bool().is_some() || value.as_f64().is_some() || value.is_null() {
            json_value(&value).map_err(|_| UNREADABLE)?
        } else if array_length(&value, ErrorCode::PrepareInvalidPage, "").is_ok() {
            Some(serde_json::Value::Array(Vec::new()))
        } else {
            Some(serde_json::Value::Object(serde_json::Map::new()))
        };
        if let Some(read) = read {
            map.insert(name, read);
        }
    }
    Ok(serde_json::Value::Object(map))
}

/// The raster settings of a `prepare` call: a plain object, read member by
/// member (`settings_object`) and then as `raster_settings` reads JSON. An
/// array, `null` or a value of another type is `request.invalid_argument`,
/// and so is an object whose keys or members a getter or proxy trap cannot
/// give.
fn read_raster(raster: &JsValue) -> Result<mb_printer_core::raster::RasterSettings, PrinterError> {
    if !raster.is_object() || array_length(raster, ErrorCode::RequestInvalidArgument, "").is_ok() {
        return Err(PrinterError::new(
            ErrorCode::RequestInvalidArgument,
            "raster settings must be an object",
        ));
    }
    let value = settings_object(raster, &RASTER_MEMBERS).map_err(super::raster_settings_fault)?;
    super::raster_settings(&value)
}

/// A prepared page as `prepare` returns it, a `MonoPage`: `kind`, `width`,
/// `height`, `dpi`, the packed dots as a `Uint8Array` `pixels`, and the
/// `media` in micrometres, in that order.
fn mono_page_value(page: &mb_printer_core::page::Page) -> JsValue {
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
/// JSON of the bundled printers and what each supports.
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
/// The plan JSON of one packed raster for a model, the reference planner of
/// the equivalence tests. Throws a `PrinterError` (see
/// `fixtures/printer-errors.json`) when the module refuses the call.
#[wasm_bindgen(js_name=protocolPlan)]
pub fn protocol_plan(
    #[wasm_bindgen(unchecked_param_type = "string")] model: JsValue,
    #[wasm_bindgen(unchecked_param_type = "number")] width_bytes: JsValue,
    #[wasm_bindgen(unchecked_param_type = "number")] height: JsValue,
    #[wasm_bindgen(unchecked_param_type = "string")] bytes_json: JsValue,
) -> Result<String, JsValue> {
    let model = string_argument(&model, "model must be a string")?;
    let width_bytes = whole_argument(
        &width_bytes,
        0.0,
        f64::from(u16::MAX),
        "width bytes must be a whole number from 0 to 65535",
    )? as u16;
    let height = whole_argument(
        &height,
        0.0,
        f64::from(u32::MAX),
        "height must be a whole number of rows",
    )? as u32;
    let bytes_json = string_argument(&bytes_json, "bytes must be JSON text")?;
    super::protocol_plan_json(&model, width_bytes, height, &bytes_json).map_err(|e| wire(&e))
}
/// JSON of the media presets of a model. Throws a `PrinterError` when the
/// module refuses the call.
#[wasm_bindgen(js_name=mediaPresets)]
pub fn media_presets(
    #[wasm_bindgen(unchecked_param_type = "string")] model: JsValue,
) -> Result<String, JsValue> {
    let model = string_argument(&model, "model must be a string")?;
    super::media_presets_json(&model).map_err(|e| wire(&e))
}
/// JSON of the media preset that a printer's reported roll matches, or
/// `null`. Throws a `PrinterError` when the module refuses the call.
#[wasm_bindgen(js_name=matchMedia)]
pub fn match_media(
    #[wasm_bindgen(unchecked_param_type = "string")] model: JsValue,
    #[wasm_bindgen(unchecked_param_type = "number")] width_mm: JsValue,
    #[wasm_bindgen(unchecked_param_type = "number")] height_mm: JsValue,
) -> Result<String, JsValue> {
    let model = string_argument(&model, "model must be a string")?;
    let width_mm = number_argument(&width_mm, "width must be a number")?;
    let height_mm = number_argument(&height_mm, "height must be a number")?;
    super::match_media_json(&model, width_mm, height_mm).map_err(|e| wire(&e))
}
/// The status plan of a model, each write's bytes a `Uint8Array`. Throws a
/// `PrinterError` when the module refuses the call.
#[wasm_bindgen(js_name=statusPlan, unchecked_return_type = "StatusPlan")]
pub fn status_plan(
    #[wasm_bindgen(unchecked_param_type = "string")] model: JsValue,
) -> Result<JsValue, JsValue> {
    let model = string_argument(&model, "model must be a string")?;
    plan_object(super::status_plan_bytes(&model).map_err(|e| wire(&e))?)
}
/// JSON of an IPP message. Throws a `PrinterError` when the module refuses
/// the call.
#[wasm_bindgen(js_name=decodeIpp)]
pub fn decode_ipp(
    #[wasm_bindgen(unchecked_param_type = "Uint8Array")] data: JsValue,
    #[wasm_bindgen(unchecked_param_type = "number")] maximum_message_bytes: JsValue,
) -> Result<String, JsValue> {
    let data = bytes_argument(&data, "IPP data must be a Uint8Array")?;
    let maximum = whole_argument(
        &maximum_message_bytes,
        0.0,
        usize::MAX as f64,
        "the IPP limit must be a whole number of bytes",
    )? as usize;
    super::decode_ipp_json(&data, maximum).map_err(|e| wire(&e))
}

/// The bytes of an IPP message given as JSON. Throws a `PrinterError` when
/// the module refuses the call.
#[wasm_bindgen(js_name=encodeIpp)]
pub fn encode_ipp(
    #[wasm_bindgen(unchecked_param_type = "string")] input: JsValue,
    #[wasm_bindgen(unchecked_param_type = "number")] maximum_message_bytes: JsValue,
) -> Result<Vec<u8>, JsValue> {
    let input = string_argument(&input, "the IPP message must be JSON text")?;
    let maximum = whole_argument(
        &maximum_message_bytes,
        0.0,
        usize::MAX as f64,
        "the IPP limit must be a whole number of bytes",
    )? as usize;
    super::encode_ipp_json(&input, maximum).map_err(|e| wire(&e))
}
/// The plan of the pages, each write's bytes a `Uint8Array`. Throws a
/// `PrinterError` when the module refuses the call.
#[wasm_bindgen(js_name=plan, unchecked_return_type = "ProtocolPlan")]
pub fn plan(
    #[wasm_bindgen(unchecked_param_type = "string")] model: JsValue,
    #[wasm_bindgen(unchecked_param_type = "MonoPage[]")] pages: JsValue,
    #[wasm_bindgen(unchecked_param_type = "string")] options_json: JsValue,
) -> Result<JsValue, JsValue> {
    let model = string_argument(&model, "model must be a string")?;
    let options_json = string_argument(&options_json, "options must be JSON text")?;
    let (model, options_json) = (model.as_str(), options_json.as_str());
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
/// The pages as packed mono pages, `MonoPage`s that `plan` takes (story
/// E4-20): a colour page through its grey over white paper, a grey page
/// dithered with `raster` and each of its regions with its own settings, a
/// mono page as it is. Throws a `PrinterError` when the module refuses the
/// call.
#[wasm_bindgen(js_name=prepare, unchecked_return_type = "MonoPage[]")]
pub fn prepare(
    #[wasm_bindgen(unchecked_param_type = "PrinterPage[]")] pages: JsValue,
    #[wasm_bindgen(unchecked_param_type = "RasterSettings")] raster: JsValue,
) -> Result<JsValue, JsValue> {
    let error = |e: PrinterError| wire(&e);
    let count = array_length(
        &pages,
        ErrorCode::RequestInvalidArgument,
        "pages must be an array",
    )
    .map_err(error)?;
    let settings = read_raster(&raster).map_err(error)?;
    // As many pages as a batch job takes; more are refused before any is
    // read.
    if count as usize > super::plan_limits().max_batch_pages {
        return Err(wire(&super::prepare_too_many_pages()));
    }
    let pages = read_printer_pages(&pages, count).map_err(error)?;
    let prepared = super::prepare_pages(&pages, settings).map_err(error)?;
    let result = js_sys::Array::new();
    for page in &prepared {
        result.push(&mono_page_value(page));
    }
    Ok(result.into())
}
/// JSON of the status a printer's frames report. Throws a `PrinterError`
/// when the module refuses the call.
#[wasm_bindgen(js_name=parseStatus)]
pub fn parse_status(
    #[wasm_bindgen(unchecked_param_type = "string")] model: JsValue,
    #[wasm_bindgen(unchecked_param_type = "Uint8Array[]")] frames: JsValue,
) -> Result<String, JsValue> {
    let model = string_argument(&model, "model must be a string")?;
    let frames = read_frames(&frames).map_err(|e| wire(&e))?;
    super::parse_status_json(&model, &frames).map_err(|e| wire(&e))
}

/// Executes a plan through a structural browser transport: plan JSON, or a
/// plan object as `plan` and `statusPlan` return it, which the module reads
/// without JSON text and which executes the same bytes (a status plan, which
/// has no `source_commit`, gets the module's). All execution policy remains
/// in `mb-printer-executor`; JavaScript
/// only supplies the platform I/O operations. Rejects with a `PrinterError`
/// (`execute.invalid_plan`, `execute.invalid_timing`,
/// `execute.invalid_transport`) when the request is refused; a failure while
/// executing resolves to an `ExecutionResult` with an `errorCode`.
#[wasm_bindgen(js_name = executePlan, unchecked_return_type = "ExecutionResult")]
pub async fn execute_plan(
    #[wasm_bindgen(unchecked_param_type = "string | ProtocolPlan | StatusPlan")] plan: JsValue,
    transport: super::transport::BrowserTransport,
    #[wasm_bindgen(unchecked_param_type = "ReferenceTiming")] timing: JsValue,
    signal: Option<web_sys::AbortSignal>,
    #[wasm_bindgen(unchecked_optional_param_type = "(progress: ExecutionProgress) => void")]
    on_progress: Option<js_sys::Function>,
) -> Result<JsValue, JsValue> {
    let plan = read_plan(&plan)?;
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
