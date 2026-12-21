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
