// SPDX-License-Identifier: AGPL-3.0-or-later
//! WebAssembly-friendly JSON and JavaScript adapters over the portable printer
//! core and the shared asynchronous executor: the thermal-printer protocol
//! module of `@makersbrain/printer-sdk`.
//!
//! It reads no document. Pages come rendered, from the Studio module of
//! mb-studio-sdk (`renderMonoPage`) or any other renderer, and the printer
//! side fits, plans and executes them (story E2-22).
#![forbid(unsafe_code)]
use mb_printer_core::{capabilities, ipp, media, page, protocol};

#[cfg(target_arch = "wasm32")]
mod transport;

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

fn enforce_json_wire(inputs: &[&str]) -> Result<(), String> {
    let limit = mb_printer_core::limits::WireLimits::default().max_input_bytes;
    let total = inputs
        .iter()
        .try_fold(0usize, |total, input| total.checked_add(input.len()));
    if total.is_none_or(|bytes| bytes > limit) {
        Err("request exceeds encoded input limit".into())
    } else {
        Ok(())
    }
}

fn bounded_json<T: serde::Serialize>(value: &T, max_output_bytes: usize) -> Result<String, String> {
    let encoded = serde_json::to_string(value).map_err(|error| error.to_string())?;
    if encoded.len() > max_output_bytes {
        Err("encoded output exceeds processing limit".into())
    } else {
        Ok(encoded)
    }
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
) -> Result<String, String> {
    enforce_json_wire(&[bytes_json])?;
    let limits = plan_limits();
    let printer = capabilities::by_id(model).ok_or_else(|| format!("unknown model: {model}"))?;
    let data: Vec<u8> = serde_json::from_str(bytes_json).map_err(|e| e.to_string())?;
    let pixels = u64::from(width_bytes)
        .checked_mul(8)
        .and_then(|width| width.checked_mul(u64::from(height)))
        .ok_or_else(|| "raster dimensions exceed processing limit".to_owned())?;
    if pixels > limits.max_page_pixels || data.len() > limits.max_plan_bytes {
        return Err("raster dimensions exceed processing limit".into());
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
    let plan =
        protocol::plan_with(&printer, &raster, &options, &limits).map_err(|e| e.to_string())?;
    bounded_json(&plan, PLAN_OUTPUT_BYTES)
}
/// Every media a model can carry, already filtered by head width and tape width.
pub fn media_presets_json(model: &str) -> Result<String, String> {
    let printer = capabilities::by_id(model).ok_or_else(|| format!("unknown model: {model}"))?;
    serde_json::to_string(&media::presets_for(&printer)).map_err(|e| e.to_string())
}
/// Names the media a printer reported, or `null` when nothing matches.
pub fn match_media_json(model: &str, width_mm: f64, height_mm: f64) -> Result<String, String> {
    let printer = capabilities::by_id(model).ok_or_else(|| format!("unknown model: {model}"))?;
    serde_json::to_string(&media::match_media(&printer, width_mm, height_mm))
        .map_err(|e| e.to_string())
}
/// Document-free plan that only asks the printer for its status.
pub fn status_plan_json(model: &str) -> Result<String, String> {
    let printer = capabilities::by_id(model).ok_or_else(|| format!("unknown model: {model}"))?;
    let plan = protocol::status_plan(&printer).map_err(|e| e.to_string())?;
    serde_json::to_string(&serde_json::json!({"protocol":plan.protocol,"actions":plan.actions}))
        .map_err(|e| e.to_string())
}
/// Decodes the `1a <type> <payload>` notification frames a Phomemo printer
/// returns to the `1f 11` queries. Input is a JSON array of byte arrays.
///
/// The WebAssembly module no longer exports it (story E2-22): `parseStatus`
/// replaced it, and the tests compare `parse_status_json` with it.
pub fn parse_phomemo_status_json(frames_json: &str) -> Result<String, String> {
    enforce_json_wire(&[frames_json])?;
    let frames: Vec<Vec<u8>> = serde_json::from_str(frames_json).map_err(|e| e.to_string())?;
    serde_json::to_string(&phomemo_status(&frames)?).map_err(|e| e.to_string())
}
/// Decodes the 32-byte reply a Brother printer returns to `ESC i S`.
///
/// The WebAssembly module no longer exports it (story E2-22): `parseStatus`
/// replaced it, and the tests compare `parse_status_json` with it.
pub fn parse_brother_status_json(data: &[u8]) -> Result<String, String> {
    serde_json::to_string(&brother_status(data)?).map_err(|e| e.to_string())
}

/// The Phomemo status of `frames`, within the status limits of `PlanLimits`.
fn phomemo_status(frames: &[Vec<u8>]) -> Result<protocol::PhomemoStatus, String> {
    let limits = plan_limits();
    let bytes = frames
        .iter()
        .try_fold(0usize, |total, frame| total.checked_add(frame.len()));
    if frames.len() > limits.max_status_frames
        || bytes.is_none_or(|bytes| bytes > limits.max_status_bytes)
    {
        return Err("status frames exceed processing limit".into());
    }
    Ok(protocol::phomemo_parse_status(frames))
}

/// The Brother status of one reply, within the status bytes of `PlanLimits`.
fn brother_status(data: &[u8]) -> Result<protocol::BrotherStatus, String> {
    if data.len() > plan_limits().max_status_bytes {
        return Err("status frame exceeds processing limit".into());
    }
    protocol::brother_parse_status(data).map_err(|e| e.to_owned())
}

/// Decode bounded IPP bytes using the same portable codec as native clients.
pub fn decode_ipp_json(data: &[u8], maximum_message_bytes: usize) -> Result<String, String> {
    let limits = ipp::Limits {
        max_message_bytes: maximum_message_bytes,
        ..ipp::Limits::default()
    };
    let message = ipp::decode(data, limits).map_err(|error| error.to_string())?;
    serde_json::to_string(&message).map_err(|error| error.to_string())
}

/// Encode a typed IPP message without accessing HTTP, TLS, Tokio, or browser
/// globals. Promise/AbortSignal transport adapters remain in TypeScript.
pub fn encode_ipp_json(input: &str, maximum_message_bytes: usize) -> Result<Vec<u8>, String> {
    let message: ipp::Message = serde_json::from_str(input).map_err(|error| error.to_string())?;
    message
        .encode(ipp::Limits {
            max_message_bytes: maximum_message_bytes,
            ..ipp::Limits::default()
        })
        .map_err(|error| error.to_string())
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
/// The text of the first fault: the encoded input limit, an unknown model,
/// the options JSON, then the planning (`page::plan_pages`), with the texts
/// those exports gave.
pub fn plan_json(model: &str, pages: &[page::Page], options_json: &str) -> Result<String, String> {
    enforce_json_wire(&[options_json])?;
    let printer = capabilities::by_id(model).ok_or_else(|| format!("unknown model: {model}"))?;
    let job = page::JobOptions::from_json(options_json).map_err(|e| e.to_string())?;
    plan_pages_json(&printer, pages, &job)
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
pub fn parse_status_json(model: &str, frames: &[Vec<u8>]) -> Result<String, String> {
    #[derive(serde::Serialize)]
    struct Status<T> {
        protocol: capabilities::Protocol,
        #[serde(flatten)]
        status: T,
        #[serde(skip_serializing_if = "Option::is_none")]
        media: Option<media::MediaPreset>,
    }
    let printer = capabilities::by_id(model).ok_or_else(|| format!("unknown model: {model}"))?;
    match printer.protocol {
        capabilities::Protocol::Brother => {
            let status = brother_status(frames.last().map_or(&[][..], Vec::as_slice))?;
            let media = media::match_media(
                &printer,
                f64::from(status.media_width_mm),
                f64::from(status.media_length_mm),
            );
            serde_json::to_string(&Status {
                protocol: printer.protocol,
                status,
                media,
            })
            .map_err(|e| e.to_string())
        }
        capabilities::Protocol::MSeries
        | capabilities::Protocol::M02
        | capabilities::Protocol::M04
        | capabilities::Protocol::M110
        | capabilities::Protocol::DSeries
        | capabilities::Protocol::P12 => serde_json::to_string(&Status {
            protocol: printer.protocol,
            status: phomemo_status(frames)?,
            media: None,
        })
        .map_err(|e| e.to_string()),
        capabilities::Protocol::Tspl => {
            Err(protocol::PlanError::Unsupported("status request").to_string())
        }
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
) -> Result<protocol::Raster, String> {
    page::fit_to_head(&page.raster.unpack(), printer, &page.media, &plan_limits())
        .map_err(print_path_error)
}

/// Plans pages with the printer-side limits, as plan JSON within the output
/// cap.
fn plan_pages_json(
    printer: &capabilities::PrinterDefinition,
    pages: &[page::Page],
    job: &page::JobOptions,
) -> Result<String, String> {
    let plan = page::plan_pages(printer, pages, job, &plan_limits()).map_err(print_path_error)?;
    bounded_json(&plan, PLAN_OUTPUT_BYTES)
}

/// The text of a page error on the print path: the head fitting's as the
/// renderer's `render_for_printer` gave it before story E2-11
/// (`RenderError::TooLarge` and `RenderError::Resource`), the others as they
/// are.
fn print_path_error(error: page::PageError) -> String {
    match error {
        page::PageError::InvalidPage | page::PageError::TooLarge => "canvas is too large".into(),
        page::PageError::MediaDependentHeadWidth => {
            format!("unsupported resource element: {error}")
        }
        error => error.to_string(),
    }
}
#[cfg(target_arch = "wasm32")]
#[path = "wasm/bindings.rs"]
mod bindings;
#[cfg(target_arch = "wasm32")]
#[path = "wasm/page_types.rs"]
mod page_types;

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
