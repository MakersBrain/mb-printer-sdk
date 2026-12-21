// SPDX-License-Identifier: AGPL-3.0-or-later
//! Studio documents: the v6 document model now, the renderer later.
//!
//! The `model` module, behind the `model` feature (on by default), holds the
//! types generated from `schema/studio-v6.schema.json`, their validation and
//! the document limits. Later features add layout, templates, the scene,
//! the output backends, import, imposition and colour.
//!
//! This crate depends on no other crate of mb-printer-sdk, so phase 2 can move
//! it to the `mb-studio-sdk` repository unchanged. It builds for native Rust
//! and `wasm32-unknown-unknown`.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// The v6 document model: generated types, validation and limits.
///
/// Empty until the types are generated from the schema.
#[cfg(feature = "model")]
pub mod model {}
