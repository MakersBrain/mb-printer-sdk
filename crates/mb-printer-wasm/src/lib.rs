// SPDX-License-Identifier: AGPL-3.0-or-later
//! WebAssembly-friendly JSON and JavaScript adapters over the portable printer
//! core and the shared asynchronous executor: the thermal-printer protocol
//! module of `@makersbrain/printer-sdk`.
//!
//! It reads no document. Pages come rendered, from the Studio module of
//! mb-studio-sdk (`renderMonoPage`) or any other renderer, and the printer
//! side fits, plans and executes them (story E2-22); a colour or grey page
//! is first prepared into a packed one-bit page (`prepare_pages`, story
//! E4-20).
#![forbid(unsafe_code)]
use mb_printer_core::{capabilities, ipp, media, page, protocol, raster};

pub mod error;
#[cfg(target_arch = "wasm32")]
mod transport;

pub use error::{ErrorCode, ErrorDetails, PrinterError};

/// The largest JSON an export returns: 128 MiB, the output cap the
/// document-side exports of mb-studio-sdk have too
/// (`ProcessingLimits::max_output_bytes`).
const PLAN_OUTPUT_BYTES: usize = 128 * 1024 * 1024;

/// The printer-side limits of the exports: planning, the head fitting and
/// the status parsers.
fn plan_limits() -> mb_printer_core::limits::PlanLimits {
    let mut limits = mb_printer_core::limits::PlanLimits::default();
    // JSON byte arrays can expand each binary byte to four encoded bytes.
    limits.max_plan_bytes = limits.max_plan_bytes.min(PLAN_OUTPUT_BYTES / 4);
    limits
}

/// `request.too_large`, with the text the exports gave for it.
pub(crate) fn request_too_large() -> PrinterError {
    PrinterError::new(
        ErrorCode::RequestTooLarge,
        "request exceeds encoded input limit",
    )
}

/// `request.invalid_json` for a JSON argument that did not parse, with the
/// parser's text, which can quote the request.
fn invalid_json(error: serde_json::Error) -> PrinterError {
    PrinterError::new(ErrorCode::RequestInvalidJson, error.to_string())
}

/// The printer of `model`, or `printer.unknown_model`.
fn printer(model: &str) -> Result<capabilities::PrinterDefinition, PrinterError> {
    capabilities::by_id(model).ok_or_else(|| {
        PrinterError::new(
            ErrorCode::PrinterUnknownModel,
            format!("unknown model: {model}"),
        )
    })
}

/// The JSON of a value that always serialises: the catalogue, presets,
/// statuses and plans are derived `Serialize` impls of strings, numbers,
/// booleans, sequences and structs, without a map of non-string keys.
fn json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

fn enforce_json_wire(inputs: &[&str]) -> Result<(), PrinterError> {
    let limit = mb_printer_core::limits::WireLimits::default().max_input_bytes;
    let total = inputs
        .iter()
        .try_fold(0usize, |total, input| total.checked_add(input.len()));
    if total.is_none_or(|bytes| bytes > limit) {
        Err(request_too_large())
    } else {
        Ok(())
    }
}

/// `plan.too_large` for a plan whose JSON is over the output cap.
fn output_too_large() -> PrinterError {
    PrinterError::new(
        ErrorCode::PlanTooLarge,
        "encoded output exceeds processing limit",
    )
}

fn bounded_json<T: serde::Serialize>(
    value: &T,
    max_output_bytes: usize,
) -> Result<String, PrinterError> {
    let encoded = json(value);
    if encoded.len() > max_output_bytes {
        Err(output_too_large())
    } else {
        Ok(encoded)
    }
}

/// A plan with its writes taken out (story E2-37): the plan JSON with each
/// write's `bytes` empty, and the bytes of the writes in the order of the
/// actions that hold them. `plan` and `statusPlan` return it as the plan
/// object with each write's `bytes` a `Uint8Array`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanBytes {
    /// The plan JSON with `"bytes":[]` in each command and raster write.
    pub skeleton: String,
    /// The bytes of each write, in the order of the actions.
    pub writes: Vec<Vec<u8>>,
}

impl PlanBytes {
    /// The writes of `actions` taken out, and the JSON of `plan` without
    /// them, held to `max_output_bytes` of the JSON the plan had before
    /// story E2-37, with each write as an array of numbers.
    fn take<T: serde::Serialize>(
        plan: &mut T,
        actions: impl Fn(&mut T) -> &mut Vec<protocol::Action>,
        max_output_bytes: usize,
    ) -> Result<Self, PrinterError> {
        let mut writes = Vec::new();
        for action in actions(plan).iter_mut() {
            if let protocol::Action::CommandWrite { bytes, .. }
            | protocol::Action::RasterWrite { bytes, .. } = action
            {
                writes.push(std::mem::take(bytes));
            }
        }
        let skeleton = json(plan);
        let length = writes.iter().fold(skeleton.len(), |length, write| {
            length.saturating_add(encoded_bytes_len(write) - 2)
        });
        if length > max_output_bytes {
            return Err(output_too_large());
        }
        Ok(Self { skeleton, writes })
    }

    /// The plan JSON as the exports returned it before story E2-37: each
    /// write's bytes as a JSON array of numbers.
    pub fn to_json(&self) -> String {
        const EMPTY: &str = "\"bytes\":[]";
        let length = self
            .writes
            .iter()
            .fold(self.skeleton.len(), |length, write| {
                length.saturating_add(encoded_bytes_len(write) - 2)
            });
        let mut text = String::with_capacity(length);
        let mut rest = self.skeleton.as_str();
        for write in &self.writes {
            // `"bytes":[]` cannot occur inside a JSON string, where a quote
            // is escaped, so each match is a write's empty bytes.
            let Some(at) = rest.find(EMPTY) else { break };
            text.push_str(&rest[..at + EMPTY.len() - 2]);
            push_bytes_json(&mut text, write);
            rest = &rest[at + EMPTY.len()..];
        }
        text.push_str(rest);
        text
    }
}

/// Writes `bytes` to `text` as a JSON array of numbers, digit by digit,
/// without a string for each number.
pub(crate) fn push_bytes_json(text: &mut String, bytes: &[u8]) {
    text.push('[');
    for (index, &byte) in bytes.iter().enumerate() {
        if index > 0 {
            text.push(',');
        }
        if byte >= 100 {
            text.push(char::from(b'0' + byte / 100));
        }
        if byte >= 10 {
            text.push(char::from(b'0' + byte / 10 % 10));
        }
        text.push(char::from(b'0' + byte % 10));
    }
    text.push(']');
}

/// The length of `bytes` as a JSON array of numbers.
fn encoded_bytes_len(bytes: &[u8]) -> usize {
    let digits: usize = bytes
        .iter()
        .map(|byte| match byte {
            0..=9 => 1,
            10..=99 => 2,
            _ => 3,
        })
        .sum();
    2 + digits + bytes.len().saturating_sub(1)
}

pub fn capabilities_json() -> String {
    serde_json::to_string(&capabilities::bundled()).unwrap_or_else(|_| "[]".into())
}
/// Identity of this SDK build, recorded at compile time by `build.rs`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildInfo {
    /// Cargo package name of the bindings crate.
    pub name: &'static str,
    /// Cargo package version shared by every workspace crate.
    pub version: &'static str,
    /// Full git commit the bindings were compiled from, or `unknown`.
    pub commit: &'static str,
    /// Whether tracked files were modified when the bindings were compiled.
    pub dirty: bool,
    /// Commit of the reference protocol implementation stamped into every plan.
    pub protocol_source_commit: &'static str,
}
pub const BUILD_INFO: BuildInfo = BuildInfo {
    name: env!("CARGO_PKG_NAME"),
    version: env!("CARGO_PKG_VERSION"),
    commit: env!("MB_SDK_GIT_COMMIT"),
    dirty: matches!(env!("MB_SDK_GIT_DIRTY").as_bytes(), b"1"),
    protocol_source_commit: protocol::SOURCE_COMMIT,
};
pub fn build_info_json() -> String {
    serde_json::to_string(&BUILD_INFO)
        .unwrap_or_else(|_| "{\"name\":\"mb-printer-wasm\",\"version\":\"unknown\"}".into())
}
pub fn protocol_plan_json(
    model: &str,
    width_bytes: u16,
    height: u32,
    bytes_json: &str,
) -> Result<String, PrinterError> {
    enforce_json_wire(&[bytes_json])?;
    let limits = plan_limits();
    let printer = printer(model)?;
    let data: Vec<u8> = serde_json::from_str(bytes_json).map_err(invalid_json)?;
    let too_large = || {
        PrinterError::new(
            ErrorCode::PlanPageTooLarge,
            "raster dimensions exceed processing limit",
        )
    };
    let pixels = u64::from(width_bytes)
        .checked_mul(8)
        .and_then(|width| width.checked_mul(u64::from(height)))
        .ok_or_else(too_large)?;
    if pixels > limits.max_page_pixels || data.len() > limits.max_plan_bytes {
        return Err(too_large());
    }
    let raster = protocol::Raster {
        width_bytes,
        height,
        data,
    };
    let options = protocol::Options {
        brother_media: (printer.protocol == capabilities::Protocol::Brother).then_some(
            protocol::BrotherMedia {
                width_mm: 62,
                length_mm: 29,
                continuous: false,
                feed_margin: 0,
            },
        ),
        ..Default::default()
    };
    let plan = protocol::plan_with(&printer, &raster, &options, &limits).map_err(plan_error)?;
    bounded_json(&plan, PLAN_OUTPUT_BYTES)
}
/// Every media a model can carry, already filtered by head width and tape width.
pub fn media_presets_json(model: &str) -> Result<String, PrinterError> {
    Ok(json(&media::presets_for(&printer(model)?)))
}
/// Names the media a printer reported, or `null` when nothing matches.
pub fn match_media_json(
    model: &str,
    width_mm: f64,
    height_mm: f64,
) -> Result<String, PrinterError> {
    Ok(json(&media::match_media(
        &printer(model)?,
        width_mm,
        height_mm,
    )))
}

/// The status plan of a model, as `statusPlan` returns it: its actions,
/// then its protocol, without a source commit.
#[derive(serde::Serialize)]
struct StatusPlan {
    actions: Vec<protocol::Action>,
    protocol: capabilities::Protocol,
}

fn status_plan(model: &str) -> Result<StatusPlan, PrinterError> {
    let printer = printer(model)?;
    let plan = protocol::status_plan(&printer).map_err(status_plan_error)?;
    Ok(StatusPlan {
        actions: plan.actions,
        protocol: plan.protocol,
    })
}

/// `printer.status_unsupported` for a printer without a status request,
/// with the text the exports gave for it.
fn status_plan_error(error: protocol::PlanError) -> PrinterError {
    match error {
        protocol::PlanError::Unsupported("status request") => {
            PrinterError::new(ErrorCode::PrinterStatusUnsupported, error.to_string())
        }
        error => plan_error(error),
    }
}

/// Document-free plan that only asks the printer for its status, as JSON
/// with each write as an array of numbers.
pub fn status_plan_json(model: &str) -> Result<String, PrinterError> {
    Ok(json(&status_plan(model)?))
}

/// Document-free plan that only asks the printer for its status, with its
/// writes taken out, as `statusPlan` returns it (story E2-37).
/// [`PlanBytes::to_json`] gives the text of [`status_plan_json`].
pub fn status_plan_bytes(model: &str) -> Result<PlanBytes, PrinterError> {
    let mut plan = status_plan(model)?;
    PlanBytes::take(&mut plan, |plan| &mut plan.actions, usize::MAX)
}
/// Decodes the `1a <type> <payload>` notification frames a Phomemo printer
/// returns to the `1f 11` queries. Input is a JSON array of byte arrays.
///
/// The WebAssembly module no longer exports it (story E2-22): `parseStatus`
/// replaced it, and the tests compare `parse_status_json` with it.
pub fn parse_phomemo_status_json(frames_json: &str) -> Result<String, PrinterError> {
    enforce_json_wire(&[frames_json])?;
    let frames: Vec<Vec<u8>> = serde_json::from_str(frames_json).map_err(invalid_json)?;
    Ok(json(&phomemo_status(&frames)?))
}
/// Decodes the 32-byte reply a Brother printer returns to `ESC i S`.
///
/// The WebAssembly module no longer exports it (story E2-22): `parseStatus`
/// replaced it, and the tests compare `parse_status_json` with it.
pub fn parse_brother_status_json(data: &[u8]) -> Result<String, PrinterError> {
    Ok(json(&brother_status(data)?))
}

/// The Phomemo status of `frames`, within the status limits of `PlanLimits`.
fn phomemo_status(frames: &[Vec<u8>]) -> Result<protocol::PhomemoStatus, PrinterError> {
    let limits = plan_limits();
    let bytes = frames
        .iter()
        .try_fold(0usize, |total, frame| total.checked_add(frame.len()));
    if frames.len() > limits.max_status_frames
        || bytes.is_none_or(|bytes| bytes > limits.max_status_bytes)
    {
        return Err(status_frames_too_large());
    }
    Ok(protocol::phomemo_parse_status(frames))
}

/// The Brother status of one reply, within the status bytes of `PlanLimits`.
fn brother_status(data: &[u8]) -> Result<protocol::BrotherStatus, PrinterError> {
    if data.len() > plan_limits().max_status_bytes {
        return Err(PrinterError::new(
            ErrorCode::StatusTooLarge,
            "status frame exceeds processing limit",
        ));
    }
    protocol::brother_parse_status(data)
        .map_err(|text| PrinterError::new(ErrorCode::StatusInvalidReply, text))
}

/// `status.too_large` for more status frames than `PlanLimits` reads.
pub(crate) fn status_frames_too_large() -> PrinterError {
    PrinterError::new(
        ErrorCode::StatusTooLarge,
        "status frames exceed processing limit",
    )
}

/// Decode bounded IPP bytes using the same portable codec as native clients.
pub fn decode_ipp_json(data: &[u8], maximum_message_bytes: usize) -> Result<String, PrinterError> {
    let limits = ipp::Limits {
        max_message_bytes: maximum_message_bytes,
        ..ipp::Limits::default()
    };
    let message = ipp::decode(data, limits).map_err(|error| {
        let code = match error {
            ipp::DecodeError::InvalidLimits => ErrorCode::RequestInvalidArgument,
            ipp::DecodeError::MessageTooLarge { .. } | ipp::DecodeError::Limit { .. } => {
                ErrorCode::IppTooLarge
            }
            _ => ErrorCode::IppInvalid,
        };
        PrinterError::new(code, error.to_string())
    })?;
    Ok(json(&message))
}

/// Encode a typed IPP message without accessing HTTP, TLS, Tokio, or browser
/// globals. Promise/AbortSignal transport adapters remain in TypeScript.
pub fn encode_ipp_json(input: &str, maximum_message_bytes: usize) -> Result<Vec<u8>, PrinterError> {
    let message: ipp::Message = serde_json::from_str(input).map_err(invalid_json)?;
    message
        .encode(ipp::Limits {
            max_message_bytes: maximum_message_bytes,
            ..ipp::Limits::default()
        })
        .map_err(|error| {
            let code = match error {
                ipp::EncodeError::InvalidLimits => ErrorCode::RequestInvalidArgument,
                ipp::EncodeError::Limit { .. } => ErrorCode::IppTooLarge,
                _ => ErrorCode::IppInvalid,
            };
            PrinterError::new(code, error.to_string())
        })
}
/// Plans pages that each carry their dpi and media for a printer model, as
/// plan JSON: one page, or a batch when the options say `"batch": true`.
///
/// `options_json` is the options JSON of the print exports that rendered and
/// planned in one call until story E2-22, plus `batch`, as
/// `page::JobOptions::from_json` reads it. The plan and the error texts are
/// theirs for the same pages and options (story E2-09).
///
/// # Errors
///
/// The first fault: the encoded input limit, an unknown model, the options
/// JSON, then the planning (`page::plan_pages`), each with the text those
/// exports gave ([`PrinterError::text`]).
pub fn plan_json(
    model: &str,
    pages: &[page::Page],
    options_json: &str,
) -> Result<String, PrinterError> {
    bounded_json(&plan_pages(model, pages, options_json)?, PLAN_OUTPUT_BYTES)
}

/// Plans pages as [`plan_json`] does, with the plan's writes taken out, as
/// `plan` returns it (story E2-37). [`PlanBytes::to_json`] gives the text
/// of [`plan_json`], and the errors are its errors.
pub fn plan_bytes(
    model: &str,
    pages: &[page::Page],
    options_json: &str,
) -> Result<PlanBytes, PrinterError> {
    let mut plan = plan_pages(model, pages, options_json)?;
    PlanBytes::take(&mut plan, |plan| &mut plan.actions, PLAN_OUTPUT_BYTES)
}

fn plan_pages(
    model: &str,
    pages: &[page::Page],
    options_json: &str,
) -> Result<protocol::Plan, PrinterError> {
    enforce_json_wire(&[options_json])?;
    let printer = printer(model)?;
    let job = page::JobOptions::from_json(options_json).map_err(invalid_json)?;
    page::plan_pages(&printer, pages, &job, &plan_limits()).map_err(print_path_error)
}

/// The most pixel bytes the pages of one `prepare` call hold together,
/// counted before each page is copied out of JavaScript: 128 MiB, the
/// output cap of the exports (`PLAN_OUTPUT_BYTES`). That is about 134
/// million grey dots or 33 million colour dots, against the 400 million
/// packed dots of one `plan` call, so a long batch is prepared in several
/// calls, a page or a few at a time, and planned in one.
pub const PREPARE_INPUT_BYTES: usize = PLAN_OUTPUT_BYTES;

/// The most regions one `prepare` call takes, its pages together. A region
/// is an image whose own raster hint differs from the output's; more than
/// this in one call is no design. One cap for the call bounds each page too,
/// and refuses a request with one code however its regions are spread.
pub const PREPARE_MAX_REGIONS: usize = 10_000;

/// `prepare.invalid_page` for the page at `index` of a `prepare` call, with
/// the field at fault. The text names the call, so that it never stands for
/// `page.invalid` too.
pub(crate) fn prepare_page_fault(
    index: u32,
    field: Option<&'static str>,
    what: &str,
) -> PrinterError {
    PrinterError::new(
        ErrorCode::PrepareInvalidPage,
        format!("page {index} to prepare: {what}"),
    )
    .with_details(ErrorDetails {
        page: Some(index),
        field,
        ..ErrorDetails::default()
    })
}

/// `prepare.invalid_page` for the regions of the page at `page`, with the
/// region's index as `item` when one region is at fault.
pub(crate) fn prepare_region_fault(page: u32, item: Option<u32>, what: &str) -> PrinterError {
    let what = match item {
        Some(item) => format!("region {item}: {what}"),
        None => what.to_owned(),
    };
    let error = prepare_page_fault(page, Some("/regions"), &what);
    let details = ErrorDetails {
        item,
        ..*error.details()
    };
    error.with_details(details)
}

/// `prepare.pages_too_large` with its text, and with the page and field at
/// which the call passes a cap of its regions.
fn prepare_too_large(text: &str, page: Option<u32>) -> PrinterError {
    let error = PrinterError::new(ErrorCode::PreparePagesTooLarge, text);
    match page {
        Some(page) => error.with_details(ErrorDetails {
            page: Some(page),
            field: Some("/regions"),
            ..ErrorDetails::default()
        }),
        None => error,
    }
}

/// More pages than one `prepare` call takes, as many as a batch job.
pub(crate) fn prepare_too_many_pages() -> PrinterError {
    prepare_too_large("more pages than one call prepares", None)
}

/// Pixels over `PREPARE_INPUT_BYTES` together.
pub(crate) fn prepare_too_many_bytes() -> PrinterError {
    prepare_too_large("pages to prepare exceed processing limit", None)
}

/// More regions than `PREPARE_MAX_REGIONS` together, passed at `page`.
pub(crate) fn prepare_too_many_regions(page: u32) -> PrinterError {
    prepare_too_large("more regions than one call prepares", Some(page))
}

/// The raster settings of a `prepare` call: an object of an output
/// profile's `raster` in the Studio v6 schema, `dither` and `threshold`,
/// each optional (`raster::RasterSettings`).
///
/// # Errors
///
/// `request.invalid_argument` for a value that is not an object, or an
/// object with another member or a value the schema does not allow.
pub fn raster_settings(value: &serde_json::Value) -> Result<raster::RasterSettings, PrinterError> {
    if !value.is_object() {
        return Err(PrinterError::new(
            ErrorCode::RequestInvalidArgument,
            "raster settings must be an object",
        ));
    }
    serde_json::from_value(value.clone()).map_err(|error| raster_settings_fault(&error.to_string()))
}

/// `request.invalid_argument` for raster settings the schema does not allow.
pub(crate) fn raster_settings_fault(what: &str) -> PrinterError {
    PrinterError::new(
        ErrorCode::RequestInvalidArgument,
        format!("raster settings: {what}"),
    )
}

/// The region at `item` of the page at `page` of a `prepare` call: an
/// object of an image's `rasterHint` area (`raster::RasterRegion`).
///
/// # Errors
///
/// `prepare.invalid_page` at `/regions`, with the region's index as `item`,
/// for a value that is not an object, or an object with another member, a
/// member of another type or range, or a setting that is `null`.
pub fn raster_region(
    value: &serde_json::Value,
    page: u32,
    item: u32,
) -> Result<raster::RasterRegion, PrinterError> {
    if !value.is_object() {
        return Err(prepare_region_fault(page, Some(item), "not an object"));
    }
    serde_json::from_value(value.clone())
        .map_err(|error| prepare_region_fault(page, Some(item), &error.to_string()))
}

/// Checks a `prepare` call against its caps before any page is dithered:
/// at most `PlanLimits::max_batch_pages` pages; at most
/// `PREPARE_INPUT_BYTES` of pixels together; at most
/// `PlanLimits::max_page_pixels` pixels a page; at most
/// `PREPARE_MAX_REGIONS` regions together; and regions that dither at most
/// as many dots as the call's grey and colour pages hold together plus the
/// largest of them, so that the regions at most double the dithering of a
/// call of one page and add a page's to a longer one. A region's dots are the
/// part of its rectangle on its page (`RasterRegion::dots_on`).
///
/// # Errors
///
/// `prepare.pages_too_large` for a cap of the call, with the page and
/// `/regions` for a cap of the regions, and `prepare.invalid_page` for a
/// page over the page pixels.
pub fn check_prepare(pages: &[raster::PrinterPage]) -> Result<(), PrinterError> {
    let limits = plan_limits();
    if pages.len() > limits.max_batch_pages {
        return Err(prepare_too_many_pages());
    }
    let mut bytes = 0u64;
    let mut budget = 0u64;
    let mut largest = 0u64;
    let mut regions = 0usize;
    for (index, page) in pages.iter().enumerate() {
        let index = u32::try_from(index).unwrap_or(u32::MAX);
        let (width, height, length, page_regions) = match &page.form {
            raster::PageForm::Rgba { raster, regions } => (
                raster.width,
                raster.height,
                raster.pixels.len(),
                regions.len(),
            ),
            raster::PageForm::Grey { raster, regions } => (
                raster.width,
                raster.height,
                raster.pixels.len(),
                regions.len(),
            ),
            raster::PageForm::Mono(raster) => {
                (raster.width(), raster.height(), raster.bytes().len(), 0)
            }
        };
        bytes = bytes.saturating_add(length as u64);
        if bytes > PREPARE_INPUT_BYTES as u64 {
            return Err(prepare_too_many_bytes());
        }
        let dots = u64::from(width) * u64::from(height);
        if dots > limits.max_page_pixels {
            return Err(prepare_page_fault(
                index,
                None,
                &raster::RasterError::Dimensions.to_string(),
            ));
        }
        regions = regions.saturating_add(page_regions);
        if regions > PREPARE_MAX_REGIONS {
            return Err(prepare_too_many_regions(index));
        }
        if !matches!(page.form, raster::PageForm::Mono(_)) {
            budget += dots;
            largest = largest.max(dots);
        }
    }
    let budget = budget + largest;
    let mut dithered = 0u64;
    for (index, page) in pages.iter().enumerate() {
        let (width, height, regions) = match &page.form {
            raster::PageForm::Rgba { raster, regions } => (raster.width, raster.height, regions),
            raster::PageForm::Grey { raster, regions } => (raster.width, raster.height, regions),
            raster::PageForm::Mono(_) => continue,
        };
        for region in regions {
            dithered = dithered.saturating_add(region.dots_on(width, height));
            if dithered > budget {
                return Err(prepare_too_large(
                    "regions cover more dots than one call prepares",
                    Some(u32::try_from(index).unwrap_or(u32::MAX)),
                ));
            }
        }
    }
    Ok(())
}

/// Prepares pages for a mono printer (story E4-20): each page as the packed
/// one-bit page `plan` takes, with its dpi and media, as
/// `raster::prepare` makes it with `settings`: a colour page through its
/// grey over white paper, a grey page dithered with `settings` and each of
/// its regions with its own, a one-bit page as it is. The call is checked
/// against its caps first (`check_prepare`).
///
/// # Errors
///
/// The errors of `check_prepare`, and `prepare.invalid_page`, with the
/// page's index, for a page whose pixels do not match its size, which the
/// bindings refuse before.
pub fn prepare_pages(
    pages: &[raster::PrinterPage],
    settings: raster::RasterSettings,
) -> Result<Vec<page::Page>, PrinterError> {
    check_prepare(pages)?;
    raster::prepare(pages, settings).map_err(|error| {
        let field = matches!(error.source, raster::RasterError::Length).then_some("/pixels");
        prepare_page_fault(
            u32::try_from(error.page).unwrap_or(u32::MAX),
            field,
            &error.source.to_string(),
        )
    })
}

/// Decodes the status frames a printer returned to its `status_plan`, as
/// JSON: the model's protocol, the status, and for a Brother printer the
/// media preset that matches the reported roll, when one does.
///
/// A Brother printer's status is its last frame, decoded as
/// `parse_brother_status_json` does, with the preset `match_media_json`
/// names for its width and length. The Phomemo families' frames are decoded
/// together, as `parse_phomemo_status_json` does. The keys are in the order
/// the editor built its status from those exports: `protocol`, then the
/// status, then `media`, left out when nothing matches. A printer that
/// `status_plan` refuses is refused with its text.
///
/// # Errors
///
/// An unknown model, a printer without a status request, the status limits
/// of `PlanLimits`, or the Brother status's own error.
pub fn parse_status_json(model: &str, frames: &[Vec<u8>]) -> Result<String, PrinterError> {
    #[derive(serde::Serialize)]
    struct Status<T> {
        protocol: capabilities::Protocol,
        #[serde(flatten)]
        status: T,
        #[serde(skip_serializing_if = "Option::is_none")]
        media: Option<media::MediaPreset>,
    }
    let printer = printer(model)?;
    match printer.protocol {
        capabilities::Protocol::Brother => {
            let status = brother_status(frames.last().map_or(&[][..], Vec::as_slice))?;
            let media = media::match_media(
                &printer,
                f64::from(status.media_width_mm),
                f64::from(status.media_length_mm),
            );
            Ok(json(&Status {
                protocol: printer.protocol,
                status,
                media,
            }))
        }
        capabilities::Protocol::MSeries
        | capabilities::Protocol::M02
        | capabilities::Protocol::M04
        | capabilities::Protocol::M110
        | capabilities::Protocol::DSeries
        | capabilities::Protocol::P12 => Ok(json(&Status {
            protocol: printer.protocol,
            status: phomemo_status(frames)?,
            media: None,
        })),
        capabilities::Protocol::Tspl => Err(status_plan_error(protocol::PlanError::Unsupported(
            "status request",
        ))),
    }
}

/// Fits a page to `printer`'s head as its plan does: `page::fit_to_head`
/// with the page's media and the printer-side limits, the Brother media
/// fit, the rotation and the head placement. The printer side's records of
/// page to plan (`fixtures/protocol/page-plans.json`) keep its result.
///
/// # Errors
///
/// The head fitting's, with the texts the print exports gave.
pub fn head_raster(
    page: &page::Page,
    printer: &capabilities::PrinterDefinition,
) -> Result<protocol::Raster, PrinterError> {
    page::fit_to_head(&page.raster.unpack(), printer, &page.media, &plan_limits())
        .map_err(print_path_error)
}

/// The error of a page error on the print path, with its text: the head
/// fitting's as the renderer's `render_for_printer` gave it before story
/// E2-11 (`RenderError::TooLarge` and `RenderError::Resource`), the others
/// as they are.
fn print_path_error(error: page::PageError) -> PrinterError {
    use page::PageError;
    let code = match &error {
        PageError::InvalidPage | PageError::TooLarge => {
            return PrinterError::new(ErrorCode::PlanPageTooLarge, "canvas is too large");
        }
        PageError::MediaDependentHeadWidth => {
            return PrinterError::new(
                ErrorCode::PlanMediaDependentHead,
                format!("unsupported resource element: {error}"),
            );
        }
        PageError::Plan(error) => return plan_error(error.clone()),
        PageError::SinglePageCount => ErrorCode::PlanSinglePageCount,
        PageError::BatchPageCount => ErrorCode::PlanBatchPageCount,
        PageError::BatchUnsupported => ErrorCode::PlanBatchUnsupported,
        PageError::MixedBatch => ErrorCode::PlanBatchMixed,
        PageError::BatchLabelCount => ErrorCode::PlanBatchLabelCount,
        PageError::ContinuousMediaUnsupported => ErrorCode::PlanContinuousUnsupported,
        PageError::ContinuousLength => ErrorCode::PlanContinuousLength,
        PageError::ContinuousOptionsWithoutContinuousMedia => ErrorCode::PlanContinuousOptions,
        // No bundled printer with continuous media lacks a cut mode or
        // chained copies, so these have no code of their own.
        PageError::CutModeUnsupported | PageError::ChainedRasterUnsupported => {
            ErrorCode::PlanUnsupported
        }
        PageError::ExtraFeedOutOfRange => ErrorCode::PlanExtraFeedRange,
        PageError::CutEveryRange => ErrorCode::PlanCopyCountRange,
        PageError::TsplMediaRange | PageError::BrotherMediaRange => ErrorCode::PlanOutOfRange,
        // Any error a later core adds.
        _ => ErrorCode::PlanOutOfRange,
    };
    PrinterError::new(code, error.to_string())
}

/// The error of a protocol plan error, with its text.
fn plan_error(error: protocol::PlanError) -> PrinterError {
    let code = match error {
        protocol::PlanError::RasterLength => ErrorCode::PageInvalid,
        protocol::PlanError::Range(_) => ErrorCode::PlanOutOfRange,
        protocol::PlanError::Unsupported(_) => ErrorCode::PlanUnsupported,
        protocol::PlanError::Limit(_) => ErrorCode::PlanTooLarge,
    };
    PrinterError::new(code, error.to_string())
}
#[cfg(target_arch = "wasm32")]
#[path = "wasm/bindings.rs"]
mod bindings;
#[cfg(target_arch = "wasm32")]
#[path = "wasm/page_types.rs"]
mod page_types;
#[cfg(target_arch = "wasm32")]
#[path = "wasm/plan_types.rs"]
mod plan_types;

#[cfg(test)]
mod limit_tests {
    use super::*;

    /// The printer limits are the defaults with the plan's owned bytes capped
    /// at a quarter of the output cap, as the exports had them when one
    /// `ProcessingLimits` held both sides.
    #[test]
    fn printer_limits_keep_the_values_the_exports_had() {
        let expected = mb_printer_core::limits::PlanLimits {
            max_plan_bytes: PLAN_OUTPUT_BYTES / 4,
            ..mb_printer_core::limits::PlanLimits::default()
        };
        assert_eq!(plan_limits(), expected);
        assert_eq!(plan_limits().max_plan_bytes, 32 * 1024 * 1024);
    }
}
