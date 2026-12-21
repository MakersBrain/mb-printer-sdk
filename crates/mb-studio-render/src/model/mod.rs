// SPDX-License-Identifier: AGPL-3.0-or-later
//! The v6 document model: the types generated from
//! `schema/studio-v6.schema.json`, and later their validation and limits.
//!
//! The types come from `tools/generate-types`, which writes `generated.rs`;
//! CI fails when that file differs from what the schema generates. The
//! generated module is private, and the types are re-exported here under
//! hand-chosen names, so a change of typify's naming does not change this
//! API. Code outside this module can name only the re-exported types:
//!
//! ```
//! use mb_studio_render::model::{
//!     Element, Font, OutputProfile, Page, Resource, Story, StudioDocument, Swatch,
//! };
//! ```
//!
//! ```compile_fail,E0603
//! use mb_studio_render::model::generated::Id;
//! ```
//!
//! Deserialising a document checks its shape: required fields, closed
//! objects, `format` and `version`, enumerated values, the `type` and `kind`
//! tags, string lengths and patterns, the number of values of each path
//! command, and no `null` where the schema has none. Of the number ranges it
//! checks only what some integer types hold: some values whose minimum is 0
//! or 1, such as the positive lengths, are `u64` or `NonZeroU64` and refuse a
//! negative value or 0, and the dither threshold is a `u8` and refuses 256.
//! Permille and most other bounded integers are plain `i64`. It does not
//! check the rest of the schema (other ranges, other array lengths, unique
//! items, the `if`/`then` rules of `OutputProfile`, the reserved `extensions`
//! namespace, the `date-time` format) nor the rules of `studio-v6.md`: the
//! validation of E1-05 runs the schema and those rules first. One difference
//! goes the other way: an integer written with a zero fraction, such as
//! `1000.0`, passes the schema but not serde. `JSON.stringify` and
//! `serde_json` never write one.

// Generated code: rustfmt does not format it (the generator prints it with
// prettyplease, so its layout does not depend on a local rustfmt), its items
// carry the schema's descriptions as docs, not one doc per field, and its
// derives and conversions are typify's. Dead code is an error: a generated
// type that nothing reaches, such as a standalone copy of an element that is
// already a variant of `Element`, means the normalisation missed something.
#[rustfmt::skip]
#[allow(missing_docs, rustdoc::invalid_html_tags)]
#[deny(dead_code)]
mod generated;

pub use generated::{Element, Font, OutputProfile, Page, Resource, Story, StudioDocument, Swatch};
