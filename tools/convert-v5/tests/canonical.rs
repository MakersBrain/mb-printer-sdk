// SPDX-License-Identifier: AGPL-3.0-or-later
//! The canonical form (row H6): sorted keys, layout, strings and numbers as
//! `JSON.stringify(value, null, 2) + "\n"` writes them over sorted keys, on
//! hand-made values and on every valid v6 fixture.
//!
//! The expected strings of `NUMBERS` and `ESCAPES` were written by Node.js
//! 22 (`String(value)` and `JSON.stringify`) on 2026-12-21.

mod support;

use convert_v5::canonical::{ecmascript_number, to_bytes, write};
use mb_studio_render::model::{Container, DocumentLimits, StudioDocument, validate};
use serde_json::{Map, Value, json};
use support::{assert_canonical_text, assert_keys_sorted, repository};

/// Each number with what ECMAScript's `Number.prototype.toString` writes.
const NUMBERS: &[(f64, &str)] = &[
    (0.0, "0"),
    (-0.0, "0"),
    (1.0, "1"),
    (-1.0, "-1"),
    (0.5, "0.5"),
    (0.1, "0.1"),
    (0.1 + 0.2, "0.30000000000000004"),
    (1.0 / 3.0, "0.3333333333333333"),
    (2.0 / 3.0, "0.6666666666666666"),
    (123.456, "123.456"),
    (1e-6, "0.000001"),
    (1.5e-6, "0.0000015"),
    (1e-7, "1e-7"),
    (1.5e-7, "1.5e-7"),
    (9.999999e-7, "9.999999e-7"),
    (123e-20, "1.23e-18"),
    (1e20, "100000000000000000000"),
    (1e21, "1e+21"),
    (1.5e21, "1.5e+21"),
    (123456789012345680000.0, "123456789012345680000"),
    (9007199254740992.0, "9007199254740992"),
    (9007199254740994.0, "9007199254740994"),
    (5e-324, "5e-324"),
    (f64::MAX, "1.7976931348623157e+308"),
    (f64::MIN_POSITIVE, "2.2250738585072014e-308"),
    (0.000123, "0.000123"),
    (100.0, "100"),
    (1e15, "1000000000000000"),
    (1e16, "10000000000000000"),
    (12345678.9, "12345678.9"),
    (-0.25, "-0.25"),
    (4.35, "4.35"),
    (0.07, "0.07"),
    (1e-5, "0.00001"),
    (9.5367431640625e-7, "9.5367431640625e-7"),
    // Ties between two shortest forms, which ECMAScript breaks to even.
    (608621664822954.2, "608621664822954.2"),
    (-30051786459787.812, "-30051786459787.812"),
];

#[test]
fn numbers_are_written_as_ecmascript_writes_them() {
    for &(value, expected) in NUMBERS {
        assert_eq!(ecmascript_number(value), expected, "{value:e}");
        // In a document too, and it reads back to the same number.
        let text = String::from_utf8(write(&json!([value]))).unwrap();
        assert_eq!(text, format!("[\n  {expected}\n]\n"));
        // Rust's parser is exact; serde_json's, without its float_roundtrip
        // feature, which the workspace leaves off, can be one unit in the
        // last place off (see the README).
        let back: f64 = expected.parse().unwrap();
        assert_eq!(
            back.to_bits(),
            if value == 0.0 { 0 } else { value.to_bits() }
        );
    }
}

/// Why the canonical form does not write numbers as serde_json does: these
/// differ from `JSON.stringify`, so E3 could not match them with it.
#[test]
fn serde_json_alone_would_differ_from_javascript() {
    for (value, serde_json_writes, javascript_writes) in [
        (1.0, "1.0", "1"),
        (-0.0, "-0.0", "0"),
        (1e15, "1000000000000000.0", "1000000000000000"),
        (1e16, "1e+16", "10000000000000000"),
        (1e-6, "1e-6", "0.000001"),
    ] {
        assert_eq!(serde_json::to_string(&value).unwrap(), serde_json_writes);
        assert_eq!(ecmascript_number(value), javascript_writes);
    }
}

#[test]
fn strings_escape_only_what_json_stringify_escapes() {
    let text = "a\u{0}\u{8}\t\n\u{c}\r\u{1f}\u{7f}\"\\/\u{2028}é𝄞";
    // JSON.stringify(text) in Node.js.
    let expected = "\"a\\u0000\\b\\t\\n\\f\\r\\u001f\u{7f}\\\"\\\\/\u{2028}é𝄞\"";
    assert_eq!(write(&json!(text)), format!("{expected}\n").into_bytes());
}

#[test]
fn layout_is_json_stringify_with_two_spaces() {
    let value = json!({"b": [], "a": {}, "c": [1, {"d": null, "e": true}]});
    let expected = "{\n  \"a\": {},\n  \"b\": [],\n  \"c\": [\n    1,\n    {\n      \"d\": null,\n      \
                    \"e\": true\n    }\n  ]\n}\n";
    assert_eq!(String::from_utf8(write(&value)).unwrap(), expected);
}

/// `serde_json::Map` must be the sorted `BTreeMap`: with the
/// `preserve_order` feature it keeps insertion order instead, and the
/// canonical form would follow the struct field order of the generated
/// types.
#[test]
fn serde_json_maps_are_sorted() {
    let mut map = Map::new();
    for key in ["b", "type", "a"] {
        map.insert(key.to_owned(), Value::Null);
    }
    assert_eq!(
        map.keys().map(String::as_str).collect::<Vec<_>>(),
        ["a", "b", "type"],
        "serde_json's preserve_order feature is on somewhere in the workspace"
    );
}

#[test]
fn keys_are_sorted_by_code_point() {
    let mut map = Map::new();
    for key in ["𝄞", "b", "\u{ffff}", "type", "é", "aa", "Z", "a"] {
        map.insert(key.to_owned(), json!(key));
    }
    let bytes = write(&Value::Object(map));
    assert_keys_sorted(&bytes);
    let text = String::from_utf8(bytes).unwrap();
    let order: Vec<usize> = ["Z", "a", "aa", "b", "type", "é", "\u{ffff}", "𝄞"]
        .iter()
        .map(|key| text.find(&format!("\"{key}\":")).unwrap())
        .collect();
    assert!(order.is_sorted(), "{text}");
}

/// Every valid v6 fixture, read into the generated types and written in the
/// canonical form: sorted keys at every level, the canonical layout, the same
/// document when read back, the same bytes when written again, and still
/// valid.
#[test]
fn valid_fixtures_survive_the_canonical_form() {
    let folder = repository().join("fixtures/v6/valid");
    let mut count = 0;
    for entry in std::fs::read_dir(&folder).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read(&path).unwrap();
        let document: StudioDocument = serde_json::from_slice(&text).unwrap();
        let bytes = to_bytes(&document);
        assert_canonical_text(&bytes);
        assert_keys_sorted(&bytes);
        let again: StudioDocument = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(again, document, "{}", path.display());
        assert_eq!(to_bytes(&again), bytes, "{}", path.display());
        validate(&bytes, Container::Flat, &DocumentLimits::default())
            .unwrap_or_else(|errors| panic!("{}: {errors:?}", path.display()));
        count += 1;
    }
    assert_eq!(count, 5);
}
