// SPDX-License-Identifier: AGPL-3.0-or-later
//! The schema step of `validate`, a JSON Schema interpreter written for the
//! v6 schema so that it builds for wasm32, against the `jsonschema` crate
//! (feature `schema`, native only).
//!
//! They are compared on their verdict, accept or refuse, on every v6
//! fixture, on mutations of the valid ones and on the hostile documents.
//! Their errors are not compared: `jsonschema` reports every failing
//! keyword of every `oneOf` branch, the interpreter one error per failing
//! value inside the one branch the value's tags pick, so the lists differ
//! in length and granularity by design. What the interpreter reports is
//! covered by `tests/validate.rs`.

#![cfg(all(feature = "schema", not(target_arch = "wasm32")))]

use std::fs;
use std::path::{Path, PathBuf};

use mb_studio_render::model::{check_schema, conforms_with_jsonschema, parse_document_json};
use serde_json::{Value, json};

mod support {
    pub mod hostile;
}

fn fixtures(kind: &str) -> Vec<PathBuf> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/v6")
        .join(kind);
    let mut paths: Vec<PathBuf> = fs::read_dir(&folder)
        .expect("a fixture folder")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "{} is empty", folder.display());
    paths
}

/// Both verdicts on `document`; panics with `what` when they differ.
fn agree(what: &str, document: &Value) -> bool {
    let interpreter = check_schema(document).is_empty();
    let reference = conforms_with_jsonschema(document);
    assert_eq!(
        interpreter, reference,
        "{what}: the interpreter says {interpreter}, jsonschema {reference}"
    );
    interpreter
}

fn read(path: &Path) -> Value {
    parse_document_json(&fs::read(path).expect("a readable fixture"))
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[test]
fn the_fixtures_get_the_same_verdict() {
    for (kind, valid) in [
        ("valid", true),
        ("invalid", false),
        ("invalid-semantic", true),
        ("marked", true),
    ] {
        for path in fixtures(kind) {
            let what = format!("{kind}/{}", path.file_name().unwrap().to_string_lossy());
            assert_eq!(agree(&what, &read(&path)), valid, "{what}");
        }
    }
}

#[test]
fn the_hostile_documents_get_the_same_verdict() {
    for (name, bytes) in support::hostile::documents(200_000) {
        let document = parse_document_json(&bytes).expect("I-JSON");
        agree(name, &document);
    }
}

/// Replacements tried at every node of a valid document: other types, the
/// edges of the integer range, texts of awkward lengths and forms.
fn replacements() -> Vec<Value> {
    vec![
        Value::Null,
        json!(true),
        json!(0),
        json!(-1),
        json!(1.5),
        json!(9_007_199_254_740_991_i64),
        json!(""),
        json!("x"),
        json!("x".repeat(300)),
        json!("#zzzzzz"),
        json!("2026-02-30T10:00:00Z"),
        json!([]),
        json!({}),
    ]
}

/// Every pointer of `value`, the root excepted.
fn pointers(value: &Value, at: &str, out: &mut Vec<String>) {
    let children: Vec<(String, &Value)> = match value {
        Value::Object(members) => members
            .iter()
            .map(|(key, child)| (key.replace('~', "~0").replace('/', "~1"), child))
            .collect(),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, child)| (index.to_string(), child))
            .collect(),
        _ => Vec::new(),
    };
    for (segment, child) in children {
        let pointer = format!("{at}/{segment}");
        out.push(pointer.clone());
        pointers(child, &pointer, out);
    }
}

/// Removes the member or item at `pointer`.
fn remove(document: &mut Value, pointer: &str) {
    let (parent, last) = pointer.rsplit_once('/').expect("not the root");
    let last = last.replace("~1", "/").replace("~0", "~");
    match document.pointer_mut(parent) {
        Some(Value::Object(members)) => {
            members.remove(&last);
        }
        Some(Value::Array(items)) => {
            items.remove(last.parse::<usize>().expect("an index"));
        }
        _ => unreachable!("{pointer} has a parent"),
    }
}

/// Every valid fixture and the marked base, changed one node at a time: the
/// node removed, replaced by each of [`replacements`], and an object given a
/// member no schema defines. Both checkers must agree on every one.
#[test]
fn mutations_of_the_valid_fixtures_get_the_same_verdict() {
    let replacements = replacements();
    let mut compared = 0;
    let mut refused = 0;
    let mut paths = fixtures("valid");
    paths.extend(fixtures("marked"));
    for path in paths {
        let original = read(&path);
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let mut all = Vec::new();
        pointers(&original, "", &mut all);
        for pointer in &all {
            let mut variants = Vec::new();
            let mut removed = original.clone();
            remove(&mut removed, pointer);
            variants.push(("removed".to_string(), removed));
            for replacement in &replacements {
                let mut changed = original.clone();
                *changed
                    .pointer_mut(pointer)
                    .expect("a pointer of the document") = replacement.clone();
                variants.push((format!("set to {replacement}"), changed));
            }
            if original.pointer(pointer).is_some_and(Value::is_object) {
                let mut extended = original.clone();
                extended.pointer_mut(pointer).unwrap()["zzUnknown"] = json!(1);
                variants.push(("given zzUnknown".to_string(), extended));
            }
            for (change, document) in variants {
                compared += 1;
                if !agree(&format!("{name} {pointer} {change}"), &document) {
                    refused += 1;
                }
            }
        }
    }
    eprintln!("{compared} mutations compared, {refused} refused by both");
    assert!(
        refused > compared / 2,
        "most mutations should break the schema"
    );
}
