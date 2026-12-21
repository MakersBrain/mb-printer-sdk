// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rows T1 to T9 of Appendix C: text frames, stories, fonts and the bitmap
//! face. Story E1-16.
//!
//! Not converted yet: [`map`] leaves the document as it is, and
//! [`UNMAPPED`](crate::UNMAPPED) says so until E1-16 lands.

use mb_studio_render::model::StudioDocument;

use crate::read::Source;
use crate::report::Report;

/// Maps this area of `source` into `document`, reporting to `report`.
pub(crate) fn map(_source: &Source<'_>, _document: &mut StudioDocument, _report: &mut Report) {}
