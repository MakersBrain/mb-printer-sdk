// SPDX-License-Identifier: AGPL-3.0-or-later
//! The errors of the exports: the safe wire error of section 8.2 of the
//! architecture review plan (story E2-37).
//!
//! Every export rejects with a plain object of `version` 1, a dotted
//! lower-case `code`, the code's fixed English `message` and, where it
//! helps, `details` of indices and a JSON pointer: never a value from the
//! request, such as a model name, an options field or a printer frame.
//! `fixtures/printer-errors.json` holds every code with its message and a
//! request that triggers it; `tests/printer_errors.rs` runs it natively and
//! `wasm-node-equivalence.cjs` in Node.
//!
//! Each error also keeps the text the exports threw before story E2-37
//! ([`PrinterError::text`]), which the plan and status records of story
//! E2-02 and E2-09 hold. That text can hold request data, so it never
//! crosses the WebAssembly boundary.
use serde::Serialize;
use std::fmt;

/// Every code the exports reject with. [`ErrorCode::ALL`] lists them in the
/// order of `fixtures/printer-errors.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorCode {
    /// `request.too_large`: a JSON argument, or the status frames together,
    /// over the encoded input limit.
    RequestTooLarge,
    /// `request.invalid_json`: a JSON argument that does not parse, or not
    /// as the export reads it.
    RequestInvalidJson,
    /// `request.invalid_argument`: an argument of the wrong type, such as
    /// pages or frames that are not an array, or IPP limits below the
    /// header.
    RequestInvalidArgument,
    /// `printer.unknown_model`: a model id the catalogue does not hold.
    PrinterUnknownModel,
    /// `printer.status_unsupported`: a printer without a status request.
    PrinterStatusUnsupported,
    /// `page.invalid`: a page that is not a packed mono page of its width,
    /// height, dpi and media, or a raster that does not match its size.
    PageInvalid,
    /// `prepare.invalid_page`: a page of `prepare` that is not a colour,
    /// grey or packed mono page of its width, height, dpi and media, or
    /// whose regions are not regions of the page.
    PrepareInvalidPage,
    /// `prepare.pages_too_large`: more pages, or more pixel bytes together,
    /// than one `prepare` call takes.
    PreparePagesTooLarge,
    /// `plan.page_too_large`: a page too large for the printer's head or
    /// for the processing limits.
    PlanPageTooLarge,
    /// `plan.pages_too_large`: the pages of one call over the total pixels
    /// of `PlanLimits::max_total_pixels`.
    PlanPagesTooLarge,
    /// `plan.media_dependent_head`: a printer whose head width depends on
    /// the media loaded.
    PlanMediaDependentHead,
    /// `plan.single_page_count`: a job that is not a batch with no page or
    /// more than one.
    PlanSinglePageCount,
    /// `plan.batch_page_count`: a batch with no page or more than one job
    /// takes.
    PlanBatchPageCount,
    /// `plan.batch_unsupported`: a batch for a printer without native
    /// batches of variable rasters.
    PlanBatchUnsupported,
    /// `plan.batch_mixed`: a batch whose pages differ in media width, dpi
    /// or media mode.
    PlanBatchMixed,
    /// `plan.batch_label_count`: a batch of more labels, copies included,
    /// than the cut counter counts.
    PlanBatchLabelCount,
    /// `plan.continuous_unsupported`: a continuous page for a printer
    /// without qualified continuous media.
    PlanContinuousUnsupported,
    /// `plan.continuous_length`: a continuous page shorter or longer than
    /// the printer feeds.
    PlanContinuousLength,
    /// `plan.continuous_options`: continuous options for a page that is not
    /// on continuous media.
    PlanContinuousOptions,
    /// `plan.extra_feed_range`: an extra feed outside the printer's range.
    PlanExtraFeedRange,
    /// `plan.copy_count_range`: more copies than the cut counter counts.
    PlanCopyCountRange,
    /// `plan.out_of_range`: a protocol value or a media size outside the
    /// protocol's range.
    PlanOutOfRange,
    /// `plan.unsupported`: an operation the protocol does not support, or a
    /// cut mode or chained copies the printer's continuous media do not
    /// support.
    PlanUnsupported,
    /// `plan.too_large`: a plan over the protocol's processing limits or
    /// the output cap.
    PlanTooLarge,
    /// `status.too_large`: more status frames or bytes than the status
    /// limits of `PlanLimits`.
    StatusTooLarge,
    /// `status.invalid_reply`: a status reply the parser cannot read.
    StatusInvalidReply,
    /// `ipp.invalid`: an IPP message that cannot be decoded or encoded.
    IppInvalid,
    /// `ipp.too_large`: an IPP message over its limits.
    IppTooLarge,
    /// `execute.invalid_plan`: plan JSON that `executePlan` cannot read.
    ExecuteInvalidPlan,
    /// `execute.invalid_timing`: a timing override that is not valid.
    ExecuteInvalidTiming,
    /// `execute.invalid_transport`: a transport with invalid payload
    /// limits.
    ExecuteInvalidTransport,
}

impl ErrorCode {
    /// Every code, in the order of `fixtures/printer-errors.json`.
    pub const ALL: [Self; 31] = [
        Self::RequestTooLarge,
        Self::RequestInvalidJson,
        Self::RequestInvalidArgument,
        Self::PrinterUnknownModel,
        Self::PrinterStatusUnsupported,
        Self::PageInvalid,
        Self::PrepareInvalidPage,
        Self::PreparePagesTooLarge,
        Self::PlanPageTooLarge,
        Self::PlanPagesTooLarge,
        Self::PlanMediaDependentHead,
        Self::PlanSinglePageCount,
        Self::PlanBatchPageCount,
        Self::PlanBatchUnsupported,
        Self::PlanBatchMixed,
        Self::PlanBatchLabelCount,
        Self::PlanContinuousUnsupported,
        Self::PlanContinuousLength,
        Self::PlanContinuousOptions,
        Self::PlanExtraFeedRange,
        Self::PlanCopyCountRange,
        Self::PlanOutOfRange,
        Self::PlanUnsupported,
        Self::PlanTooLarge,
        Self::StatusTooLarge,
        Self::StatusInvalidReply,
        Self::IppInvalid,
        Self::IppTooLarge,
        Self::ExecuteInvalidPlan,
        Self::ExecuteInvalidTiming,
        Self::ExecuteInvalidTransport,
    ];

    /// The dotted lower-case code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RequestTooLarge => "request.too_large",
            Self::RequestInvalidJson => "request.invalid_json",
            Self::RequestInvalidArgument => "request.invalid_argument",
            Self::PrinterUnknownModel => "printer.unknown_model",
            Self::PrinterStatusUnsupported => "printer.status_unsupported",
            Self::PageInvalid => "page.invalid",
            Self::PrepareInvalidPage => "prepare.invalid_page",
            Self::PreparePagesTooLarge => "prepare.pages_too_large",
            Self::PlanPageTooLarge => "plan.page_too_large",
            Self::PlanPagesTooLarge => "plan.pages_too_large",
            Self::PlanMediaDependentHead => "plan.media_dependent_head",
            Self::PlanSinglePageCount => "plan.single_page_count",
            Self::PlanBatchPageCount => "plan.batch_page_count",
            Self::PlanBatchUnsupported => "plan.batch_unsupported",
            Self::PlanBatchMixed => "plan.batch_mixed",
            Self::PlanBatchLabelCount => "plan.batch_label_count",
            Self::PlanContinuousUnsupported => "plan.continuous_unsupported",
            Self::PlanContinuousLength => "plan.continuous_length",
            Self::PlanContinuousOptions => "plan.continuous_options",
            Self::PlanExtraFeedRange => "plan.extra_feed_range",
            Self::PlanCopyCountRange => "plan.copy_count_range",
            Self::PlanOutOfRange => "plan.out_of_range",
            Self::PlanUnsupported => "plan.unsupported",
            Self::PlanTooLarge => "plan.too_large",
            Self::StatusTooLarge => "status.too_large",
            Self::StatusInvalidReply => "status.invalid_reply",
            Self::IppInvalid => "ipp.invalid",
            Self::IppTooLarge => "ipp.too_large",
            Self::ExecuteInvalidPlan => "execute.invalid_plan",
            Self::ExecuteInvalidTiming => "execute.invalid_timing",
            Self::ExecuteInvalidTransport => "execute.invalid_transport",
        }
    }

    /// The code's fixed English message: one plain sentence, the same for
    /// every error of the code.
    pub const fn message(self) -> &'static str {
        match self {
            Self::RequestTooLarge => "The request is larger than the printer module accepts.",
            Self::RequestInvalidJson => {
                "The request is not JSON of the form the printer module reads."
            }
            Self::RequestInvalidArgument => {
                "An argument of the call is not one the printer module accepts."
            }
            Self::PrinterUnknownModel => "The printer model is not one the printer module knows.",
            Self::PrinterStatusUnsupported => "This printer cannot report its status.",
            Self::PageInvalid => {
                "A page is not a packed one-bit page of its size, resolution and media."
            }
            Self::PrepareInvalidPage => {
                "A page is not a colour, grey or one-bit page of its size, resolution and media."
            }
            Self::PreparePagesTooLarge => {
                "There are more pages or pixels than the printer module prepares in one call."
            }
            Self::PlanPageTooLarge => "The label is too large for the printer.",
            Self::PlanPagesTooLarge => {
                "The pages hold more dots than the printer module plans in one call."
            }
            Self::PlanMediaDependentHead => {
                "The printer's print width depends on the media loaded, so the label cannot be fitted to it."
            }
            Self::PlanSinglePageCount => "A job that is not a batch prints exactly one page.",
            Self::PlanBatchPageCount => "A batch has no page or more pages than one job takes.",
            Self::PlanBatchUnsupported => {
                "This printer cannot print a batch of different labels as one job."
            }
            Self::PlanBatchMixed => {
                "The labels of a batch must share the roll width, resolution and media type."
            }
            Self::PlanBatchLabelCount => {
                "A batch has more labels, copies included, than the printer's cutter counts."
            }
            Self::PlanContinuousUnsupported => "This printer does not print on continuous rolls.",
            Self::PlanContinuousLength => {
                "The label is shorter or longer than the printer feeds on a continuous roll."
            }
            Self::PlanContinuousOptions => {
                "Continuous print options need a label on a continuous roll."
            }
            Self::PlanExtraFeedRange => "The extra feed is outside the printer's range.",
            Self::PlanCopyCountRange => "There are more copies than the printer's cutter counts.",
            Self::PlanOutOfRange => {
                "A print setting or the label size is outside the printer's range."
            }
            Self::PlanUnsupported => "The printer does not support this print setting.",
            Self::PlanTooLarge => "The print job is larger than the printer module plans.",
            Self::StatusTooLarge => {
                "The printer's status reply is larger than the printer module reads."
            }
            Self::StatusInvalidReply => {
                "The printer's status reply is not one the printer module reads."
            }
            Self::IppInvalid => "The IPP message is not valid.",
            Self::IppTooLarge => "The IPP message exceeds its size limits.",
            Self::ExecuteInvalidPlan => "The plan is not one the printer module executes.",
            Self::ExecuteInvalidTiming => "The timing override is not valid.",
            Self::ExecuteInvalidTransport => {
                "The printer connection is missing or reports invalid payload limits."
            }
        }
    }
}

/// Where an error is: indices and a JSON pointer of property names, never a
/// value from the request. Every field is optional.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ErrorDetails {
    /// Index of the item in the request, such as a status frame, or of the
    /// region of a page of `prepare`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<u32>,
    /// Index of the page in the request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// Index of the action in a protocol plan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<u32>,
    /// A JSON pointer of property names within the item or page, such as
    /// `/media/widthUm`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<&'static str>,
}

impl ErrorDetails {
    /// Whether no field is set, so that the wire error leaves `details` out.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// An error of an export: its code, its details and the text the exports
/// threw before story E2-37.
///
/// `Display` writes the code's fixed message, never the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrinterError {
    code: ErrorCode,
    details: ErrorDetails,
    text: String,
}

/// The wire error of section 8.2, as the bindings build it and
/// `fixtures/printer-errors.json` records it.
#[derive(Serialize)]
struct WireError {
    version: u8,
    code: &'static str,
    message: &'static str,
    #[serde(skip_serializing_if = "ErrorDetails::is_empty")]
    details: ErrorDetails,
}

impl PrinterError {
    /// An error of `code` without details, which stands for `text`.
    pub fn new(code: ErrorCode, text: impl Into<String>) -> Self {
        Self {
            code,
            details: ErrorDetails::default(),
            text: text.into(),
        }
    }

    /// The same error with `details`.
    pub fn with_details(mut self, details: ErrorDetails) -> Self {
        self.details = details;
        self
    }

    /// The error's code.
    pub fn code(&self) -> ErrorCode {
        self.code
    }

    /// The code's fixed message.
    pub fn message(&self) -> &'static str {
        self.code.message()
    }

    /// Where the error is.
    pub fn details(&self) -> &ErrorDetails {
        &self.details
    }

    /// The text the export threw for this error before story E2-37, which
    /// the plan records hold. It can hold request data, such as a model
    /// name or an options field, so the bindings never send it.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The wire error as JSON: `version`, `code`, `message` and `details`
    /// when there are any.
    pub fn wire_json(&self) -> String {
        let wire = WireError {
            version: 1,
            code: self.code.as_str(),
            message: self.code.message(),
            details: self.details,
        };
        // A struct of numbers and fixed strings always serialises.
        serde_json::to_string(&wire).unwrap_or_default()
    }
}

impl fmt::Display for PrinterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message())
    }
}

impl std::error::Error for PrinterError {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every code is listed once, is dotted lower case and fits the guard of
    /// mb-studio's `isEngineError`, and its message is one sentence.
    #[test]
    fn codes_are_unique_dotted_and_bounded() {
        let mut seen = std::collections::BTreeSet::new();
        for code in ErrorCode::ALL {
            let text = code.as_str();
            assert!(seen.insert(text), "{text} listed twice");
            assert!(text.len() <= 64, "{text}");
            let (area, name) = text.split_once('.').unwrap();
            assert!(
                !area.is_empty() && !name.is_empty() && !name.contains('.'),
                "{text}"
            );
            assert!(
                text.bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte == b'.' || byte == b'_'),
                "{text}"
            );
            let message = code.message();
            assert!(message.len() <= 1_024, "{text}");
            assert!(message.ends_with('.'), "{text}");
            assert!(
                message.starts_with(|c: char| c.is_ascii_uppercase()),
                "{text}"
            );
        }
    }

    #[test]
    fn the_wire_error_leaves_out_empty_details() {
        let error = PrinterError::new(ErrorCode::PrinterUnknownModel, "unknown model: x");
        assert_eq!(
            error.wire_json(),
            r#"{"version":1,"code":"printer.unknown_model","message":"The printer model is not one the printer module knows."}"#
        );
        assert_eq!(error.to_string(), error.message());
        let error = PrinterError::new(
            ErrorCode::PageInvalid,
            "page 2: pixels must be a Uint8Array",
        )
        .with_details(ErrorDetails {
            page: Some(2),
            field: Some("/pixels"),
            ..ErrorDetails::default()
        });
        assert_eq!(
            error.wire_json(),
            r#"{"version":1,"code":"page.invalid","message":"A page is not a packed one-bit page of its size, resolution and media.","details":{"page":2,"field":"/pixels"}}"#
        );
    }
}
