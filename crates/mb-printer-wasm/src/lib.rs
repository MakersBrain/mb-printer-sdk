// SPDX-License-Identifier: AGPL-3.0-or-later
//! WebAssembly-friendly JSON and JavaScript adapters over the portable printer
//! core, the v5 document code of mb-studio-render and the shared asynchronous
//! executor.
//!
//! The default feature `studio` holds the Studio exports, the three exports
//! that render and plan in one call and the dependency on mb-studio-render
//! (story E2-12). Built without it, the crate is the printers-only module:
//! the printer exports and the two status parsers that `parse_status_json`
//! replaces. Story E2-22 deletes the feature with the code behind it.
#![forbid(unsafe_code)]
#[cfg(feature = "studio")]
use mb_printer_core::raster::PackedMonoRaster;
use mb_printer_core::{capabilities, ipp, media, page, protocol};
#[cfg(feature = "studio")]
use mb_studio_render::v5::{Document, export, materialize, pdf_import, render, template};
#[cfg(feature = "studio")]
use std::collections::BTreeMap;
#[cfg(feature = "studio")]
use std::num::NonZeroU16;

#[cfg(target_arch = "wasm32")]
mod transport;

#[cfg(feature = "studio")]
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetApiError {
    pub code: &'static str,
    pub message: String,
    pub details: serde_json::Value,
}

#[cfg(feature = "studio")]
impl SheetApiError {
    fn request(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: serde_json::json!({}),
        }
    }

    fn sheet(error: mb_studio_render::v5::sheet::SheetError) -> Self {
        let details = match &error {
            mb_studio_render::v5::sheet::SheetError::LabelSizeMismatch {
                item,
                actual_width_um,
                actual_height_um,
                expected_width_um,
                expected_height_um,
            } => serde_json::json!({
                "item": item,
                "actualWidthUm": actual_width_um,
                "actualHeightUm": actual_height_um,
                "expectedWidthUm": expected_width_um,
                "expectedHeightUm": expected_height_um,
            }),
            mb_studio_render::v5::sheet::SheetError::SlotOutsidePaper { index } => {
                serde_json::json!({ "index": index })
            }
            mb_studio_render::v5::sheet::SheetError::OverlappingSlots { left, right } => {
                serde_json::json!({ "left": left, "right": right })
            }
            mb_studio_render::v5::sheet::SheetError::InvalidFirstSlot { first_slot } => {
                serde_json::json!({ "firstSlot": first_slot })
            }
            mb_studio_render::v5::sheet::SheetError::InvalidDocument { item, .. }
            | mb_studio_render::v5::sheet::SheetError::Render { item, .. } => {
                serde_json::json!({ "item": item })
            }
            mb_studio_render::v5::sheet::SheetError::OutputTooLarge { limit } => {
                serde_json::json!({ "limit": limit })
            }
            _ => serde_json::json!({}),
        };
        Self {
            code: error.code(),
            message: error.to_string(),
            details,
        }
    }
}

#[cfg(feature = "studio")]
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterializeApiError {
    pub version: u8,
    pub code: &'static str,
    pub message: String,
    pub details: serde_json::Value,
}

#[cfg(feature = "studio")]
impl MaterializeApiError {
    fn request(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            version: 1,
            code,
            message: message.into(),
            details: serde_json::json!({}),
        }
    }

    fn materialize(error: materialize::MaterializeError) -> Self {
        let details = match &error {
            materialize::MaterializeError::InvalidDocument { count } => {
                serde_json::json!({ "count": count })
            }
            materialize::MaterializeError::Template { element, .. } => {
                serde_json::json!({ "element": element })
            }
            materialize::MaterializeError::DuplicateZone { index }
            | materialize::MaterializeError::UnknownZone { index } => {
                serde_json::json!({ "index": index })
            }
            _ => serde_json::json!({}),
        };
        Self {
            version: 1,
            code: error.code(),
            message: error.to_string(),
            details,
        }
    }
}

#[cfg(feature = "studio")]
#[derive(Debug, serde::Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct MaterializeOptionsWire {
    locale: String,
    current_date: String,
}

#[cfg(feature = "studio")]
impl Default for MaterializeOptionsWire {
    fn default() -> Self {
        Self {
            locale: "en".into(),
            current_date: "1970-01-01".into(),
        }
    }
}

#[cfg(feature = "studio")]
#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ZoneBatchInputWire {
    record_count: u32,
    zone_ids: Vec<String>,
}

#[cfg(feature = "studio")]
#[derive(Debug, serde::Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct ZoneBatchOptionsWire {
    zone_ids: Vec<String>,
    locale: String,
    current_date: String,
}

#[cfg(feature = "studio")]
impl Default for ZoneBatchOptionsWire {
    fn default() -> Self {
        Self {
            zone_ids: Vec::new(),
            locale: "en".into(),
            current_date: "1970-01-01".into(),
        }
    }
}

#[cfg(feature = "studio")]
#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct SheetOptionsWire {
    first_slot: usize,
    dpi: u16,
}

#[cfg(feature = "studio")]
impl TryFrom<SheetOptionsWire> for mb_studio_render::v5::sheet::SheetOptions {
    type Error = SheetApiError;

    fn try_from(value: SheetOptionsWire) -> Result<Self, Self::Error> {
        let dpi = NonZeroU16::new(value.dpi).ok_or_else(|| {
            SheetApiError::request("sheet.invalid_dpi", "sheet DPI must be positive")
        })?;
        Ok(Self {
            first_slot: value.first_slot,
            dpi,
        })
    }
}

#[cfg(feature = "studio")]
fn enforce_wire(
    inputs: &[&str],
    limits: mb_printer_core::limits::WireLimits,
) -> Result<(), SheetApiError> {
    let total = inputs
        .iter()
        .try_fold(0usize, |total, input| total.checked_add(input.len()));
    if total.is_none_or(|total| total > limits.max_input_bytes) {
        Err(SheetApiError::request(
            "request.too_large",
            "sheet request exceeds the encoded input limit",
        ))
    } else {
        Ok(())
    }
}

#[cfg(feature = "studio")]
fn document_render_options(document: &Document) -> render::RenderOptions {
    render::options_for_document(document)
}

/// The document-side limits of the exports: parsing, validating, rendering
/// and exporting a document.
#[cfg(feature = "studio")]
fn processing_limits() -> mb_studio_render::v5::limits::ProcessingLimits {
    mb_studio_render::v5::limits::ProcessingLimits::default()
}

/// The largest JSON a printer-side export returns, as
/// `ProcessingLimits::max_output_bytes` caps a document-side one.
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

#[cfg(feature = "studio")]
fn parse_document(
    input: &str,
    limits: &mb_studio_render::v5::limits::ProcessingLimits,
) -> Result<Document, String> {
    enforce_json_wire(&[input])?;
    let document = Document::from_json(input).map_err(|error| error.to_string())?;
    document.validate_with_limits(limits).map_err(|errors| {
        errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ")
    })?;
    Ok(document)
}

#[cfg(feature = "studio")]
pub fn validate_document_json(input: &str) -> String {
    if let Err(error) = enforce_json_wire(&[input]) {
        return serialize_validation_errors(&[error]);
    }
    let limits = processing_limits();
    match Document::from_json(input) {
        Ok(d) => match d.validate_with_limits(&limits) {
            Ok(()) => "[]".into(),
            Err(e) => {
                serialize_validation_errors(&e.iter().map(ToString::to_string).collect::<Vec<_>>())
            }
        },
        Err(e) => serialize_validation_errors(&[e.to_string()]),
    }
}

#[cfg(feature = "studio")]
fn serialize_validation_errors(errors: &[String]) -> String {
    serde_json::to_string(errors)
        .unwrap_or_else(|_| "[\"validation error serialization failed\"]".into())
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
#[cfg(feature = "studio")]
pub fn evaluate_template_json(input: &str, fields_json: &str) -> Result<String, String> {
    enforce_json_wire(&[input, fields_json])?;
    let fields: BTreeMap<String, String> =
        serde_json::from_str(fields_json).map_err(|e| e.to_string())?;
    template::evaluate(input, &fields).map_err(|e| e.to_string())
}
#[cfg(feature = "studio")]
pub fn evaluate_template_context_json(
    input: &str,
    fields_json: &str,
    locale: &str,
    current_date: &str,
) -> Result<String, String> {
    enforce_json_wire(&[input, fields_json, locale, current_date])?;
    let fields: BTreeMap<String, String> =
        serde_json::from_str(fields_json).map_err(|e| e.to_string())?;
    template::evaluate_with_context(
        input,
        template::Context {
            fields: &fields,
            locale,
            current_date,
        },
    )
    .map_err(|e| e.to_string())
}

#[cfg(feature = "studio")]
pub fn materialize_record_json(
    document_json: &str,
    record_json: &str,
    options_json: &str,
) -> Result<String, MaterializeApiError> {
    enforce_materialize_wire(&[document_json, record_json, options_json])?;
    let document: Document = serde_json::from_str(document_json)
        .map_err(|error| MaterializeApiError::request("request.invalid_json", error.to_string()))?;
    let record: BTreeMap<String, String> = serde_json::from_str(record_json)
        .map_err(|error| MaterializeApiError::request("request.invalid_json", error.to_string()))?;
    let options: MaterializeOptionsWire = serde_json::from_str(options_json)
        .map_err(|error| MaterializeApiError::request("request.invalid_json", error.to_string()))?;
    let output = materialize::materialize_record(
        &document,
        &record,
        materialize::MaterializeOptions {
            locale: &options.locale,
            current_date: &options.current_date,
        },
    )
    .map_err(MaterializeApiError::materialize)?;
    serde_json::to_string(&output)
        .map_err(|error| MaterializeApiError::request("request.encode_failed", error.to_string()))
}

#[cfg(feature = "studio")]
pub fn plan_zone_batch_json(
    document_json: &str,
    input_json: &str,
) -> Result<String, MaterializeApiError> {
    enforce_materialize_wire(&[document_json, input_json])?;
    let document: Document = serde_json::from_str(document_json)
        .map_err(|error| MaterializeApiError::request("request.invalid_json", error.to_string()))?;
    let input: ZoneBatchInputWire = serde_json::from_str(input_json)
        .map_err(|error| MaterializeApiError::request("request.invalid_json", error.to_string()))?;
    if input.record_count > mb_printer_core::limits::WireLimits::default().max_request_documents {
        return Err(MaterializeApiError::request(
            "request.too_many_documents",
            "zone batch request contains too many records",
        ));
    }
    let output = materialize::plan_zone_batch(&document, input.record_count, &input.zone_ids)
        .map_err(MaterializeApiError::materialize)?;
    serde_json::to_string(&output)
        .map_err(|error| MaterializeApiError::request("request.encode_failed", error.to_string()))
}

#[cfg(feature = "studio")]
pub fn materialize_zone_batch_json(
    document_json: &str,
    records_json: &str,
    options_json: &str,
) -> Result<String, MaterializeApiError> {
    enforce_materialize_wire(&[document_json, records_json, options_json])?;
    let document: Document = serde_json::from_str(document_json)
        .map_err(|error| MaterializeApiError::request("request.invalid_json", error.to_string()))?;
    let records: Vec<BTreeMap<String, String>> = serde_json::from_str(records_json)
        .map_err(|error| MaterializeApiError::request("request.invalid_json", error.to_string()))?;
    let options: ZoneBatchOptionsWire = serde_json::from_str(options_json)
        .map_err(|error| MaterializeApiError::request("request.invalid_json", error.to_string()))?;
    if records.len() > mb_printer_core::limits::WireLimits::default().max_request_documents as usize
    {
        return Err(MaterializeApiError::request(
            "request.too_many_documents",
            "materialization request contains too many records",
        ));
    }
    let output = materialize::materialize_zone_batch(
        &document,
        &records,
        &options.zone_ids,
        materialize::MaterializeOptions {
            locale: &options.locale,
            current_date: &options.current_date,
        },
    )
    .map_err(MaterializeApiError::materialize)?;
    serde_json::to_string(&output)
        .map_err(|error| MaterializeApiError::request("request.encode_failed", error.to_string()))
}

#[cfg(feature = "studio")]
fn enforce_materialize_wire(inputs: &[&str]) -> Result<(), MaterializeApiError> {
    let limit = mb_printer_core::limits::WireLimits::default().max_input_bytes;
    let total = inputs
        .iter()
        .try_fold(0usize, |total, input| total.checked_add(input.len()));
    if total.is_none_or(|bytes| bytes > limit) {
        Err(MaterializeApiError::request(
            "request.too_large",
            "materialization request exceeds the encoded input limit",
        ))
    } else {
        Ok(())
    }
}
#[cfg(feature = "studio")]
pub fn extract_laposte_json(
    code: &str,
    page: u32,
    width_um: i64,
    height_um: i64,
    raster_width: u32,
    raster_height: u32,
    pixels: Vec<u8>,
) -> Result<String, String> {
    let limits = processing_limits();
    let pixel_count = u64::from(raster_width)
        .checked_mul(u64::from(raster_height))
        .ok_or_else(|| "raster dimensions exceed processing limit".to_owned())?;
    if pixel_count > limits.max_canvas_pixels
        || usize::try_from(pixel_count).ok() != Some(pixels.len())
    {
        return Err("raster dimensions exceed processing limit".into());
    }
    let stamps = mb_studio_render::v5::laposte::extract(
        &[mb_studio_render::v5::laposte::NormalizedPage {
            page,
            width_um,
            height_um,
            raster: mb_studio_render::v5::raster::GrayRaster {
                width: raster_width,
                height: raster_height,
                pixels,
            },
        }],
        code,
    )
    .map_err(|e| e.to_string())?;
    let values:Vec<_>=stamps.into_iter().map(|s|serde_json::json!({"page":s.page,"sourcePage":s.page,"slot":s.slot,"widthUm":s.width_um,"heightUm":s.height_um,"rasterWidth":s.raster.width,"rasterHeight":s.raster.height,"pixels":s.raster.pixels})).collect();
    bounded_json(&values, limits.max_output_bytes)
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
#[cfg(feature = "studio")]
pub fn render_packed(input: &str) -> Result<Vec<u8>, String> {
    let limits = processing_limits();
    let doc = parse_document(input, &limits)?;
    let output = render::render_with_limits(&doc, document_render_options(&doc), &limits)
        .map_err(|e| e.to_string())?
        .pack_msb()
        .map_err(|e| e.to_string())?;
    if output.len() > limits.max_output_bytes {
        Err("packed raster exceeds processing limit".into())
    } else {
        Ok(output)
    }
}
#[cfg(feature = "studio")]
pub fn render_png(input: &str) -> Result<Vec<u8>, String> {
    let limits = processing_limits();
    let doc = parse_document(input, &limits)?;
    let raster = render::render_with_limits(&doc, document_render_options(&doc), &limits)
        .map_err(|e| e.to_string())?;
    export::png_with_limits(&raster, doc.media.dpi, &limits).map_err(|e| e.to_string())
}
#[cfg(feature = "studio")]
pub fn measure_document_json(input: &str) -> Result<String, String> {
    let limits = processing_limits();
    let doc = parse_document(input, &limits)?;
    let measurement = render::measure_with_limits(&doc, &limits).map_err(|e| e.to_string())?;
    bounded_json(&measurement, limits.max_output_bytes)
}
#[cfg(feature = "studio")]
pub fn render_pdf(input: &str) -> Result<Vec<u8>, String> {
    let limits = processing_limits();
    let doc = parse_document(input, &limits)?;
    let raster = render::render_with_limits(&doc, document_render_options(&doc), &limits)
        .map_err(|e| e.to_string())?;
    export::pdf_physical_with_limits(&raster, doc.media.width, doc.media.height, &limits)
        .map_err(|e| e.to_string())
}
#[cfg(feature = "studio")]
pub fn render_batch_pdf(input: &str) -> Result<Vec<u8>, String> {
    enforce_json_wire(&[input])?;
    let limits = processing_limits();
    let documents: Vec<Document> = serde_json::from_str(input).map_err(|e| e.to_string())?;
    if documents.is_empty()
        || documents.len() > usize::try_from(limits.max_pages).unwrap_or(usize::MAX)
        || documents.len()
            > usize::try_from(mb_printer_core::limits::WireLimits::default().max_request_documents)
                .unwrap_or(usize::MAX)
    {
        return Err("batch document count exceeds processing limit".into());
    }
    let mut rasters = Vec::with_capacity(documents.len());
    let mut total_pixels = 0u64;
    for document in &documents {
        document.validate_with_limits(&limits).map_err(|errors| {
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ")
        })?;
        let raster =
            render::render_with_limits(document, document_render_options(document), &limits)
                .map_err(|e| e.to_string())?;
        total_pixels = total_pixels
            .checked_add(u64::from(raster.width) * u64::from(raster.height))
            .ok_or_else(|| "batch pixels exceed processing limit".to_owned())?;
        if total_pixels > limits.max_total_pixels {
            return Err("batch pixels exceed processing limit".into());
        }
        rasters.push(raster);
    }
    let pages = rasters
        .iter()
        .zip(&documents)
        .map(|(raster, document)| export::PdfPage {
            raster,
            width_um: document.media.width,
            height_um: document.media.height,
        })
        .collect::<Vec<_>>();
    export::pdf_pages_physical_with_limits(&pages, &limits).map_err(|e| e.to_string())
}

#[cfg(feature = "studio")]
pub fn plan_sheet_json(
    plan_input_json: &str,
    layout_json: &str,
    options_json: &str,
) -> Result<String, SheetApiError> {
    let wire_limits = mb_printer_core::limits::WireLimits::default();
    enforce_wire(&[plan_input_json, layout_json, options_json], wire_limits)?;
    let input: mb_studio_render::v5::sheet::SheetPlanInput = serde_json::from_str(plan_input_json)
        .map_err(|error| SheetApiError::request("request.invalid_json", error.to_string()))?;
    if input.item_count > wire_limits.max_request_documents {
        return Err(SheetApiError::request(
            "request.too_many_documents",
            "sheet request contains too many items",
        ));
    }
    let definition: mb_studio_render::v5::sheet::SheetDefinition =
        serde_json::from_str(layout_json)
            .map_err(|error| SheetApiError::request("request.invalid_json", error.to_string()))?;
    let options: SheetOptionsWire = serde_json::from_str(options_json)
        .map_err(|error| SheetApiError::request("request.invalid_json", error.to_string()))?;
    let plan = mb_studio_render::v5::sheet::plan(
        input,
        &definition,
        options.try_into()?,
        &mb_studio_render::v5::limits::ProcessingLimits::default(),
    )
    .map_err(SheetApiError::sheet)?;
    serde_json::to_string(&plan)
        .map_err(|error| SheetApiError::request("internal.serialization", error.to_string()))
}

#[cfg(feature = "studio")]
pub fn build_sheet_pdf_json(
    documents_json: &str,
    layout_json: &str,
    options_json: &str,
) -> Result<Vec<u8>, SheetApiError> {
    let wire_limits = mb_printer_core::limits::WireLimits::default();
    enforce_wire(&[documents_json, layout_json, options_json], wire_limits)?;
    let documents: Vec<Document> = serde_json::from_str(documents_json)
        .map_err(|error| SheetApiError::request("request.invalid_json", error.to_string()))?;
    if documents.len()
        > usize::try_from(wire_limits.max_request_documents).map_err(|_| {
            SheetApiError::request("request.too_many_documents", "invalid document limit")
        })?
    {
        return Err(SheetApiError::request(
            "request.too_many_documents",
            "sheet request contains too many documents",
        ));
    }
    let definition: mb_studio_render::v5::sheet::SheetDefinition =
        serde_json::from_str(layout_json)
            .map_err(|error| SheetApiError::request("request.invalid_json", error.to_string()))?;
    let options: SheetOptionsWire = serde_json::from_str(options_json)
        .map_err(|error| SheetApiError::request("request.invalid_json", error.to_string()))?;
    mb_studio_render::v5::sheet::pdf(
        &documents,
        &definition,
        options.try_into()?,
        &mb_studio_render::v5::limits::ProcessingLimits::default(),
    )
    .map_err(SheetApiError::sheet)
}
#[cfg(feature = "studio")]
pub fn normalize_pdf_json(
    bytes: Vec<u8>,
    dpi: u16,
    first_page_only: bool,
) -> Result<String, String> {
    if bytes.len() > mb_printer_core::limits::WireLimits::default().max_input_bytes {
        return Err("PDF input exceeds encoded input limit".into());
    }
    let mut limits = processing_limits();
    let json_pixels = u64::try_from(limits.max_output_bytes / 4).unwrap_or(u64::MAX);
    limits.max_canvas_pixels = limits.max_canvas_pixels.min(json_pixels);
    limits.max_total_pixels = limits.max_total_pixels.min(json_pixels);
    let pages = pdf_import::normalize_with_limits(bytes, dpi, first_page_only, &limits)
        .map_err(|e| e.to_string())?;
    let values: Vec<_> = pages
        .into_iter()
        .map(|page| {
            serde_json::json!({
                "page":page.page,"sourcePage":page.page,"widthUm":page.width_um,"heightUm":page.height_um,
                "rasterWidth":page.raster.width,"rasterHeight":page.raster.height,
                "pixels":page.raster.pixels
            })
        })
        .collect();
    bounded_json(&values, limits.max_output_bytes)
}
#[cfg(feature = "studio")]
pub fn extract_laposte_pdf_json(code: &str, bytes: Vec<u8>, dpi: u16) -> Result<String, String> {
    if bytes.len() > mb_printer_core::limits::WireLimits::default().max_input_bytes {
        return Err("PDF input exceeds encoded input limit".into());
    }
    let mut limits = processing_limits();
    let json_pixels = u64::try_from(limits.max_output_bytes / 4).unwrap_or(u64::MAX);
    limits.max_canvas_pixels = limits.max_canvas_pixels.min(json_pixels);
    limits.max_total_pixels = limits.max_total_pixels.min(json_pixels);
    let pages =
        pdf_import::normalize_with_limits(bytes, dpi, false, &limits).map_err(|e| e.to_string())?;
    let stamps = mb_studio_render::v5::laposte::extract(&pages, code).map_err(|e| e.to_string())?;
    let values:Vec<_>=stamps.into_iter().map(|s|serde_json::json!({"page":s.page,"sourcePage":s.page,"slot":s.slot,"widthUm":s.width_um,"heightUm":s.height_um,"rasterWidth":s.raster.width,"rasterHeight":s.raster.height,"pixels":s.raster.pixels})).collect();
    bounded_json(&values, limits.max_output_bytes)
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
pub fn parse_phomemo_status_json(frames_json: &str) -> Result<String, String> {
    enforce_json_wire(&[frames_json])?;
    let frames: Vec<Vec<u8>> = serde_json::from_str(frames_json).map_err(|e| e.to_string())?;
    serde_json::to_string(&phomemo_status(&frames)?).map_err(|e| e.to_string())
}
/// Decodes the 32-byte reply a Brother printer returns to `ESC i S`.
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
#[cfg(feature = "studio")]
pub fn render_protocol_plan(input: &str, model: &str) -> Result<String, String> {
    render_protocol_plan_with_options(input, model, "{}")
}
#[cfg(feature = "studio")]
pub fn render_protocol_plan_with_options(
    input: &str,
    model: &str,
    options_json: &str,
) -> Result<String, String> {
    enforce_json_wire(&[input, options_json])?;
    let limits = processing_limits();
    let doc = parse_document(input, &limits)?;
    let printer = capabilities::by_id(model).ok_or_else(|| format!("unknown model: {model}"))?;
    let page = render_page(&doc, &limits)?;
    let job = job_options(options_json, false)?;
    plan_pages_json(&printer, &[page], &job)
}

#[cfg(feature = "studio")]
pub fn render_protocol_batch_plan_with_options(
    input: &str,
    model: &str,
    options_json: &str,
) -> Result<String, String> {
    enforce_json_wire(&[input, options_json])?;
    let limits = processing_limits();
    let documents: Vec<Document> = serde_json::from_str(input).map_err(|e| e.to_string())?;
    // Counted before any render, as `page::plan_pages` counts the pages.
    if documents.is_empty() || documents.len() > plan_limits().max_batch_pages {
        return Err(page::PageError::BatchPageCount.to_string());
    }
    let printer = capabilities::by_id(model).ok_or_else(|| format!("unknown model: {model}"))?;
    // Refused before any render, as `page::plan_pages` refuses it, so that
    // a batch to another printer does not render its documents first.
    if printer.protocol != capabilities::Protocol::Brother {
        return Err(page::PageError::BatchUnsupported.to_string());
    }
    let job = job_options(options_json, true)?;
    let pages = documents
        .iter()
        .map(|document| render_page(document, &limits))
        .collect::<Result<Vec<_>, _>>()?;
    plan_pages_json(&printer, &pages, &job)
}

/// Renders a v5 document to the page its thermal print plans from: the
/// render dithered with the document's own setting, packed eight dots to a
/// byte, most significant bit first, with the document's dpi and media.
///
/// It is the first half of `render_protocol_plan_with_options`, which
/// [`plan_json`] completes: the same document checks and errors, the same
/// page.
///
/// # Errors
///
/// The text of the first fault: the encoded input limit, the JSON, the
/// document's validation or the render.
#[cfg(feature = "studio")]
pub fn render_mono_page(input: &str) -> Result<page::Page, String> {
    let limits = processing_limits();
    let document = parse_document(input, &limits)?;
    render_page(&document, &limits)
}

/// Plans pages that each carry their dpi and media for a printer model, as
/// plan JSON: the second half of `render_protocol_plan_with_options`, and of
/// `render_protocol_batch_plan_with_options` when the options say
/// `"batch": true`.
///
/// `options_json` is the options JSON of the print exports plus `batch`, as
/// `page::JobOptions::from_json` reads it. The plan and the error texts are
/// the print exports' for the same pages and options.
///
/// # Errors
///
/// The text of the first fault: the encoded input limit, an unknown model,
/// the options JSON, then the planning (`page::plan_pages`), with the texts
/// the print exports give.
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
/// the editor builds its status from those exports: `protocol`, then the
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

/// The page the print exports plan from: the document rendered and dithered
/// with its own setting, packed, with its dpi and its media.
#[cfg(feature = "studio")]
fn render_page(
    document: &Document,
    limits: &mb_studio_render::v5::limits::ProcessingLimits,
) -> Result<page::Page, String> {
    let raster = render::render_with_limits(document, document_render_options(document), limits)
        .map_err(|e| e.to_string())?;
    // The render is a valid one-bit raster within the document limits, so
    // packing it cannot fail; the head fitting refused an invalid one with
    // this text. The packed rows cross from the renderer's raster types to
    // the printer side's.
    let raster = raster
        .pack_msb()
        .ok()
        .and_then(|bytes| {
            PackedMonoRaster::try_new(raster.width, raster.height, bytes, u64::MAX).ok()
        })
        .ok_or_else(|| print_path_error(page::PageError::InvalidPage))?;
    Ok(page::Page {
        raster,
        dpi: document.media.dpi,
        media: page::MediaSpec {
            width_um: document.media.width,
            height_um: document.media.height,
            continuous: document.media.continuous,
        },
    })
}

/// Renders a v5 document and fits it to `printer`'s head: the raster its
/// thermal print plans from, after the Brother media fit, the rotation and
/// the head placement. It is the page of the print exports, rendered and
/// packed with the document's own setting and the document limits, then
/// `page::fit_to_head` with the document's media and the printer-side
/// limits: the composition `render::render_for_printer` made inside the
/// renderer until the document code left mb-printer-core (story E2-11).
///
/// # Errors
///
/// The text of the first fault: the document's validation or the render,
/// then the head fitting, with the texts of the print exports.
#[cfg(feature = "studio")]
pub fn render_head_raster(
    document: &Document,
    printer: &capabilities::PrinterDefinition,
) -> Result<protocol::Raster, String> {
    head_raster(&render_page(document, &processing_limits())?, printer)
}

/// Fits a page to `printer`'s head as its plan does: `page::fit_to_head`
/// with the page's media and the printer-side limits, the Brother media
/// fit, the rotation and the head placement. The printer side's records of
/// page to plan (`fixtures/protocol/page-plans.json`) keep its result.
///
/// # Errors
///
/// The head fitting's, with the texts of the print exports.
pub fn head_raster(
    page: &page::Page,
    printer: &capabilities::PrinterDefinition,
) -> Result<protocol::Raster, String> {
    page::fit_to_head(&page.raster.unpack(), printer, &page.media, &plan_limits())
        .map_err(print_path_error)
}

/// The options JSON of a print export, planned as one page or as a batch
/// whatever its `batch` says.
#[cfg(feature = "studio")]
fn job_options(options_json: &str, batch: bool) -> Result<page::JobOptions, String> {
    let mut job = page::JobOptions::from_json(options_json).map_err(|e| e.to_string())?;
    job.batch = batch;
    Ok(job)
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

/// The text of a page error on the print path: the head fitting's as
/// `render::render_for_printer` gave it (`RenderError::TooLarge` and
/// `RenderError::Resource`), the others as they are.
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

    #[cfg(feature = "studio")]
    #[test]
    fn printer_output_cap_matches_the_document_one() {
        assert_eq!(PLAN_OUTPUT_BYTES, processing_limits().max_output_bytes);
    }

    /// The printer limits are the defaults with the plan's owned bytes capped
    /// at a quarter of the document output cap, which the printer output cap
    /// equals, as the exports had them when one `ProcessingLimits` held both
    /// sides.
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

#[cfg(all(test, feature = "studio"))]
mod render_option_tests {
    use super::*;

    #[test]
    fn reads_non_destructive_dither_profile_from_document_extension() {
        let input = r#"{"version":4,"name":"dither","media":{"width":1000,"height":1000,"unit":"micrometre","dpi":203,"orientation":"portrait","printableBounds":{"x":0,"y":0,"width":1000,"height":1000},"shape":"rectangle"},"coordinateSystem":{"unit":"micrometre","origin":"top-left","rounding":"half-away-from-zero"},"elements":[],"resources":[],"fields":[],"extensions":{"makersbrain.render:dither":{"algorithm":"atkinson","threshold":140}}}"#;
        let document = Document::from_json(input).unwrap();
        assert_eq!(
            document_render_options(&document).dither,
            mb_studio_render::v5::raster::Dither::Atkinson
        );
    }
}
