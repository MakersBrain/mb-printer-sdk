// SPDX-License-Identifier: AGPL-3.0-or-later
//! Explicit resource limits for untrusted host input and bounded processing.

/// Limits enforced by a host before it parses an encoded request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WireLimits {
    pub max_input_bytes: usize,
    pub max_request_documents: u32,
}

impl Default for WireLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 16 * 1024 * 1024,
            max_request_documents: 1_000,
        }
    }
}

/// Limits enforced by typed core operations after deserialization.
///
/// It mixes the document limits with the printer limits, which
/// [`PlanLimits`] holds on its own; [`ProcessingLimits::plan_limits`] gives
/// the printer part of a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessingLimits {
    pub max_elements: usize,
    pub max_resources: usize,
    pub max_resource_bytes: usize,
    pub max_decoded_resource_bytes: usize,
    pub max_resource_pixels: u64,
    pub max_canvas_pixels: u64,
    pub max_total_pixels: u64,
    pub max_pages: u32,
    pub max_copies: u16,
    pub max_plan_actions: usize,
    pub max_plan_bytes: usize,
    pub max_output_bytes: usize,
    pub max_sheet_slots: usize,
    pub max_sheet_items: u32,
}

impl Default for ProcessingLimits {
    fn default() -> Self {
        Self {
            max_elements: 10_000,
            max_resources: 1_000,
            max_resource_bytes: 8 * 1024 * 1024,
            max_decoded_resource_bytes: 8 * 1024 * 1024,
            max_resource_pixels: 25_000_000,
            max_canvas_pixels: 100_000_000,
            max_total_pixels: 400_000_000,
            max_pages: 100,
            max_copies: 1_000,
            max_plan_actions: 100_000,
            max_plan_bytes: 128 * 1024 * 1024,
            max_output_bytes: 128 * 1024 * 1024,
            max_sheet_slots: 1_000,
            max_sheet_items: 10_000,
        }
    }
}

impl ProcessingLimits {
    /// The printer limits of these limits, field by field, as the plan, the
    /// head fitting and the status parsers read them today. No processing
    /// limit holds the pages of a batch, which keeps its default.
    ///
    /// It keeps `protocol::plan_with_limits` and
    /// `protocol::plan_batch_with_limits` working until the document code
    /// moves out of this crate.
    pub fn plan_limits(&self) -> PlanLimits {
        PlanLimits {
            max_copies: self.max_copies,
            max_plan_actions: self.max_plan_actions,
            max_plan_bytes: self.max_plan_bytes,
            max_page_pixels: self.max_canvas_pixels,
            max_total_pixels: self.max_total_pixels,
            max_status_frames: self.max_plan_actions,
            max_status_bytes: self.max_resource_bytes,
            max_batch_pages: PlanLimits::default().max_batch_pages,
        }
    }
}

/// Limits enforced by the printer side: planning a job, fitting a page to the
/// print head and parsing the status a printer returns. None of them reads a
/// document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanLimits {
    /// Copies in one job.
    pub max_copies: u16,
    /// Actions in one plan, copies expanded.
    pub max_plan_actions: usize,
    /// Bytes the actions of one plan own, copies expanded.
    pub max_plan_bytes: usize,
    /// Pixels of one page fitted to the print head.
    pub max_page_pixels: u64,
    /// Pixels of the pages fitted to the print head in one call. Today the
    /// head fitting checks each page against this and `max_page_pixels`.
    pub max_total_pixels: u64,
    /// Frames one status reply may hold.
    pub max_status_frames: usize,
    /// Bytes one status reply may hold, all frames together.
    pub max_status_bytes: usize,
    /// Pages in one batch job. It is the 1,000 documents
    /// ([`WireLimits::max_request_documents`]) the batch print export took
    /// before it planned from pages.
    pub max_batch_pages: usize,
}

impl Default for PlanLimits {
    fn default() -> Self {
        Self {
            max_copies: 1_000,
            max_plan_actions: 100_000,
            max_plan_bytes: 128 * 1024 * 1024,
            max_page_pixels: 100_000_000,
            max_total_pixels: 400_000_000,
            max_status_frames: 100_000,
            max_status_bytes: 8 * 1024 * 1024,
            max_batch_pages: 1_000,
        }
    }
}
