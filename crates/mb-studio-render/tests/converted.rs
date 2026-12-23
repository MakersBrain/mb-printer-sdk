// SPDX-License-Identifier: AGPL-3.0-or-later
//! The four known v5 labels converted to v6 (story E1-18), in
//! `fixtures/v6/converted/`: each document passes the schema and
//! `model::validate` as a flat file, and each has its report and the
//! thermal record E4 checks printing against. The files are this crate's
//! copies of the repository's `fixtures/v6/converted/`, which CI keeps
//! identical, and which `tools/convert-v5/tests/golden.rs` checks against
//! the converter while it exists.
#![cfg(feature = "model")]

use std::fs;
use std::path::{Path, PathBuf};

use mb_studio_render::model::{Container, DocumentLimits, validate};
use serde_json::Value;

/// The four known files of Appendix A of the E1 stories.
const KNOWN: [&str; 4] = [
    "atelier-products",
    "example-label",
    "product-label",
    "sdk-v5-text",
];

fn converted(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/v6/converted")
        .join(file)
}

fn read(file: &str) -> Vec<u8> {
    let path = converted(file);
    fs::read(&path).unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

fn read_json(file: &str) -> Value {
    serde_json::from_slice(&read(file)).unwrap_or_else(|error| panic!("{file}: {error}"))
}

#[test]
fn the_folder_holds_each_known_file_with_its_report_and_thermal_record() {
    let mut files: Vec<String> = fs::read_dir(converted(""))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    let mut expected = vec!["README.md".to_owned()];
    for name in KNOWN {
        for suffix in ["mbs.json", "report.json", "thermal.json"] {
            expected.push(format!("{name}.{suffix}"));
        }
    }
    expected.sort();
    assert_eq!(files, expected);
}

#[test]
fn converted_documents_pass_validate() {
    for name in KNOWN {
        let file = format!("{name}.mbs.json");
        let document = validate(read(&file), Container::Flat, &DocumentLimits::default())
            .unwrap_or_else(|errors| panic!("{file}: {errors:?}"));
        assert_eq!(document.pages.len(), 1, "{file}");
        assert_eq!(document.outputs.len(), 1, "{file}");
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn converted_documents_pass_the_schema() {
    let schema: Value = serde_json::from_slice(
        &fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("schema/studio-v6.schema.json"))
            .unwrap(),
    )
    .unwrap();
    let validator = jsonschema::draft202012::options()
        .should_validate_formats(true)
        .build(&schema)
        .expect("the v6 schema compiles");
    for name in KNOWN {
        let file = format!("{name}.mbs.json");
        let errors: Vec<String> = validator
            .iter_errors(&read_json(&file))
            .map(|error| error.to_string())
            .collect();
        assert!(errors.is_empty(), "{file}: {errors:?}");
    }
}

/// Each report is a list of notices with a code and a message, and each
/// thermal record has the `editor` raster that E4 compares with.
#[test]
fn reports_and_thermal_records_have_their_shape() {
    for name in KNOWN {
        let report = read_json(&format!("{name}.report.json"));
        for notice in report["notices"].as_array().unwrap() {
            assert!(notice["code"].is_string(), "{name}: {notice}");
            assert!(notice["message"].is_string(), "{name}: {notice}");
        }
        let record = read_json(&format!("{name}.thermal.json"));
        let editor = &record["editor"];
        for field in ["width", "height", "black"] {
            assert!(editor[field].is_u64(), "{name}: editor.{field}");
        }
        let hash = editor["sha256"].as_str().unwrap();
        assert!(
            hash.len() == 64
                && hash
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
            "{name}: {hash}"
        );
        assert!(editor["dither"].is_string(), "{name}");
        assert!(record["editorDrawings"].is_array(), "{name}");
    }
}
