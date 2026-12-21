// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rows M11, M12, M16 to M18, M20 and O7 of Appendix C: fills, strokes,
//! colours, images, resources by hash, ids and extensions. Story E1-15.
//!
//! Not converted yet: [`map`] leaves the document as it is, and
//! [`UNMAPPED`](crate::UNMAPPED) says so until E1-15 lands.

use mb_studio_render::model::StudioDocument;

use crate::read::Source;
use crate::report::Report;

/// Maps this area of `source` into `document`, reporting to `report`.
pub(crate) fn map(_source: &Source<'_>, _document: &mut StudioDocument, _report: &mut Report) {}
