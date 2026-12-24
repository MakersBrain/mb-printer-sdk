// SPDX-License-Identifier: AGPL-3.0-or-later
//! Studio documents: the v6 document model, and the v5 documents the editor
//! prints today.
//!
//! The `model` module, behind the `model` feature (on by default), holds the
//! types generated from `schema/studio-v6.schema.json`, their validation and
//! the document limits. Later features add layout, templates, the scene,
//! the output backends, import, imposition and colour.
//!
//! The `v5` module, behind the `v5` feature, holds the v5 document code that
//! moved here from mb-printer-core (story E2-11): the documents, templates,
//! records, the renderer, the exports, sheets and La Poste stamps. The
//! `import-pdf` feature adds `v5::pdf_import`.
//!
//! This crate depends on no other crate of mb-printer-sdk, so phase 2 can move
//! it to the `mb-studio-sdk` repository unchanged. It builds for native Rust
//! and `wasm32-unknown-unknown`.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

#[cfg(feature = "model")]
pub mod model;
#[cfg(feature = "v5")]
pub mod v5;
// E2-13 freeze demonstration: this branch must fail the freeze step.
