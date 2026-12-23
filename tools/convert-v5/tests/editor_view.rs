// SPDX-License-Identifier: AGPL-3.0-or-later
//! Story E1-13: the corpus as the editor reads it.
//!
//! For every corpus file, the `EditorView` equals `<name>.editor.json`, the
//! document mb-studio's `parseDocument` read back from it (E1-11): lengths
//! within 1e-9 mm, path command values bit for bit, and the id and times
//! the editor invents for a file without them absent from both. The dither
//! the view says the editor prints with is the one in
//! `<name>.thermal-input.json` and in the thermal record of E1-11.

mod numbers;
mod support;

use std::fs;

use convert_v5::editor_view::{Dither, DitherAlgorithm, EditorView};
use convert_v5::json::{self, Json};
use numbers::{number_tokens, numbers};
use serde_json::Value;
use support::{corpus, corpus_file, fixtures};

/// The largest difference allowed between two lengths, in millimetres.
const LENGTH_TOLERANCE: f64 = 1e-9;

/// A corpus fixture read exactly. Its numbers are checked against
/// `str::parse` of the fixture's own number tokens, so the comparison does
/// not rest on `json::parse` reading them exactly.
fn fixture(folder: &str, file: &str) -> Json {
    let path = fixtures(folder).join(file);
    let text =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let value = json::parse(&text).unwrap();
    let tokens = number_tokens(&text);
    let mut read = Vec::new();
    numbers(&value, &mut read);
    assert_eq!(tokens.len(), read.len(), "{file}");
    for (token, read) in tokens.iter().zip(&read) {
        let exact: f64 = token.parse().unwrap();
        assert_eq!(read.to_bits(), exact.to_bits(), "{file}: {token}");
    }
    value
}

fn view(name: &str) -> EditorView {
    let (view, report) = convert_v5::editor_view(&corpus_file(name)).unwrap();
    assert!(report.is_empty(), "{name}: {:?}", report.notices);
    view
}

#[derive(Default)]
struct Stats {
    numbers: usize,
    path_values: usize,
    inexact: usize,
    largest: f64,
}

/// Compares the serialised view with the editor's document, field by
/// field; returns the first difference.
fn compare(actual: &Value, expected: &Json, path: &str, stats: &mut Stats) -> Result<(), String> {
    match (actual, expected) {
        (Value::Null, Json::Null) => Ok(()),
        (Value::Bool(a), Json::Bool(b)) if a == b => Ok(()),
        (Value::String(a), Json::String(b)) if a == b => Ok(()),
        (Value::Number(a), Json::Number(b)) => {
            let a = a.as_f64().unwrap();
            stats.numbers += 1;
            // A path command value: `....commands[i].values[j]`.
            let path_value = path.contains(".commands[") && path.contains(".values[");
            // JSON.stringify writes minus zero as 0, so +0 and -0 are one.
            let bits = |value: f64| if value == 0.0 { 0 } else { value.to_bits() };
            if path_value {
                stats.path_values += 1;
                return if bits(a) == bits(*b) {
                    Ok(())
                } else {
                    Err(format!("{path}: {a:?} is not bit for bit {b:?}"))
                };
            }
            let difference = (a - b).abs();
            if difference != 0.0 {
                stats.inexact += 1;
                stats.largest = stats.largest.max(difference);
            }
            if difference <= LENGTH_TOLERANCE {
                Ok(())
            } else {
                Err(format!("{path}: {a} is not {b}"))
            }
        }
        (Value::Array(a), Json::Array(b)) => {
            if a.len() != b.len() {
                return Err(format!(
                    "{path}: {} items, the editor has {}",
                    a.len(),
                    b.len()
                ));
            }
            for (index, (a, b)) in a.iter().zip(b).enumerate() {
                compare(a, b, &format!("{path}[{index}]"), stats)?;
            }
            Ok(())
        }
        (Value::Object(a), Json::Object(b)) => {
            let mut keys: Vec<&str> = a.keys().map(String::as_str).collect();
            let mut theirs: Vec<&str> = b.iter().map(|(key, _)| key).collect();
            keys.sort_unstable();
            theirs.sort_unstable();
            if keys != theirs {
                return Err(format!("{path}: keys {keys:?}, the editor has {theirs:?}"));
            }
            for (key, value) in b.iter() {
                compare(&a[key], value, &format!("{path}.{key}"), stats)?;
            }
            Ok(())
        }
        (a, b) => Err(format!("{path}: {a} is not {}", b.to_value())),
    }
}

#[test]
fn the_view_of_every_corpus_file_is_the_editors_document() {
    let mut total = Stats::default();
    for name in corpus() {
        let view = view(&name);
        let actual = serde_json::to_value(&view).unwrap();
        let expected = fixture("v5", &format!("{name}.editor.json"));
        let mut stats = Stats::default();
        compare(&actual, &expected, &name, &mut stats)
            .unwrap_or_else(|difference| panic!("{difference}"));
        total.numbers += stats.numbers;
        total.path_values += stats.path_values;
        total.inexact += stats.inexact;
        total.largest = total.largest.max(stats.largest);
    }
    // Every path value of the corpus was compared bit for bit, and in fact
    // every other number is exact too.
    assert_eq!(total.path_values, 740, "the corpus's path command values");
    assert_eq!(total.inexact, 0, "largest difference {}", total.largest);
    assert_eq!(
        total.numbers, 2214,
        "the numbers of the corpus's editor documents"
    );
}

#[test]
fn invented_fields_are_absent_for_files_without_editor_state() {
    for name in corpus() {
        let view = view(&name);
        let expected = fixture("v5", &format!("{name}.editor.json"));
        let expected = expected.as_object().unwrap();
        let invented = matches!(name.as_str(), "product-label" | "sdk-v5-text");
        for (field, value) in [
            ("id", &view.id),
            ("createdAt", &view.created_at),
            ("modifiedAt", &view.modified_at),
        ] {
            assert_eq!(value.is_none(), invented, "{name}: {field}");
            assert_eq!(expected.contains_key(field), !invented, "{name}: {field}");
        }
    }
}

/// The dither as `format!("{:?}", mb_studio_render::v5::raster::Dither)` names
/// it in the thermal records.
fn record_name(dither: Dither) -> String {
    match dither.algorithm {
        DitherAlgorithm::Auto => "Auto".to_owned(),
        DitherAlgorithm::Threshold => format!("Threshold({})", dither.threshold),
        DitherAlgorithm::Bayer => "Bayer4".to_owned(),
        DitherAlgorithm::FloydSteinberg => "FloydSteinberg".to_owned(),
        DitherAlgorithm::Atkinson => "Atkinson".to_owned(),
    }
}

#[test]
fn the_print_dither_is_what_the_editor_prints_with() {
    let mut seen = Vec::new();
    for name in corpus() {
        let view = view(&name);
        let input = fixture("v5", &format!("{name}.thermal-input.json"));
        let written = input
            .as_object()
            .and_then(|input| input.get("extensions"))
            .and_then(Json::as_object)
            .and_then(|extensions| extensions.get("makersbrain.render:dither"))
            .unwrap();
        assert_eq!(&view.print_dither_extension, written, "{name}");
        let record = fixture("expected", &format!("{name}.thermal.json"));
        let printed = record
            .as_object()
            .and_then(|record| record.get("editor"))
            .and_then(Json::as_object)
            .and_then(|editor| editor.get("dither"))
            .and_then(Json::as_str)
            .unwrap();
        assert_eq!(record_name(view.print_dither), printed, "{name}");
        seen.push(printed.to_owned());
    }
    seen.sort();
    seen.dedup();
    // The corpus prints with every algorithm and with a threshold of its own.
    assert_eq!(
        seen,
        [
            "Atkinson",
            "Auto",
            "Bayer4",
            "FloydSteinberg",
            "Threshold(160)"
        ]
    );
    // product-label has an image and no dither extension: auto and 128 (O4).
    assert_eq!(view("product-label").print_dither, Dither::default());
}

#[test]
fn the_comparison_catches_one_unit_in_the_last_place() {
    let view = view("shapes-drawn");
    let expected = fixture("v5", "shapes-drawn.editor.json");
    let mut actual = serde_json::to_value(&view).unwrap();
    compare(&actual, &expected, "", &mut Stats::default()).unwrap();

    // One path value one unit in the last place away fails.
    let path = actual["elements"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|element| element["type"] == "path")
        .unwrap();
    let value = &mut path["commands"][1]["values"][0];
    let nudged = f64::from_bits(value.as_f64().unwrap().to_bits() + 1);
    *value = serde_json::json!(nudged);
    let error = compare(&actual, &expected, "", &mut Stats::default()).unwrap_err();
    assert!(error.contains("bit for bit"), "{error}");

    // A length half of 1e-9 mm away passes, 1e-8 mm away fails.
    let mut actual = serde_json::to_value(&view).unwrap();
    let width = actual["media"]["width"].as_f64().unwrap();
    actual["media"]["width"] = serde_json::json!(width + 0.5e-9);
    compare(&actual, &expected, "", &mut Stats::default()).unwrap();
    actual["media"]["width"] = serde_json::json!(width + 1e-8);
    assert!(compare(&actual, &expected, "", &mut Stats::default()).is_err());
}
