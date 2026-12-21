// SPDX-License-Identifier: AGPL-3.0-or-later
//! Hostile documents for the schema step: built from the marked base, each
//! one array or map filled to about `size` bytes with something that makes a
//! checker do work per item, after the review's 16 MiB files. Shared by
//! `tests/hostile.rs` (time and memory) and `tests/agreement.rs` (the same
//! verdict as `jsonschema`). Not under `tests/support/`, which the crate's
//! archive leaves out.

use std::path::Path;

use serde_json::Value;

/// The marked base fixture, as text.
fn base() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/v6/marked/user-data.json");
    serde_json::from_slice(&std::fs::read(path).expect("the marked base")).expect("JSON")
}

/// The base with the value at `pointer` replaced by `fill`, written compact.
fn with(pointer: &str, fill: &str) -> Vec<u8> {
    let mut document = base();
    *document
        .pointer_mut(pointer)
        .expect("a pointer into the base") = Value::from("@@FILL@@");
    serde_json::to_string(&document)
        .expect("serialises")
        .replace("\"@@FILL@@\"", fill)
        .into_bytes()
}

/// `unit` repeated to about `size` bytes, without its last comma, inside
/// `open` and `close`.
fn repeat(unit: &str, size: usize, open: &str, close: &str) -> String {
    let count = (size / unit.len()).max(1);
    let body = unit.repeat(count);
    format!("{open}{}{close}", body.trim_end_matches(','))
}

/// Numbered `unit`s, `{n}` replaced by a hexadecimal counter.
fn numbered(unit: &str, size: usize, open: &str, close: &str) -> String {
    let mut body = String::from(open);
    let mut index = 0u64;
    while body.len() < size {
        body.push_str(&unit.replace("{n}", &format!("{index:x}")));
        index += 1;
    }
    format!("{}{close}", body.trim_end_matches(','))
}

/// `[0,1,2,...]` to about `size` bytes: no two items equal.
fn distinct_numbers(size: usize) -> String {
    let mut body = String::from("[");
    let mut index = 0u64;
    while body.len() < size {
        body.push_str(&format!("{index},"));
        index += 1;
    }
    format!("{}]", body.trim_end_matches(','))
}

/// The hostile documents, by name, each about `size` bytes.
pub fn documents(size: usize) -> Vec<(&'static str, Vec<u8>)> {
    let children = "/pages/0/elements/7/children";
    let element = r#"{"type":"rectangle","id":"x","bounds":{"x":0,"y":0,"width":1,"height":1},"fill":{"type":"nope"}},"#;
    vec![
        (
            "extension-zeros",
            with(
                "/extensions",
                &format!("{{\"a:b\":{}}}", repeat("0,", size, "[", "]")),
            ),
        ),
        (
            "extension-empty-objects",
            with(
                "/extensions",
                &format!("{{\"a:b\":{}}}", repeat("{},", size, "[", "]")),
            ),
        ),
        (
            "extension-many-keys",
            with(
                "/extensions",
                &format!("{{\"a:b\":{}}}", numbered("\"k{n}\":0,", size, "{", "}")),
            ),
        ),
        (
            "extension-deep",
            with(
                "/extensions",
                &format!(
                    "{{\"a:b\":{}}}",
                    repeat(
                        &format!("{}{},", "[".repeat(120), "]".repeat(120)),
                        size,
                        "[",
                        "]"
                    )
                ),
            ),
        ),
        (
            "extension-bad-names",
            with(
                "/extensions",
                &numbered("\"makersbrain:{n}\":0,", size, "{", "}"),
            ),
        ),
        (
            "records-invalid",
            with("/data/records", &repeat("{\"k\":1},", size, "[", "]")),
        ),
        (
            "records-empty",
            with("/data/records", &repeat("{},", size, "[", "]")),
        ),
        (
            "records-string",
            with("/data/records", &repeat("{\"k\":\"\"},", size, "[", "]")),
        ),
        (
            "children-unique",
            with(children, &numbered("\"c{n}\",", size, "[", "]")),
        ),
        (
            "children-distinct-numbers",
            with(children, &distinct_numbers(size)),
        ),
        (
            "children-zeros",
            with(children, &repeat("0,", size, "[", "]")),
        ),
        (
            "path-bad-commands",
            with(
                "/pages/0/elements/1/commands",
                &repeat("{\"op\":\"x\"},", size.min(1_100_000), "[", "]"),
            ),
        ),
        (
            "elements-matching-no-form",
            with(
                "/pages/1/elements",
                &repeat(element, size.min(9_000 * element.len()), "[", "]"),
            ),
        ),
        (
            "title-too-long",
            with("/title", &format!("\"{}\"", "x".repeat(size))),
        ),
        (
            "swatches-bad-colours",
            with(
                "/swatches",
                &repeat(
                    "{\"id\":\"s\",\"name\":\"s\",\"color\":\"red\"},",
                    size,
                    "[",
                    "]",
                ),
            ),
        ),
    ]
}
