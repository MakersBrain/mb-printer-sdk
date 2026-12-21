// SPDX-License-Identifier: AGPL-3.0-or-later
//! The v6 schema against the JSON Schema 2020-12 metaschema, and every v6
//! fixture against the schema. The files are this crate's copies of the
//! repository's `schema/studio-v6.schema.json` and `fixtures/v6/`, which CI
//! keeps identical, so the tests also run from the packaged crate.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

const DRAFT_2020_12: &str = "https://json-schema.org/draft/2020-12/schema";

fn crate_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn read_json(path: &Path) -> Value {
    let text = fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("{} is not JSON: {error}", path.display()))
}

fn schema() -> Value {
    read_json(&crate_path("schema/studio-v6.schema.json"))
}

fn validator() -> jsonschema::Validator {
    jsonschema::draft202012::options()
        // check-jsonschema asserts formats too; the schema uses date-time.
        .should_validate_formats(true)
        .build(&schema())
        .expect("the v6 schema compiles")
}

/// Every fixture in `fixtures/v6/<kind>/`, sorted. A file that is not JSON,
/// or an empty folder, fails the test, so no fixture is skipped silently.
fn fixtures(kind: &str) -> Vec<PathBuf> {
    let folder = crate_path(&format!("fixtures/v6/{kind}"));
    let mut paths: Vec<PathBuf> = fs::read_dir(&folder)
        .unwrap_or_else(|error| panic!("cannot list {}: {error}", folder.display()))
        .map(|entry| entry.expect("readable folder entry").path())
        .collect();
    paths.sort();
    for path in &paths {
        let is_json = path
            .extension()
            .is_some_and(|extension| extension == "json");
        assert!(
            path.is_file() && is_json,
            "{} is not a .json fixture",
            path.display()
        );
    }
    assert!(!paths.is_empty(), "{} has no fixtures", folder.display());
    paths
}

fn name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

#[test]
fn schema_passes_the_2020_12_metaschema() {
    let schema = schema();
    assert_eq!(schema["$schema"], DRAFT_2020_12);
    if let Err(error) = jsonschema::draft202012::meta::validate(&schema) {
        panic!("the v6 schema fails the 2020-12 metaschema: {error}");
    }
}

#[test]
fn valid_fixtures_validate() {
    let validator = validator();
    let failures: Vec<String> = fixtures("valid")
        .iter()
        .filter_map(|path| {
            let document = read_json(path);
            let errors: Vec<String> = validator
                .iter_errors(&document)
                .map(|error| format!("  {} at {}", error, error.instance_path))
                .collect();
            (!errors.is_empty()).then(|| format!("{}:\n{}", name(path), errors.join("\n")))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "valid fixtures rejected by the v6 schema:\n{}",
        failures.join("\n")
    );
}

#[test]
fn invalid_fixtures_are_rejected() {
    let validator = validator();
    let accepted: Vec<String> = fixtures("invalid")
        .iter()
        .filter(|path| validator.is_valid(&read_json(path)))
        .map(|path| name(path))
        .collect();
    assert!(
        accepted.is_empty(),
        "invalid fixtures accepted by the v6 schema: {}",
        accepted.join(", ")
    );
}

/// Each invalid fixture is a valid fixture with one change, so it tests the
/// constraint it is named after. A row names the fixture, the valid fixture
/// it was derived from, and the JSON pointer under which the one change
/// lies. Without this table, a later schema change could make a fixture fail
/// for an unrelated reason and stop testing its constraint unnoticed.
const DERIVED: &[(&str, &str, &str)] = &[
    (
        "box3d-depth-out-of-range.json",
        "leaflet-a5.json",
        "/pages/0/elements/4/generator/depth",
    ),
    (
        "box3d-vanishing-micrometres.json",
        "leaflet-a5.json",
        "/pages/0/elements/4/generator/vanishing/0",
    ),
    ("builtin-dejavu.json", "label-thermal.json", "/fonts/0"),
    (
        "constraint-min-width.json",
        "label-thermal.json",
        "/pages/0/elements/1/constraints",
    ),
    (
        "css-colour-name.json",
        "label-thermal.json",
        "/stories/0/runs/1/color",
    ),
    (
        "device-in-profile.json",
        "label-thermal.json",
        "/outputs/0/printer/transport",
    ),
    (
        "dippen-fixation-out-of-range.json",
        "sticker-print-and-cut.json",
        "/pages/0/elements/2/generator/fixation",
    ),
    (
        "dippen-mass-unscaled.json",
        "sticker-print-and-cut.json",
        "/pages/0/elements/2/generator/mass",
    ),
    (
        "dippen-negative-thinning.json",
        "sticker-print-and-cut.json",
        "/pages/0/elements/2/generator/thinning",
    ),
    (
        "fractional-micrometre.json",
        "label-thermal.json",
        "/pages/0/elements/2/transform/x",
    ),
    (
        "gradient-stop-opacity.json",
        "leaflet-a5.json",
        "/pages/0/elements/0/fill/stops/0/opacity",
    ),
    (
        "makersbrain-extension.json",
        "label-thermal.json",
        "/extensions",
    ),
    ("no-output-profile.json", "label-thermal.json", "/outputs"),
    (
        "output-empty-pages.json",
        "label-thermal.json",
        "/outputs/0/pages",
    ),
    (
        "raster-invert-in-profile.json",
        "label-thermal.json",
        "/outputs/0/raster/invert",
    ),
    (
        "raster-threshold-out-of-range.json",
        "label-thermal.json",
        "/outputs/0/raster/threshold",
    ),
    (
        "raster-unknown-dither.json",
        "label-thermal.json",
        "/outputs/0/raster/dither",
    ),
    (
        "story-without-font.json",
        "label-thermal.json",
        "/stories/0/defaults/font",
    ),
    (
        "swatch-with-alpha.json",
        "leaflet-a5.json",
        "/swatches/0/color",
    ),
    (
        "thermal-in-colour.json",
        "label-thermal.json",
        "/outputs/0/colour/space",
    ),
    (
        "thermal-without-dpi.json",
        "label-thermal.json",
        "/outputs/0/dpi",
    ),
    (
        "v5-style-shape-field.json",
        "label-thermal.json",
        "/pages/0/elements/0/fillColor",
    ),
    ("wrong-version.json", "label-thermal.json", "/version"),
];

/// The JSON pointers where `a` and `b` differ: a changed scalar, a member
/// present on one side only, a value of another type, or an array of another
/// length (reported at the array).
fn differences(a: &Value, b: &Value, pointer: &str, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            let mut keys: Vec<&String> = a.keys().chain(b.keys()).collect();
            keys.sort();
            keys.dedup();
            for key in keys {
                let escaped = key.replace('~', "~0").replace('/', "~1");
                let child = format!("{pointer}/{escaped}");
                match (a.get(key), b.get(key)) {
                    (Some(a), Some(b)) => differences(a, b, &child, out),
                    _ => out.push(child),
                }
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (index, (a, b)) in a.iter().zip(b).enumerate() {
                differences(a, b, &format!("{pointer}/{index}"), out);
            }
        }
        _ if a == b => {}
        _ => out.push(pointer.to_owned()),
    }
}

#[test]
fn each_invalid_fixture_is_one_change_to_a_valid_fixture() {
    let validator = validator();
    let on_disk: Vec<String> = fixtures("invalid").iter().map(|path| name(path)).collect();
    let mut in_table: Vec<String> = DERIVED.iter().map(|row| row.0.to_owned()).collect();
    in_table.sort();
    assert_eq!(
        on_disk, in_table,
        "every file in fixtures/v6/invalid needs exactly one row in DERIVED, and every row a file"
    );

    let mut problems = Vec::new();
    for &(fixture, base, prefix) in DERIVED {
        let base_document = read_json(&crate_path(&format!("fixtures/v6/valid/{base}")));
        let document = read_json(&crate_path(&format!("fixtures/v6/invalid/{fixture}")));
        if !validator.is_valid(&base_document) {
            problems.push(format!("{fixture}: its base {base} does not validate"));
        }
        let mut changed = Vec::new();
        differences(&base_document, &document, "", &mut changed);
        let outside: Vec<&String> = changed
            .iter()
            .filter(|pointer| *pointer != prefix && !pointer.starts_with(&format!("{prefix}/")))
            .collect();
        if changed.is_empty() {
            problems.push(format!("{fixture}: identical to {base}"));
        } else if !outside.is_empty() {
            problems.push(format!(
                "{fixture}: differs from {base} outside {prefix}, at {outside:?}"
            ));
        }
        if validator.is_valid(&document) {
            problems.push(format!("{fixture}: accepted by the v6 schema"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
