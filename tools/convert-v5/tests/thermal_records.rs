// SPDX-License-Identifier: AGPL-3.0-or-later
//! The thermal output users get today for each file of the v5 corpus (story
//! E1-11), recorded in `fixtures/expected/<name>.thermal.json`, so that E4 can
//! check that converted labels print the same dots.
//!
//! Each record holds two renders, each made with today's renderer
//! (`render::options_for_document`, then `render::render`):
//!
//! - `editor`: `<name>.thermal-input.json`, the document the editor sends to
//!   the SDK when it prints the file. This is what users print today.
//! - `saved`: `<name>.mbs.json`, the file itself, as the SDK alone reads it.
//!   It differs where the editor's print path changes the document: the
//!   `auto` dither the editor writes for a file without one, and the QR codes
//!   with `fitToBox`, which the editor draws as SVG on the print path only.
//!
//! For a templated file (one with `fields`: the four known files and
//! `template`) both renders are of the unsubstituted design, with its
//! `{{field}}` placeholders. That is not what users print once there is data: the editor
//! materialises the current record first, and Sheets templates print one
//! label per row. These records are a renderer-parity baseline and do not
//! cover substitution.
//!
//! A label the renderer refuses records the error in place of the raster.
//! Each record also lists `editorDrawings`, the elements that print through
//! an SVG drawing the editor made, which E4 draws natively instead.
//!
//! Run with `UPDATE_THERMAL_RECORDS=1` to rewrite the records after the
//! corpus or the renderer changed on purpose; without it the test compares.
use mb_studio_render::v5::{Document, raster::Dither, render};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const UPDATE: &str = "UPDATE_THERMAL_RECORDS";

fn fixtures(folder: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(folder)
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The corpus names: every `<name>.mbs.json` in `fixtures/v5`, in byte order.
fn corpus() -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(fixtures("v5"))
        .expect("fixtures/v5")
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter_map(|name| name.strip_suffix(".mbs.json").map(str::to_owned))
        .collect();
    names.sort();
    assert!(!names.is_empty(), "fixtures/v5 holds no corpus file");
    names
}

/// The variant names of `Dither`, spelled out so that a change to its
/// `Debug` output cannot change the records.
fn dither_name(dither: Dither) -> String {
    match dither {
        Dither::Auto => "Auto".into(),
        Dither::Threshold(level) => format!("Threshold({level})"),
        Dither::Bayer2 => "Bayer2".into(),
        Dither::Bayer4 => "Bayer4".into(),
        Dither::FloydSteinberg => "FloydSteinberg".into(),
        Dither::Atkinson => "Atkinson".into(),
    }
}

/// Renders a v5 document as the SDK does for every host and describes the
/// raster: the dither used, its size, its black dots and the SHA-256 of the
/// raster packed eight dots to a byte, most significant bit first. A label
/// today's renderer refuses records the error instead, as users get it.
fn render_record(label: &str, text: &str) -> Value {
    let document = Document::from_json(text).unwrap_or_else(|error| panic!("{label}: {error}"));
    let options = render::options_for_document(&document);
    let dither = dither_name(options.dither);
    let first = render::render(&document, options);
    let again = render::render(&document, render::options_for_document(&document));
    match (first, again) {
        (Ok(raster), Ok(again)) => {
            assert_eq!(
                (raster.width, raster.height, &raster.pixels),
                (again.width, again.height, &again.pixels),
                "{label} renders differently the second time"
            );
            let packed = raster.pack_msb().unwrap();
            json!({
                "dither": dither,
                "width": raster.width,
                "height": raster.height,
                "black": raster.pixels.iter().filter(|&&pixel| pixel == 1).count(),
                "sha256": format!("{:x}", Sha256::digest(&packed)),
            })
        }
        (Err(error), Err(again)) => {
            assert_eq!(
                error.to_string(),
                again.to_string(),
                "{label} fails differently"
            );
            json!({ "dither": dither, "error": error.to_string() })
        }
        _ => panic!("{label} renders only one of two times"),
    }
}

/// The elements of the print document that are an SVG the editor drew: shapes
/// it cannot print natively, which the saved file already carries as a
/// drawing with the editable shape kept in the editor state as `fallback`
/// (as `fromSdkDocument` reads them), and fitted QR codes, which the saved
/// file keeps as `qr-code` and only the print document carries as a drawing.
fn editor_drawings(saved: &Value, printed: &Value) -> Vec<Value> {
    let saved_elements: BTreeMap<&str, &Value> = saved["elements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|element| (element["id"].as_str().unwrap(), element))
        .collect();
    let state = &saved["extensions"]["makersbrain.editor:state"]["elements"];
    printed["elements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|element| element["type"] == "svg")
        .filter_map(|element| {
            let id = element["id"].as_str().unwrap();
            let source = saved_elements.get(id).copied()?;
            let fallback = &state[id]["fallback"];
            let (kind, drawn_in) = match source["type"].as_str() {
                Some("svg") if fallback.is_object() => {
                    (fallback["type"].clone(), "saved file and print")
                }
                Some("qr-code") => (Value::from("qr-code"), "print only"),
                _ => return None,
            };
            Some(json!({ "id": id, "element": kind, "drawnIn": drawn_in }))
        })
        .collect()
}

fn record(name: &str) -> Value {
    let saved_text = read(&fixtures("v5").join(format!("{name}.mbs.json")));
    let printed_text = read(&fixtures("v5").join(format!("{name}.thermal-input.json")));
    let saved: Value = serde_json::from_str(&saved_text).unwrap();
    let printed: Value = serde_json::from_str(&printed_text).unwrap();
    let mut record = Map::new();
    record.insert(
        "editor".into(),
        render_record(&format!("{name}.thermal-input.json"), &printed_text),
    );
    record.insert(
        "saved".into(),
        render_record(&format!("{name}.mbs.json"), &saved_text),
    );
    record.insert(
        "editorDrawings".into(),
        Value::Array(editor_drawings(&saved, &printed)),
    );
    Value::Object(record)
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap() + "\n"
}

#[test]
fn thermal_records_match_todays_renderer() {
    let update = std::env::var_os(UPDATE).is_some();
    let expected = fixtures("expected");
    let names = corpus();
    let mut problems = Vec::new();
    for name in &names {
        let path = expected.join(format!("{name}.thermal.json"));
        let text = pretty(&record(name));
        if update {
            fs::write(&path, &text).unwrap();
        } else if fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            problems.push(format!(
                "{} differs from today's render:\n{text}",
                path.display()
            ));
        }
    }
    for entry in fs::read_dir(&expected).unwrap() {
        let file = entry.unwrap().file_name().into_string().unwrap();
        // The converted documents and reports beside the records are
        // tests/golden.rs's.
        let known = [".thermal.json", ".mbs.json", ".report.json"]
            .iter()
            .filter_map(|suffix| file.strip_suffix(suffix))
            .any(|name| names.iter().any(|item| item == name));
        if !known {
            problems.push(format!("fixtures/expected/{file} has no corpus file"));
        }
    }
    assert!(
        problems.is_empty(),
        "{}\nRun with {UPDATE}=1 to rewrite the records if the change is intended.",
        problems.join("\n")
    );
}

#[test]
fn every_corpus_file_has_its_editor_files() {
    for name in corpus() {
        for suffix in ["editor.json", "thermal-input.json"] {
            let path = fixtures("v5").join(format!("{name}.{suffix}"));
            assert!(path.is_file(), "{} is missing", path.display());
        }
    }
}

/// The facts story E1-11 names: the Sheets template's fitted QR code is
/// drawn by the editor, and a file without a dither prints with ordered
/// dithering through the editor but with a threshold from the saved file.
#[test]
fn records_show_where_the_editor_print_path_differs() {
    let atelier = record("atelier-products");
    assert_eq!(
        atelier["editorDrawings"],
        json!([{ "id": "qr", "element": "qr-code", "drawnIn": "print only" }])
    );
    let product = record("product-label");
    assert_eq!(product["editor"]["dither"], "Auto");
    assert_eq!(product["saved"]["dither"], "Threshold(128)");
    assert_ne!(product["editor"]["sha256"], product["saved"]["sha256"]);
}
