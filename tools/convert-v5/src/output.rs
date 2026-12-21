// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rows O1 to O6 and D1 to D4 of Appendix C: the thermal output profile and
//! the document's data. Story E1-17.
//!
//! Not converted yet: [`map`] leaves the document as it is, and
//! [`UNMAPPED`](crate::UNMAPPED) says so until E1-17 lands.

use mb_studio_render::model::StudioDocument;

use crate::read::Source;
use crate::report::Report;

/// Maps this area of `source` into `document`, reporting to `report`.
pub(crate) fn map(_source: &Source<'_>, _document: &mut StudioDocument, _report: &mut Report) {}
