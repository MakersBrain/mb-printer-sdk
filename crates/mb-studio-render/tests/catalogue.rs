// SPDX-License-Identifier: AGPL-3.0-or-later
//! Story E1-08: every printer model and media preset in the valid v6 fixtures
//! is one that mb-printer-core's catalogue knows, and the check that says so
//! (`support/catalogue.rs`, which the v5 converter's tests will reuse) reports
//! an unknown model, an unknown preset and a preset without a model.
//!
//! Only the valid fixtures are read. Each invalid fixture differs from a valid
//! one under a single JSON pointer, which `schema.rs` enforces, and none of
//! those pointers is a printer model or a media preset, so they name the same
//! ids as the valid fixtures; most of them also do not deserialise.
//!
//! mb-printer-core is a dev-dependency by path only, which `cargo package`
//! drops from the archive, so `Cargo.toml` excludes this test and
//! `support/` from the archive as well.
#![cfg(feature = "model")]

#[path = "support/catalogue.rs"]
mod catalogue;

use std::fs;
use std::path::{Path, PathBuf};

use catalogue::unknown_catalogue_ids;
use mb_studio_render::model::StudioDocument;
use serde_json::{Value, json};

fn crate_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn read_json(path: &Path) -> Value {
    let text = fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("{} is not JSON: {error}", path.display()))
}

fn parse(document: Value, what: &str) -> StudioDocument {
    serde_json::from_value(document)
        .unwrap_or_else(|error| panic!("{what} does not deserialise: {error}"))
}

/// Every valid fixture, sorted, as JSON; an empty folder fails.
fn valid_fixtures() -> Vec<(String, Value)> {
    let folder = crate_path("fixtures/v6/valid");
    let mut paths: Vec<PathBuf> = fs::read_dir(&folder)
        .unwrap_or_else(|error| panic!("cannot list {}: {error}", folder.display()))
        .map(|entry| entry.expect("readable folder entry").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "{} has no fixtures", folder.display());
    paths
        .into_iter()
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, read_json(&path))
        })
        .collect()
}

/// The thermal label with its one profile's printer and media replaced.
fn thermal_label(printer: Value, media: Value) -> StudioDocument {
    let mut document = read_json(&crate_path("fixtures/v6/valid/label-thermal.json"));
    let profile = &mut document["outputs"][0];
    assert_eq!(profile["kind"], "thermal", "label-thermal's first output");
    profile["printer"] = printer;
    profile["media"] = media;
    parse(document, "the edited thermal label")
}

#[test]
fn every_model_and_preset_in_the_valid_fixtures_is_in_the_catalogue() {
    let mut problems = Vec::new();
    let (mut models, mut presets) = (0, 0);
    for (name, document) in valid_fixtures() {
        for profile in document["outputs"].as_array().into_iter().flatten() {
            models += usize::from(profile.pointer("/printer/model").is_some());
            presets += usize::from(profile.pointer("/media/preset").is_some());
        }
        let document = parse(document, &name);
        problems.extend(
            unknown_catalogue_ids(&document)
                .into_iter()
                .map(|problem| format!("{name}: {problem}")),
        );
    }
    assert_eq!(problems, Vec::<String>::new());
    // The check would pass vacuously if the fixtures named no model or preset.
    assert!(models > 0, "no valid fixture names a printer model");
    assert!(presets > 0, "no valid fixture names a media preset");
}

#[test]
fn a_known_model_and_one_of_its_presets_pass() {
    for (model, preset) in [("m110", "50x30"), ("ql-1110nwb", "62"), ("p12", "40x12")] {
        let document = thermal_label(json!({ "model": model }), json!({ "preset": preset }));
        assert_eq!(
            unknown_catalogue_ids(&document),
            Vec::<String>::new(),
            "{model} with {preset}"
        );
    }
}

#[test]
fn a_profile_without_model_or_preset_passes() {
    // A converted label names neither (E1-17), and a pdf profile has no printer.
    let document = thermal_label(json!({}), json!({}));
    assert_eq!(unknown_catalogue_ids(&document), Vec::<String>::new());
}

#[test]
fn an_unknown_model_is_reported() {
    let document = thermal_label(json!({ "model": "m999" }), json!({}));
    assert_eq!(
        unknown_catalogue_ids(&document),
        ["output o-m110: printer model \"m999\" is not in mb-printer-core's catalogue"]
    );
    // Its preset is not looked up: the model is the problem.
    let document = thermal_label(json!({ "model": "m999" }), json!({ "preset": "50x30" }));
    assert_eq!(unknown_catalogue_ids(&document).len(), 1);
}

#[test]
fn an_unknown_preset_is_reported() {
    let document = thermal_label(json!({ "model": "m110" }), json!({ "preset": "51x31" }));
    assert_eq!(
        unknown_catalogue_ids(&document),
        ["output o-m110: media preset \"51x31\" is not one that printer model \"m110\" can carry"]
    );
}

#[test]
fn a_preset_of_another_model_is_reported() {
    // 62 is a Brother DK roll, which the M110 cannot carry.
    let document = thermal_label(json!({ "model": "m110" }), json!({ "preset": "62" }));
    assert_eq!(unknown_catalogue_ids(&document).len(), 1);
}

#[test]
fn a_preset_without_a_model_is_reported() {
    let document = thermal_label(json!({}), json!({ "preset": "50x30" }));
    assert_eq!(
        unknown_catalogue_ids(&document),
        [
            "output o-m110: media preset \"50x30\" names no printer model, and preset ids belong to a model"
        ]
    );
}
