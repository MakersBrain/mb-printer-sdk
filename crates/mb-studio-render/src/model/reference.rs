// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `jsonschema` crate's verdict on a document, the reference the schema
//! step of [`validate`](super::validate) is tested against
//! (`tests/agreement.rs`). Feature `schema`, native only: `jsonschema` is
//! not built for wasm32, and [`validate`](super::validate) never calls it.

use std::sync::OnceLock;

use serde_json::Value;

use super::schema::schema;

/// Whether `document` matches `studio-v6.schema.json`, formats included, as
/// the `jsonschema` crate (draft 2020-12) decides. It asks only for the
/// verdict, which stops at the first failure: `jsonschema` 0.33 collects
/// every error of an array before it yields the first, which took 9.3 GB on
/// a hostile 16 MiB document. Run it on a value read with
/// [`parse_document_json`](super::parse_document_json).
pub fn conforms_with_jsonschema(document: &Value) -> bool {
    static VALIDATOR: OnceLock<jsonschema::Validator> = OnceLock::new();
    VALIDATOR
        .get_or_init(|| {
            jsonschema::draft202012::options()
                .should_validate_formats(true)
                .build(schema())
                .expect("the crate's copy of the v6 schema compiles")
        })
        .is_valid(document)
}
