// SPDX-License-Identifier: AGPL-3.0-or-later
//! The v5 label documents the editor opens, renders, exports and prints
//! today: their types and validation, templates and records, the renderer,
//! the PNG and PDF exports, sheets and La Poste stamps, and, behind the
//! `import-pdf` feature, the PDF import.
//!
//! The code came from `mb-printer-core` (story E2-11) and is unchanged but
//! for its paths and the removal of `render::render_for_printer*`, which
//! mb-printer-wasm now composes. `raster` and `limits` are this side's
//! copies: the raster types with the dithering the render ends with, and the
//! document limits with the wire limits. A render reaches a printer as a
//! packed mono page (`raster::PackedMonoRaster`), which the printer side
//! fits to the head and plans.
// The modules kept the documentation they had in mb-printer-core, which did
// not require it on every public item.
#![allow(missing_docs)]

pub mod document;
pub mod export;
pub mod laposte;
pub mod limits;
pub mod materialize;
#[cfg(feature = "import-pdf")]
pub mod pdf_import;
pub mod raster;
pub mod render;
pub mod resources;
pub mod schema_types_generated;
pub mod sheet;
pub mod template;

pub use document::{Document, ValidationError};
