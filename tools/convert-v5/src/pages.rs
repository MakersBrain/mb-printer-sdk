// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rows M1 to M10, M13 to M15 and M19 of Appendix C: one page from `media`,
//! the elements in paint order, groups, geometry and the shape, barcode and
//! QR code fields. Story E1-14.
//!
//! Not converted yet: [`map`] leaves the document as it is, and
//! [`UNMAPPED`](crate::UNMAPPED) says so until E1-14 lands.

use mb_studio_render::model::StudioDocument;

use crate::read::Source;
use crate::report::Report;

/// Maps this area of `source` into `document`, reporting to `report`.
pub(crate) fn map(_source: &Source<'_>, _document: &mut StudioDocument, _report: &mut Report) {}
