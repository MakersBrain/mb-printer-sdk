// SPDX-License-Identifier: AGPL-3.0-or-later
//! `model::validate` against the fixtures and against the acceptance criteria
//! of story E1-05: every valid fixture is accepted, every invalid one refused
//! (including those serde alone accepts), every rule and limit refuses a
//! schema-valid document with its code, and no error carries user data. The
//! files are this crate's copies of the repository's `fixtures/v6/`, which
//! CI keeps identical.
#![cfg(feature = "model")]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use mb_studio_render::model::{
    Container, DocumentLimits, ErrorCode, MAX_DOCUMENT_BYTES, MAX_ERRORS, ModelError,
    StudioDocument, parse_document_json, validate, validate_value,
};
use serde_json::{Value, json};

/// The string every user-chosen value of the marked fixtures holds.
const MARKER: &str = "USERDATA-7f3a";

fn crate_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn read_text(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&read_text(path))
        .unwrap_or_else(|error| panic!("{} is not JSON: {error}", path.display()))
}

/// Every `.json` file in `fixtures/v6/<kind>/`, sorted. Anything else in the
/// folder, or an empty folder, fails the test.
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

fn base() -> Value {
    read_json(&crate_path("fixtures/v6/marked/user-data.json"))
}

fn schema_validator() -> jsonschema::Validator {
    jsonschema::draft202012::options()
        .should_validate_formats(true)
        .build(&read_json(&crate_path("schema/studio-v6.schema.json")))
        .expect("the v6 schema compiles")
}

fn check(
    document: &Value,
    container: Container,
    limits: &DocumentLimits,
) -> Result<StudioDocument, Vec<ModelError>> {
    validate(serde_json::to_vec(document).unwrap(), container, limits)
}

fn codes(errors: &[ModelError]) -> BTreeSet<ErrorCode> {
    errors.iter().map(|error| error.code).collect()
}

/// Story E1-05: no error's code, message or details holds the marker, in
/// any form the error can be printed in.
fn assert_no_user_data(errors: &[ModelError], what: &str) {
    for error in errors {
        let printed = [
            error.code.as_str().to_string(),
            error.message.to_string(),
            error.details.field.clone().unwrap_or_default(),
            format!("{error}"),
            format!("{error:?}"),
        ];
        assert!(
            printed
                .iter()
                .all(|text| !text.contains(MARKER) && !text.contains("7f3a")),
            "{what}: an error carries user data: {error:?}"
        );
    }
}

/// A flat document as a package's `document.json`: without `dataBase64`.
fn as_package(document: &Value) -> Value {
    let mut document = document.clone();
    if let Some(resources) = document["resources"].as_array_mut() {
        for resource in resources {
            resource.as_object_mut().unwrap().remove("dataBase64");
        }
    }
    document
}

#[test]
fn valid_fixtures_are_accepted_flat_and_as_packages() {
    let limits = DocumentLimits::default();
    let mut documents: Vec<(String, Value)> = fixtures("valid")
        .iter()
        .map(|path| (name(path), read_json(path)))
        .collect();
    documents.push(("marked/user-data.json".into(), base()));
    for (fixture, document) in documents {
        let flat = check(&document, Container::Flat, &limits)
            .unwrap_or_else(|errors| panic!("{fixture} refused as a flat file: {errors:?}"));
        let expected: StudioDocument = serde_json::from_value(document.clone()).unwrap();
        assert_eq!(flat, expected, "{fixture}: validate returns the document");
        if let Err(errors) = check(&as_package(&document), Container::Package, &limits) {
            panic!("{fixture} without dataBase64 refused as a package: {errors:?}");
        }
    }
}

/// The invalid fixtures that serde alone accepts (`SERDE_ACCEPTS` in
/// `tests/model.rs`): validate refuses them through the schema.
const SERDE_ACCEPTS: &[&str] = &[
    "box3d-depth-out-of-range.json",
    "box3d-vanishing-micrometres.json",
    "dippen-fixation-out-of-range.json",
    "dippen-mass-unscaled.json",
    "dippen-negative-thinning.json",
    "makersbrain-extension.json",
    "no-output-profile.json",
    "output-empty-pages.json",
    "thermal-in-colour.json",
    "thermal-without-dpi.json",
];

#[test]
fn invalid_fixtures_are_refused_by_the_schema() {
    let limits = DocumentLimits::default();
    let invalid: Vec<String> = fixtures("invalid").iter().map(|path| name(path)).collect();
    assert_eq!(invalid.len(), 23);
    for fixture in SERDE_ACCEPTS {
        assert!(
            invalid.contains(&fixture.to_string()),
            "{fixture} is no longer a fixture"
        );
    }
    for fixture in &invalid {
        let text = read_text(&crate_path(&format!("fixtures/v6/invalid/{fixture}")));
        for container in [Container::Flat, Container::Package] {
            match validate(&text, container, &limits) {
                Ok(_) => panic!("{fixture} accepted as {container:?}"),
                Err(errors) => assert_eq!(
                    codes(&errors),
                    BTreeSet::from([ErrorCode::Schema]),
                    "{fixture} as {container:?}: {errors:?}"
                ),
            }
        }
    }
}

use ErrorCode::*;

/// Each fixture of `fixtures/v6/invalid-semantic/`: the JSON pointer under
/// which it differs from `fixtures/v6/marked/user-data.json`, the container
/// it is read as, and every code it is refused with. Where one change breaks
/// a second rule as a consequence (a frame that names a missing story also
/// leaves that story without a frame), both codes are listed.
const SEMANTIC: &[(&str, &str, Container, &[ErrorCode])] = &[
    (
        "continuous-fixed-without-length.json",
        "/outputs/0/media/continuous/fixedLength",
        Container::Flat,
        &[ContinuousLength],
    ),
    (
        "continuous-min-above-max.json",
        "/outputs/0/media/continuous/minLength",
        Container::Flat,
        &[ContinuousRange],
    ),
    (
        "data-derived-repeats-field.json",
        "/data/derived/0/name",
        Container::Flat,
        &[DataDuplicate],
    ),
    (
        "data-duplicate-field.json",
        "/data/fields/1/key",
        Container::Flat,
        &[DataDuplicate],
    ),
    (
        "data-unclosed-expression.json",
        "/pages/0/elements/4/data",
        Container::Flat,
        &[DataExpression],
    ),
    (
        "data-unknown-quantity-field.json",
        "/data/quantityField",
        Container::Flat,
        &[DataQuantityField],
    ),
    (
        "data-unknown-transform.json",
        "/data/derived/0/expression",
        Container::Flat,
        &[DataExpression],
    ),
    (
        "duplicate-element-id.json",
        "/pages/1/elements/1/id",
        Container::Flat,
        &[DuplicateId],
    ),
    (
        "duplicate-font-id.json",
        "/fonts/2/id",
        Container::Flat,
        &[DuplicateId],
    ),
    (
        "duplicate-output-id.json",
        "/outputs/1/id",
        Container::Flat,
        &[DuplicateId],
    ),
    (
        "duplicate-page-id.json",
        "/pages/1/id",
        Container::Flat,
        &[DuplicateId],
    ),
    (
        "duplicate-resource-hash.json",
        "/resources",
        Container::Flat,
        &[DuplicateId],
    ),
    (
        "duplicate-story-id.json",
        "/stories",
        Container::Flat,
        &[DuplicateId],
    ),
    (
        "duplicate-swatch-id.json",
        "/swatches/4/id",
        Container::Flat,
        &[DuplicateId],
    ),
    (
        "duplicate-zone-id.json",
        "/pages/1/zones/0/id",
        Container::Flat,
        &[DuplicateId],
    ),
    (
        "flat-resource-without-data.json",
        "/resources/1/dataBase64",
        Container::Flat,
        &[ResourceData],
    ),
    (
        "gradient-stops-decrease.json",
        "/pages/0/elements/3/fill/stops/2/offset",
        Container::Flat,
        &[GradientOrder],
    ),
    (
        "group-cycle.json",
        "/pages/0/elements/7/children",
        Container::Flat,
        &[GroupCycle],
    ),
    (
        "group-shared-child.json",
        "/pages/0/elements/9/children",
        Container::Flat,
        &[GroupShared],
    ),
    (
        "imposition-too-many-slots.json",
        "/outputs/1/imposition",
        Container::Flat,
        &[SheetSlots],
    ),
    (
        "media-preset-without-model.json",
        "/outputs/0/printer",
        Container::Flat,
        &[MediaPreset],
    ),
    (
        "package-resource-with-data.json",
        "/resources/0/dataBase64",
        Container::Package,
        &[ResourceData],
    ),
    (
        "printable-bounds-outside-page.json",
        "/outputs/0/media/printableBounds",
        Container::Flat,
        &[Bounds],
    ),
    (
        "reference-default-output.json",
        "/defaultOutput",
        Container::Flat,
        &[Reference],
    ),
    (
        "reference-font-resource.json",
        "/fonts/0/source/resource",
        Container::Flat,
        &[Reference],
    ),
    (
        "reference-frame-story.json",
        "/pages/1/elements/0/story",
        Container::Flat,
        &[Reference, StoryFrame],
    ),
    (
        "reference-group-child-on-other-page.json",
        "/pages/0/elements/9/children/0",
        Container::Flat,
        &[Reference],
    ),
    (
        "reference-image-resource.json",
        "/pages/0/elements/2/resource",
        Container::Flat,
        &[Reference],
    ),
    (
        "reference-output-page.json",
        "/outputs/0/pages/0",
        Container::Flat,
        &[Reference],
    ),
    (
        "reference-run-font.json",
        "/stories/0/runs/0/font",
        Container::Flat,
        &[Reference],
    ),
    (
        "reference-swatch.json",
        "/pages/0/elements/3/fill/stops/0/color/swatch",
        Container::Flat,
        &[Reference],
    ),
    (
        "reference-text-path-not-a-path.json",
        "/pages/0/elements/0/path/element",
        Container::Flat,
        &[Reference],
    ),
    (
        "reference-zone-clone-on-other-page.json",
        "/pages/0/zones/1/cloneOf",
        Container::Flat,
        &[Reference],
    ),
    (
        "reference-zone-on-other-page.json",
        "/pages/0/elements/2/constraints/zone",
        Container::Flat,
        &[Reference],
    ),
    (
        "resource-data-not-base64.json",
        "/resources/0/dataBase64",
        Container::Flat,
        &[ResourceData],
    ),
    (
        "resource-hash-mismatch.json",
        "/resources/1/dataBase64",
        Container::Flat,
        &[ResourceHash],
    ),
    (
        "resource-length-mismatch.json",
        "/resources/1/byteLength",
        Container::Flat,
        &[ResourceLength],
    ),
    (
        "resource-media-font.json",
        "/resources/0/mediaType",
        Container::Flat,
        &[ResourceMedia],
    ),
    (
        "resource-media-mismatch.json",
        "/resources/1/mediaType",
        Container::Flat,
        &[ResourceMedia],
    ),
    (
        "resource-media-svg.json",
        "/pages/0/elements/2/type",
        Container::Flat,
        &[ResourceMedia],
    ),
    (
        "spot-duplicate.json",
        "/swatches/2/spot/name",
        Container::Flat,
        &[SpotDuplicate],
    ),
    (
        "story-in-two-frames.json",
        "/pages/1/elements/0/story",
        Container::Flat,
        &[StoryFrame],
    ),
    (
        "story-runs-do-not-join.json",
        "/stories/0/runs/0/text",
        Container::Flat,
        &[StoryRuns],
    ),
    (
        "story-threaded-frames.json",
        "/stories/1/frames",
        Container::Flat,
        &[StoryThreading],
    ),
    (
        "story-too-many-paragraphs.json",
        "/stories/0/paragraphs",
        Container::Flat,
        &[StoryParagraphs],
    ),
    (
        "zone-clone-cycle.json",
        "/pages/0/zones/0/cloneOf",
        Container::Flat,
        &[ZoneCycle],
    ),
    (
        "zone-outside-page.json",
        "/pages/0/zones/0/bounds/x",
        Container::Flat,
        &[Bounds],
    ),
];

/// The JSON pointers where `a` and `b` differ: a changed scalar, a member
/// present on one side only, a value of another type, or an array of another
/// length (reported at the array). As in `tests/schema.rs`.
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
fn each_semantic_fixture_breaks_its_rule_and_nothing_else() {
    let on_disk: Vec<String> = fixtures("invalid-semantic")
        .iter()
        .map(|path| name(path))
        .collect();
    let in_table: Vec<String> = SEMANTIC.iter().map(|row| row.0.to_owned()).collect();
    assert_eq!(
        on_disk, in_table,
        "every file in fixtures/v6/invalid-semantic needs exactly one row in SEMANTIC, in name order"
    );

    let validator = schema_validator();
    let base = base();
    let limits = DocumentLimits::default();
    let mut problems = Vec::new();
    for &(fixture, prefix, container, expected) in SEMANTIC {
        let document = read_json(&crate_path(&format!(
            "fixtures/v6/invalid-semantic/{fixture}"
        )));
        if !validator.is_valid(&document) {
            problems.push(format!("{fixture}: not schema-valid"));
        }
        let mut changed = Vec::new();
        differences(&base, &document, "", &mut changed);
        let outside: Vec<&String> = changed
            .iter()
            .filter(|pointer| *pointer != prefix && !pointer.starts_with(&format!("{prefix}/")))
            .collect();
        if changed.is_empty() {
            problems.push(format!("{fixture}: identical to the marked base"));
        } else if !outside.is_empty() {
            problems.push(format!(
                "{fixture}: differs from the base outside {prefix}, at {outside:?}"
            ));
        }
        match check(&document, container, &limits) {
            Ok(_) => problems.push(format!("{fixture}: accepted as {container:?}")),
            Err(errors) => {
                let expected: BTreeSet<ErrorCode> = expected.iter().copied().collect();
                if codes(&errors) != expected {
                    problems.push(format!(
                        "{fixture}: refused with {errors:?}, expected {expected:?}"
                    ));
                }
                assert_no_user_data(&errors, fixture);
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Rule 7 has a fixture for each container, and every code of rules 1 to 9
/// has at least one fixture.
#[test]
fn every_rule_code_has_a_fixture() {
    let containers: BTreeSet<_> = SEMANTIC
        .iter()
        .filter(|row| row.3.contains(&ResourceData))
        .map(|row| format!("{:?}", row.2))
        .collect();
    assert_eq!(
        containers,
        BTreeSet::from(["Flat".to_string(), "Package".to_string()])
    );
    let not_rules = [
        TooLarge,
        NotJson,
        TooManyPages,
        TooManyElements,
        TooManyResources,
        ResourceTooLarge,
        Schema,
        Model,
    ];
    let covered: BTreeSet<ErrorCode> = SEMANTIC
        .iter()
        .flat_map(|row| row.3.iter().copied())
        .collect();
    let missing: Vec<&ErrorCode> = ErrorCode::ALL
        .iter()
        .filter(|code| !not_rules.contains(code) && !covered.contains(code))
        .collect();
    assert!(missing.is_empty(), "no fixture for {missing:?}");
}

/// The marked base holds the marker in every id, title, text, field name,
/// field value and resource byte, so a fixture derived from it tests that
/// errors carry none of them. The exceptions are values the schema fixes:
/// enumerations, colours, dates, hashes, media types and base64.
#[test]
fn the_marked_base_marks_every_user_value() {
    const FIXED: &[&str] = &[
        "format",
        "createdAt",
        "modifiedAt",
        "type",
        "kind",
        "color",
        "overflow",
        "symbology",
        "errorCorrection",
        "mediaType",
        "sha256",
        "resource",
        "dataBase64",
        "space",
        "style",
        "builtin",
        "align",
        "role",
        "lengthMode",
        "source",
        "errorCorrection",
    ];
    fn walk(value: &Value, key: &str, user_keys: bool, unmarked: &mut Vec<String>) {
        match value {
            Value::String(text) if !FIXED.contains(&key) && !text.contains(MARKER) => {
                unmarked.push(format!("{key}: {text}"));
            }
            Value::Array(items) => items
                .iter()
                .for_each(|item| walk(item, key, false, unmarked)),
            Value::Object(members) => {
                for (member, child) in members {
                    if user_keys && !member.contains(MARKER) {
                        unmarked.push(format!("key {member}"));
                    }
                    let below = matches!(member.as_str(), "extensions" | "records")
                        || (user_keys && key == "extensions");
                    walk(child, member, below, unmarked);
                }
            }
            _ => {}
        }
    }
    let base = base();
    let mut unmarked = Vec::new();
    walk(&base, "", false, &mut unmarked);
    assert!(
        unmarked.is_empty(),
        "values without the marker: {unmarked:?}"
    );
    use base64::Engine as _;
    for resource in base["resources"].as_array().unwrap() {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(resource["dataBase64"].as_str().unwrap())
            .unwrap();
        assert!(String::from_utf8_lossy(&bytes).contains(MARKER));
    }
}

#[test]
fn default_limits_are_the_x3_numbers() {
    let limits = DocumentLimits::default();
    assert_eq!(limits.max_input_bytes, 16 * 1024 * 1024);
    assert_eq!(limits.max_pages, 200);
    assert_eq!(limits.max_elements, 10_000);
    assert_eq!(limits.max_resources, 1_000);
    assert_eq!(limits.max_resource_bytes, 52_428_800);
}

/// The base padded with spaces to `size` bytes.
fn padded(size: usize) -> Vec<u8> {
    let mut bytes = serde_json::to_vec(&base()).unwrap();
    assert!(bytes.len() <= size);
    bytes.resize(size, b' ');
    bytes
}

#[test]
fn the_input_size_is_bounded_before_parsing() {
    let limits = DocumentLimits::default();
    for container in [Container::Flat, Container::Package] {
        let at_limit = if container == Container::Flat {
            padded(limits.max_input_bytes)
        } else {
            let mut bytes = serde_json::to_vec(&as_package(&base())).unwrap();
            bytes.resize(limits.max_input_bytes, b' ');
            bytes
        };
        assert!(
            validate(&at_limit, container, &limits).is_ok(),
            "{container:?} at the limit"
        );
        let mut over = at_limit;
        over.push(b' ');
        let errors = validate(&over, container, &limits).unwrap_err();
        assert_eq!(codes(&errors), BTreeSet::from([TooLarge]));
        assert_eq!(errors.len(), 1);
        assert_no_user_data(&errors, "too large");
        if container == Container::Flat {
            assert!(
                errors[0].message.contains("package"),
                "{}",
                errors[0].message
            );
        }
    }
    // Not parsed at all: an input over the limit is refused even when it is
    // not JSON.
    let errors = validate(
        vec![b'{'; 101],
        Container::Flat,
        &limits_with(|l| l.max_input_bytes = 100),
    )
    .unwrap_err();
    assert_eq!(codes(&errors), BTreeSet::from([TooLarge]));
}

fn limits_with(change: impl FnOnce(&mut DocumentLimits)) -> DocumentLimits {
    let mut limits = DocumentLimits::default();
    change(&mut limits);
    limits
}

fn assert_refused(document: &Value, limits: &DocumentLimits, expected: ErrorCode, what: &str) {
    let errors = check(document, Container::Flat, limits)
        .err()
        .unwrap_or_else(|| panic!("{what}: accepted"));
    assert_eq!(
        codes(&errors),
        BTreeSet::from([expected]),
        "{what}: {errors:?}"
    );
    assert_no_user_data(&errors, what);
}

#[test]
fn the_page_limit() {
    let base = base();
    assert!(base["pages"].as_array().unwrap().len() == 2);
    assert_refused(
        &base,
        &limits_with(|l| l.max_pages = 1),
        TooManyPages,
        "two pages, one allowed",
    );
    // 201 pages also break the schema's cap, but the limit is checked first.
    let mut document = base.clone();
    let page = document["pages"][1].clone();
    let pages = document["pages"].as_array_mut().unwrap();
    while pages.len() < 201 {
        let mut copy = page.clone();
        copy["id"] = json!(format!("{MARKER}-page-{}", pages.len()));
        pages.push(copy);
    }
    assert_refused(
        &document,
        &DocumentLimits::default(),
        TooManyPages,
        "201 pages",
    );
}

/// The base with rectangles added to its second page until the document has
/// `total` elements.
fn with_elements(total: usize) -> Value {
    let mut document = base();
    let existing: usize = document["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|page| page["elements"].as_array().unwrap().len())
        .sum();
    let elements = document["pages"][1]["elements"].as_array_mut().unwrap();
    for index in existing..total {
        elements.push(json!({
            "id": format!("{MARKER}-element-{index}"),
            "type": "rectangle",
            "transform": {"x": 0, "y": 0, "width": 1000, "height": 1000},
        }));
    }
    document
}

#[test]
fn the_element_limit_counts_every_page() {
    let limits = DocumentLimits::default();
    let at_limit = with_elements(10_000);
    assert!(check(&at_limit, Container::Flat, &limits).is_ok());
    let over = with_elements(10_001);
    assert!(
        schema_validator().is_valid(&over),
        "10,001 elements on two pages are schema-valid"
    );
    assert_refused(&over, &limits, TooManyElements, "10,001 elements");
}

/// The base with resources added until it has `total`, each a few marked
/// bytes with their hash and length.
fn with_resources(total: usize) -> Value {
    use base64::Engine as _;
    use sha2::Digest as _;
    let mut document = base();
    let resources = document["resources"].as_array_mut().unwrap();
    for index in resources.len()..total {
        let bytes = format!("{MARKER} resource {index}").into_bytes();
        resources.push(json!({
            "sha256": format!("{:x}", sha2::Sha256::digest(&bytes)),
            "mediaType": "application/octet-stream",
            "byteLength": bytes.len(),
            "dataBase64": base64::engine::general_purpose::STANDARD.encode(&bytes),
        }));
    }
    document
}

#[test]
fn the_resource_limits() {
    let limits = DocumentLimits::default();
    assert!(check(&with_resources(1_000), Container::Flat, &limits).is_ok());
    let over = with_resources(1_001);
    assert!(
        schema_validator().is_valid(&over),
        "1,001 resources are schema-valid"
    );
    assert_refused(&over, &limits, TooManyResources, "1,001 resources");

    // Per resource: the base's font is 46 bytes.
    let base = base();
    let font = base["resources"][0]["byteLength"].as_u64().unwrap();
    assert_refused(
        &base,
        &limits_with(|l| l.max_resource_bytes = font - 1),
        ResourceTooLarge,
        "a resource one byte over a lowered limit",
    );
    // Over 50 MiB also breaks the schema's maximum, but the limit is checked
    // first.
    let mut document = base.clone();
    document["resources"][0]["byteLength"] = json!(52_428_801);
    assert_refused(
        &document,
        &limits,
        ResourceTooLarge,
        "a 50 MiB + 1 resource",
    );
}

/// `document` with its data column `from` renamed `to` in every place the
/// marked base names it: a field key, a derived name, the quantity field and
/// the record keys.
fn rename_column(document: &mut Value, from: &str, to: &str) {
    let data = &mut document["data"];
    for field in data["fields"].as_array_mut().unwrap() {
        if field["key"] == from {
            field["key"] = json!(to);
        }
    }
    for derived in data["derived"].as_array_mut().unwrap() {
        if derived["name"] == from {
            derived["name"] = json!(to);
        }
    }
    if data["quantityField"] == from {
        data["quantityField"] = json!(to);
    }
    for record in data["records"].as_array_mut().unwrap() {
        let record = record.as_object_mut().unwrap();
        if let Some(value) = record.remove(from) {
            record.insert(to.to_owned(), value);
        }
    }
}

/// The marker padded to `length` characters, the last of them outside the
/// Basic Multilingual Plane, so the bound counts characters, not bytes or
/// UTF-16 units.
fn marked_name(length: usize) -> String {
    let mut name = MARKER.to_owned();
    while name.chars().count() < length - 1 {
        name.push('k');
    }
    name.push('𝄞');
    name
}

/// S11 and S13 of the stories' Appendix C.4: `printer.density` is 1 to 8, as
/// `protocol::plan` of mb-printer-core accepts, and a field key, a derived
/// name and the quantity field may have 1,024 characters. Both schema
/// checkers agree on each verdict.
#[test]
fn the_density_and_data_name_bounds() {
    let limits = DocumentLimits::default();
    let validator = schema_validator();
    let verdict = |document: &Value, what: &str| -> bool {
        let accepted = match check(document, Container::Flat, &limits) {
            Ok(_) => true,
            Err(errors) => {
                assert_eq!(
                    codes(&errors),
                    BTreeSet::from([Schema]),
                    "{what}: {errors:?}"
                );
                assert_no_user_data(&errors, what);
                false
            }
        };
        assert_eq!(accepted, validator.is_valid(document), "{what}");
        accepted
    };

    for (density, accepted) in [(0, false), (1, true), (8, true), (9, false), (15, false)] {
        let mut document = base();
        assert_eq!(
            document["outputs"][0]["printer"]["model"],
            json!(format!("{MARKER}-model"))
        );
        document["outputs"][0]["printer"]["density"] = json!(density);
        assert_eq!(
            verdict(&document, &format!("density {density}")),
            accepted,
            "density {density}"
        );
    }

    for (column, place) in [
        (
            format!("{MARKER}-copies"),
            "a field key and the quantity field",
        ),
        (format!("{MARKER}-label"), "a derived name"),
    ] {
        for (length, accepted) in [(128, true), (129, true), (1024, true), (1025, false)] {
            let mut document = base();
            rename_column(&mut document, &column, &marked_name(length));
            assert_ne!(document, base(), "{place}");
            let what = format!("{place} of {length} characters");
            assert_eq!(verdict(&document, &what), accepted, "{what}");
        }
    }
}

/// An integer written with a zero fraction passes the schema; validate reads
/// it as the integer, where serde alone would refuse it.
#[test]
fn integers_written_as_floats_are_accepted() {
    let limits = DocumentLimits::default();
    let base = base();
    let expected = check(&base, Container::Flat, &limits).unwrap();
    let text = serde_json::to_string(&base).unwrap();
    for (from, to) in [
        ("\"width\":100000", "\"width\":100000.0"),
        ("\"width\":100000", "\"width\":1e5"),
        ("\"dpi\":203", "\"dpi\":2.03E2"),
        ("\"values\":[0,1]", "\"values\":[0.0,1.0]"),
    ] {
        assert!(text.contains(from), "{from}");
        let changed = text.replace(from, to);
        assert!(
            serde_json::from_str::<StudioDocument>(&changed).is_err()
                || from.starts_with("\"values")
        );
        let document = validate(&changed, Container::Flat, &limits)
            .unwrap_or_else(|errors| panic!("{to} refused: {errors:?}"));
        assert_eq!(document, expected, "{to}");
    }
    // A real fraction stays one, and the schema refuses it.
    let errors = validate(
        text.replacen("\"width\":100000", "\"width\":100000.5", 1),
        Container::Flat,
        &limits,
    )
    .unwrap_err();
    assert_eq!(codes(&errors), BTreeSet::from([Schema]));
}

#[test]
fn input_that_is_not_json_is_refused() {
    let limits = DocumentLimits::default();
    for input in [
        &b"{"[..],
        b"\xff\xfe",
        b"",
        b"{\"title\": \"USERDATA-7f3a\"",
    ] {
        let errors = validate(input, Container::Flat, &limits).unwrap_err();
        assert_eq!(codes(&errors), BTreeSet::from([NotJson]));
        assert_no_user_data(&errors, "not JSON");
    }
}

/// jsonschema's own messages quote values, keys and enumerations; validate
/// keeps none of them, and its pointers stop at keys the user chose.
#[test]
fn schema_errors_carry_no_user_data() {
    let mut document = base();
    document["title"] = json!(format!("{MARKER}{}", "x".repeat(300)));
    document["pages"][0]["elements"][4]["symbology"] = json!(MARKER);
    document["pages"][0]["elements"][5][MARKER] = json!(MARKER);
    document["pages"][0]["elements"][6]["id"] = json!(format!("{MARKER} with spaces"));
    document["extensions"][format!("makersbrain.{MARKER}:x")] = json!(MARKER);
    document["data"]["records"][0][MARKER] = json!(MARKER.repeat(6000));
    document["fonts"][0]["family"] = json!(42);
    document["stories"][1]
        .as_object_mut()
        .unwrap()
        .remove("text");
    let errors = check(&document, Container::Flat, &DocumentLimits::default()).unwrap_err();
    assert_eq!(codes(&errors), BTreeSet::from([Schema]));
    assert_no_user_data(&errors, "schema errors");
    let fields: BTreeSet<&str> = errors
        .iter()
        .filter_map(|e| e.details.field.as_deref())
        .collect();
    for expected in [
        "/title",
        "/pages/0/elements/4",
        "/pages/0/elements/5",
        "/pages/0/elements/6/id",
        "/extensions",
        "/data/records/0",
        "/fonts/0/family",
        "/stories/1/text",
    ] {
        assert!(
            fields.contains(expected),
            "no error at {expected}: {errors:?}"
        );
    }
    let pages: BTreeSet<Option<usize>> = errors.iter().map(|e| e.details.page).collect();
    assert!(pages.contains(&Some(0)) && pages.contains(&None));
}

#[test]
fn at_most_max_errors_are_returned() {
    let mut document = with_elements(1_000);
    for element in document["pages"][1]["elements"].as_array_mut().unwrap() {
        element["id"] = json!(format!("{MARKER}-same"));
    }
    let errors = check(&document, Container::Flat, &DocumentLimits::default()).unwrap_err();
    assert_eq!(errors.len(), MAX_ERRORS);
    assert_eq!(codes(&errors), BTreeSet::from([DuplicateId]));
}

#[test]
fn every_code_is_namespaced_and_distinct() {
    let names: BTreeSet<&str> = ErrorCode::ALL.iter().map(|code| code.as_str()).collect();
    assert_eq!(names.len(), ErrorCode::ALL.len());
    assert!(names.iter().all(|name| name.starts_with("document.")));
}

/// Cycles of one and of three groups, and a zone that clones itself.
#[test]
fn cycles_of_any_length_are_found() {
    let limits = DocumentLimits::default();
    let id = |name: &str| json!(format!("{MARKER}-{name}"));
    let mut self_group = base();
    self_group["pages"][0]["elements"][9]["children"] = json!([id("badge")]);
    let mut three_groups = base();
    three_groups["pages"][0]["elements"][7]["children"] =
        json!([id("band"), id("dot"), id("badge")]);
    three_groups["pages"][0]["elements"][9]["children"] = json!([id("outer")]);
    for (what, document) in [
        ("a group in itself", self_group),
        ("three groups", three_groups),
    ] {
        assert!(schema_validator().is_valid(&document));
        let errors = check(&document, Container::Flat, &limits).unwrap_err();
        assert_eq!(
            codes(&errors),
            BTreeSet::from([GroupCycle]),
            "{what}: {errors:?}"
        );
        assert_eq!(errors.len(), 1, "{what}: one cycle, one error");
    }
    let mut self_zone = base();
    self_zone["pages"][0]["zones"][0]["cloneOf"] = id("z1");
    let errors = check(&self_zone, Container::Flat, &limits).unwrap_err();
    assert_eq!(codes(&errors), BTreeSet::from([ZoneCycle]), "{errors:?}");
    assert_eq!(
        errors[0].details.field.as_deref(),
        Some("/pages/0/zones/0/cloneOf")
    );
    assert_eq!(errors[0].details.page, Some(0));
}

/// The JSON is read as I-JSON (RFC 7493) wants, as the package contract's
/// reader does: of members with the same name the last one counts, integral
/// floats are integers, and a byte order mark, a lone surrogate and a number
/// no `f64` holds are refused.
#[test]
fn json_is_read_as_i_json() {
    let limits = DocumentLimits::default();
    let text = serde_json::to_string(&base()).unwrap();
    let title =
        |document: &StudioDocument| serde_json::to_value(document).unwrap()["title"].clone();

    // Duplicate members: the last wins, even where the first is invalid.
    let first = text.replacen('{', &format!("{{\"title\":\"{MARKER} first\","), 1);
    let document = validate(&first, Container::Flat, &limits).unwrap();
    assert_eq!(title(&document), base()["title"], "the later title wins");
    let last = format!("{},\"title\":\"{MARKER} last\"}}", &text[..text.len() - 1]);
    let document = validate(&last, Container::Flat, &limits).unwrap();
    assert_eq!(title(&document), json!(format!("{MARKER} last")));
    assert!(text.contains("\"symbology\":\"code128\""));
    let shadowed = text.replace(
        "\"symbology\":\"code128\"",
        &format!("\"symbology\":\"{MARKER}\",\"symbology\":\"code128\""),
    );
    assert!(validate(&shadowed, Container::Flat, &limits).is_ok());

    // Integral floats are integers, `version` included.
    let expected = validate(&text, Container::Flat, &limits).unwrap();
    for (from, to) in [
        ("\"version\":6", "\"version\":6.0"),
        ("\"height\":50000", "\"height\":5e4"),
    ] {
        assert!(text.contains(from), "{from}");
        let document = validate(text.replace(from, to), Container::Flat, &limits)
            .unwrap_or_else(|errors| panic!("{to} refused: {errors:?}"));
        assert_eq!(document, expected, "{to}");
    }

    // Refused before the schema runs.
    let refused = [
        ("a byte order mark", format!("\u{feff}{text}")),
        (
            "a lone surrogate",
            text.replacen(&format!("\"{MARKER} title\""), "\"\\ud800\"", 1),
        ),
        (
            "a number no f64 holds",
            text.replacen("\"height\":50000", "\"height\":1e400", 1),
        ),
        (
            "NaN",
            text.replacen("\"height\":50000", "\"height\":NaN", 1),
        ),
    ];
    for (what, input) in refused {
        assert_ne!(input, text, "{what}: the input did not change");
        let errors = validate(&input, Container::Flat, &limits).unwrap_err();
        assert_eq!(
            codes(&errors),
            BTreeSet::from([NotJson]),
            "{what}: {errors:?}"
        );
        assert_no_user_data(&errors, what);
    }
}

/// Rule P13 of `schema/studio-package.md`: an integer, or a number with no
/// fractional part as a double, outside plus or minus 2^53 - 1 is not
/// I-JSON. `previewRecord` has no maximum, so only this refuses them.
#[test]
fn integers_beyond_two_to_the_53_are_refused() {
    let limits = DocumentLimits::default();
    let mut document = base();
    document["data"]["previewRecord"] = json!(0);
    let text = serde_json::to_string(&document).unwrap();
    assert!(text.contains("\"previewRecord\":0"));
    let with = |number: &str| {
        text.replace(
            "\"previewRecord\":0",
            &format!("\"previewRecord\":{number}"),
        )
    };
    for accepted in ["9007199254740991", "9007199254740991.0", "1e15"] {
        validate(with(accepted), Container::Flat, &limits)
            .unwrap_or_else(|errors| panic!("{accepted}: {errors:?}"));
    }
    for refused in [
        "9007199254740992",
        "9007199254740993",
        "9007199254740992.5",
        "1e17",
        "1e19",
        "1e23",
        "9223372036854775807",
        "18446744073709551615",
    ] {
        let errors = validate(with(refused), Container::Flat, &limits).unwrap_err();
        assert_eq!(codes(&errors), BTreeSet::from([NotJson]), "{refused}");
        assert!(
            parse_document_json(with(refused).as_bytes()).is_err(),
            "{refused}"
        );
    }
}

/// `validate` is `parse_document_json` then `validate_value`, and
/// `validate_value` holds a value read some other way to the same numbers.
#[test]
fn validate_is_its_two_public_halves() {
    let limits = DocumentLimits::default();
    for path in fixtures("valid").iter().chain(&fixtures("invalid")) {
        let bytes = fs::read(path).unwrap();
        let whole = validate(&bytes, Container::Flat, &limits);
        let halves = parse_document_json(&bytes)
            .map_err(|error| vec![error])
            .and_then(|value| validate_value(value, Container::Flat, &limits));
        assert_eq!(whole, halves, "{}", name(path));
    }
    let value: Value = serde_json::from_str("{\"format\": 1e19}").unwrap();
    let errors = validate_value(value, Container::Flat, &limits).unwrap_err();
    assert_eq!(codes(&errors), BTreeSet::from([NotJson]));
}

#[test]
fn the_document_cap_is_one_public_constant() {
    assert_eq!(MAX_DOCUMENT_BYTES, 16 * 1024 * 1024);
    assert_eq!(
        DocumentLimits::default().max_input_bytes,
        MAX_DOCUMENT_BYTES
    );
}
