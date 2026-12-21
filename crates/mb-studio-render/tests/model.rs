// SPDX-License-Identifier: AGPL-3.0-or-later
//! The generated v6 types against the fixtures and against the acceptance
//! criteria of story E1-04: every valid fixture survives a round trip,
//! `Element` is tagged by `type`, and the generated file holds no
//! `serde_json::Value` outside `extensions`, no `HashMap`, no builder and no
//! standalone element type. The files are this crate's copies of the
//! repository's schema and fixtures, which CI keeps identical.
#![cfg(feature = "model")]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use mb_studio_render::model::StudioDocument;
use serde_json::{Map, Value};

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

/// Every fixture in `fixtures/v6/<kind>/`, sorted; an empty folder fails.
fn fixtures(kind: &str) -> Vec<PathBuf> {
    let folder = crate_path(&format!("fixtures/v6/{kind}"));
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
}

fn name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

fn parse(document: Value, what: &str) -> StudioDocument {
    serde_json::from_value(document)
        .unwrap_or_else(|error| panic!("{what} does not deserialise: {error}"))
}

fn validator() -> jsonschema::Validator {
    jsonschema::draft202012::options()
        .should_validate_formats(true)
        .build(&read_json(&crate_path("schema/studio-v6.schema.json")))
        .expect("the v6 schema compiles")
}

/// The schema of `node` with any local `$ref` followed.
fn resolve<'a>(schema: &'a Value, node: &'a Value) -> &'a Value {
    match node.get("$ref").and_then(Value::as_str) {
        Some(reference) => {
            let name = reference
                .strip_prefix("#/$defs/")
                .unwrap_or_else(|| panic!("{reference} is not a local definition"));
            resolve(schema, &schema["$defs"][name])
        }
        None => node,
    }
}

/// The property schemas and required names that apply to `instance`, an
/// object valid under `node`: the `properties` of `node` and its `allOf`
/// members, and of the `oneOf` variant `instance` matches.
fn object_shape(
    schema: &Value,
    node: &Value,
    instance: &Map<String, Value>,
) -> (Map<String, Value>, Vec<String>) {
    let node = resolve(schema, node);
    let mut properties = node["properties"].as_object().cloned().unwrap_or_default();
    let mut required: Vec<String> = node["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|name| name.as_str().map(str::to_string))
        .collect();
    for member in node["allOf"].as_array().into_iter().flatten() {
        let (member_properties, member_required) = object_shape(schema, member, instance);
        properties.extend(member_properties);
        required.extend(member_required);
    }
    if let Some(variants) = node["oneOf"].as_array() {
        let matching: Vec<_> = variants
            .iter()
            .map(|variant| object_shape(schema, variant, instance))
            .filter(|(properties, required)| {
                required.iter().all(|name| instance.contains_key(name))
                    && instance.iter().all(|(key, value)| {
                        properties.get(key).is_some_and(|property| {
                            let property = resolve(schema, property);
                            let allowed = property
                                .get("const")
                                .map(|constant| vec![constant.clone()])
                                .or_else(|| property["enum"].as_array().cloned());
                            allowed.is_none_or(|allowed| allowed.contains(value))
                        })
                    })
            })
            .collect();
        assert_eq!(matching.len(), 1, "{instance:?} does not match one variant");
        let (variant_properties, variant_required) = matching.into_iter().next().unwrap();
        properties.extend(variant_properties);
        required.extend(variant_required);
    }
    (properties, required)
}

/// The schema of the value under `key` of an object valid under `node`.
fn property_schema(
    schema: &Value,
    node: &Value,
    instance: &Map<String, Value>,
    key: &str,
) -> Value {
    let (properties, _) = object_shape(schema, node, instance);
    properties
        .get(key)
        .cloned()
        .or_else(|| resolve(schema, node).get("additionalProperties").cloned())
        .unwrap_or(Value::Bool(true))
}

/// The `default` of a property schema, on the property or on the
/// definition it references.
fn default_of<'a>(schema: &'a Value, property: &'a Value) -> Option<&'a Value> {
    property
        .get("default")
        .or_else(|| resolve(schema, property).get("default"))
}

fn same_number(first: &Value, second: &Value) -> bool {
    match (first, second) {
        (Value::Number(first), Value::Number(second)) => first.as_f64() == second.as_f64(),
        _ => first == second,
    }
}

/// Asserts that `written`, the document serde wrote back, keeps everything
/// `original` holds, where `node` is the schema both are valid under. Serde
/// may only:
///
/// - add a key the original left out, with the schema's `default` for it;
/// - leave out an empty array or object whose schema `default` is that empty
///   value, or an array whose schema allows no items (the Z command's
///   `values`);
/// - write a number in another notation: a path coordinate read as `1` is
///   written as `1.0`.
fn assert_kept(schema: &Value, node: &Value, original: &Value, written: &Value, at: &str) {
    match (original, written) {
        (Value::Object(original), Value::Object(written)) => {
            for (key, value) in original {
                let at = format!("{at}/{key}");
                let property = property_schema(schema, node, original, key);
                match written.get(key) {
                    Some(kept) => assert_kept(schema, &property, value, kept, &at),
                    None => {
                        let empty = value.as_array().is_some_and(Vec::is_empty)
                            || value.as_object().is_some_and(Map::is_empty);
                        let defaulted = default_of(schema, &property) == Some(value);
                        let no_items = resolve(schema, &property)["maxItems"] == 0;
                        assert!(
                            empty && (defaulted || no_items),
                            "{at} was lost on the way through the types"
                        );
                    }
                }
            }
            for (key, value) in written {
                if original.contains_key(key) {
                    continue;
                }
                let at = format!("{at}/{key}");
                let property = property_schema(schema, node, original, key);
                assert!(
                    default_of(schema, &property)
                        .is_some_and(|default| same_number(default, value)),
                    "{at} was added with {value}, which is not the schema's default"
                );
            }
        }
        (Value::Array(original), Value::Array(written)) => {
            assert_eq!(original.len(), written.len(), "{at} changed length");
            let items = resolve(schema, node)
                .get("items")
                .cloned()
                .unwrap_or(Value::Bool(true));
            for (index, (value, kept)) in original.iter().zip(written).enumerate() {
                assert_kept(schema, &items, value, kept, &format!("{at}/{index}"));
            }
        }
        _ => assert!(
            same_number(original, written),
            "{at} changed from {original} to {written}"
        ),
    }
}

/// Story E1-04, task 4: parse, write back, parse again, equal values.
#[test]
fn valid_fixtures_round_trip() {
    let validator = validator();
    let schema = read_json(&crate_path("schema/studio-v6.schema.json"));
    for path in fixtures("valid") {
        let fixture = name(&path);
        let original = read_json(&path);
        let first = parse(original.clone(), &fixture);
        let written = serde_json::to_value(&first).expect("a document serialises");
        let second = parse(written.clone(), &format!("{fixture} written back"));
        let rewritten = serde_json::to_value(&second).expect("a document serialises");
        assert_eq!(written, rewritten, "{fixture}: the second write differs");
        assert_eq!(first, second, "{fixture}: the second parse differs");
        assert_kept(&schema, &schema, &original, &written, &fixture);
        let errors: Vec<String> = validator
            .iter_errors(&written)
            .map(|error| format!("  {error} at {}", error.instance_path))
            .collect();
        assert!(
            errors.is_empty(),
            "{fixture} written back fails the schema:\n{}",
            errors.join("\n")
        );
    }
}

/// Every `type` and `kind` value found in `value`, with its key, and
/// `("sheet", "preset")` for each preset imposition sheet.
fn collect_tags(value: &Value, tags: &mut BTreeSet<(String, String)>) {
    match value {
        Value::Object(object) => {
            for key in ["type", "kind"] {
                if let Some(tag) = object.get(key).and_then(Value::as_str) {
                    tags.insert((key.to_string(), tag.to_string()));
                }
            }
            if let Some(sheet) = object.get("sheet")
                && sheet.get("preset").is_some()
            {
                tags.insert(("sheet".into(), "preset".into()));
            }
            object.values().for_each(|child| collect_tags(child, tags));
        }
        Value::Array(items) => items.iter().for_each(|child| collect_tags(child, tags)),
        _ => {}
    }
}

/// The tag values of the `oneOf` variants of `$defs/<definition>`.
fn variant_tags(schema: &Value, definition: &str, key: &str) -> Vec<(String, String)> {
    let mut tags = Vec::new();
    for variant in schema["$defs"][definition]["oneOf"].as_array().unwrap() {
        let variant = resolve(schema, variant);
        let members: Vec<&Value> = match variant["allOf"].as_array() {
            Some(members) => members.iter().collect(),
            None => vec![variant],
        };
        for member in members {
            let tag = &member["properties"][key];
            let values = tag
                .get("const")
                .map(|constant| vec![constant.clone()])
                .or_else(|| tag["enum"].as_array().cloned())
                .unwrap_or_default();
            for value in values {
                tags.push((key.to_string(), value.as_str().unwrap().to_string()));
            }
        }
    }
    tags
}

/// The round trip is only as good as what the valid fixtures hold: together
/// they use every element type, paint, path command, path generator and
/// imposition sheet the schema has, and an output that lists its pages.
#[test]
fn valid_fixtures_cover_every_variant() {
    let schema = read_json(&crate_path("schema/studio-v6.schema.json"));
    let mut expected: BTreeSet<(String, String)> = BTreeSet::new();
    expected.extend(variant_tags(&schema, "element", "type"));
    expected.extend(variant_tags(&schema, "paint", "type"));
    expected.extend(variant_tags(&schema, "pathCommand", "kind"));
    expected.extend(variant_tags(&schema, "pathGenerator", "kind"));
    for sheet in ["grid", "explicit"] {
        expected.insert(("kind".into(), sheet.into()));
    }
    expected.insert(("sheet".into(), "preset".into()));
    // 13 element types, 4 paints, 5 path commands, 3 generators, 3 sheets.
    assert_eq!(
        expected.len(),
        28,
        "the schema's variants changed: {expected:?}"
    );

    let mut found = BTreeSet::new();
    let mut output_with_pages = false;
    for path in fixtures("valid") {
        let document = read_json(&path);
        collect_tags(&document, &mut found);
        output_with_pages |= document["outputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|output| output.get("pages").is_some());
    }
    let missing: Vec<_> = expected.difference(&found).collect();
    assert!(missing.is_empty(), "no valid fixture uses {missing:?}");
    assert!(
        output_with_pages,
        "no valid fixture has an output with pages"
    );
}

/// `angle` is for linear gradients only. The schema gives it a default on
/// the variant both kinds share, so the round trip above would accept an
/// invented `angle: 0`; this test does not.
#[test]
fn a_radial_gradient_is_written_without_an_angle() {
    let original = read_json(&crate_path("fixtures/v6/valid/sticker-print-and-cut.json"));
    let fill = &original["pages"][0]["elements"][0]["fill"];
    assert!(fill["type"] == "radial" && fill.get("angle").is_none());
    let written = serde_json::to_value(parse(original.clone(), "the sticker")).unwrap();
    assert_eq!(&written["pages"][0]["elements"][0]["fill"], fill);
}

#[test]
fn an_unknown_element_type_is_reported_by_its_tag() {
    let mut document = read_json(&crate_path("fixtures/v6/valid/label-thermal.json"));
    document["pages"][0]["elements"][0]["type"] = Value::from("hologram");
    let error = serde_json::from_value::<StudioDocument>(document)
        .expect_err("an unknown element type is refused")
        .to_string();
    assert!(
        error.contains("unknown variant `hologram`") && error.contains("`qr-code`"),
        "the error does not name the tag and the known types: {error}"
    );
}

#[test]
fn an_element_without_a_type_is_refused() {
    let mut document = read_json(&crate_path("fixtures/v6/valid/label-thermal.json"));
    document["pages"][0]["elements"][0]
        .as_object_mut()
        .unwrap()
        .remove("type");
    let error = serde_json::from_value::<StudioDocument>(document)
        .expect_err("an element without a type is refused")
        .to_string();
    assert!(error.contains("missing field `type`"), "{error}");
}

/// The invalid fixtures that deserialising alone accepts, because serde does
/// not check number ranges, array lengths, `if`/`then` rules or the
/// `propertyNames` of `extensions`. E1-05 rejects them by validating against
/// the schema first; this list only records where serde stops, so that a
/// change to the generated types that lets more through is noticed.
const SERDE_ACCEPTS: &[&str] = &[
    // Number ranges.
    "box3d-depth-out-of-range.json",
    "box3d-vanishing-micrometres.json",
    "dippen-fixation-out-of-range.json",
    "dippen-mass-unscaled.json",
    "dippen-negative-thinning.json",
    // propertyNames of extensions: the reserved makersbrain namespace.
    "makersbrain-extension.json",
    // minItems.
    "no-output-profile.json",
    "output-empty-pages.json",
    // The if/then rules of outputProfile.
    "thermal-in-colour.json",
    "thermal-without-dpi.json",
];

#[test]
fn serde_alone_rejects_the_invalid_fixtures_it_can() {
    let accepted: Vec<String> = fixtures("invalid")
        .iter()
        .filter(|path| serde_json::from_value::<StudioDocument>(read_json(path)).is_ok())
        .map(|path| name(path))
        .collect();
    assert_eq!(accepted, SERDE_ACCEPTS);
}

fn generated() -> String {
    read_text(&crate_path("src/model/generated.rs"))
}

#[test]
fn generated_file_has_no_hash_map_and_no_builder() {
    let generated = generated();
    for forbidden in ["HashMap", "HashSet", "Builder", "builder"] {
        assert!(
            !generated.contains(forbidden),
            "the generated file contains {forbidden}"
        );
    }
}

/// `serde_json::Value` appears once: as the value type of `extensions`.
#[test]
fn generated_file_uses_json_values_only_for_extensions() {
    let generated = generated();
    let uses: Vec<usize> = generated
        .match_indices("serde_json::Value")
        .map(|(index, _)| index)
        .collect();
    let extensions = generated
        .find("pub extensions: ::std::collections::BTreeMap<")
        .expect("StudioDocument has extensions as a BTreeMap");
    let field_end = extensions + generated[extensions..].find(">,").expect("the field ends");
    assert!(
        uses.len() == 1 && (extensions..field_end).contains(&uses[0]),
        "serde_json::Value is used outside the extensions values, at byte offsets {uses:?}"
    );
}

/// Each element shape exists once, as a variant of `Element`: the
/// standalone definitions the schema references from `$defs/element` are not
/// generated as types of their own. (A standalone type nothing uses would
/// also fail the build, because the generated module denies dead code.)
#[test]
fn generated_file_has_no_standalone_element_types() {
    let schema = read_json(&crate_path("schema/studio-v6.schema.json"));
    let variants = schema["$defs"]["element"]["oneOf"]
        .as_array()
        .expect("$defs/element is a oneOf");
    let generated = generated();
    for variant in variants {
        let definition = variant["$ref"]
            .as_str()
            .and_then(|reference| reference.strip_prefix("#/$defs/"))
            .expect("each element variant is a $ref");
        let mut type_name = definition.to_string();
        type_name[..1].make_ascii_uppercase();
        for item in ["struct", "enum", "type"] {
            assert!(
                !generated.contains(&format!("pub {item} {type_name} ")),
                "the generated file has a standalone {type_name} for $defs/{definition}"
            );
        }
        let tag = schema["$defs"][definition]["allOf"]
            .as_array()
            .and_then(|parts| {
                parts
                    .iter()
                    .find_map(|part| part["properties"]["type"]["const"].as_str())
            })
            .expect("each element definition has a const type tag");
        assert!(
            generated.contains(&format!("#[serde(rename = \"{tag}\")]")),
            "Element has no variant for the tag {tag}"
        );
    }
    assert!(
        generated.contains("#[serde(tag = \"type\", deny_unknown_fields)]\npub enum Element {")
    );
}
