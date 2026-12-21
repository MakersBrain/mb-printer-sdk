// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rewrites the v6 schema into the shape typify turns into good Rust types.
//!
//! Every step keeps the set of documents the schema accepts, except one: the
//! `if`/`then` rules of `outputProfile` are dropped, because typify cannot
//! express them. So the normalised schema accepts every document the
//! published one does; the validation of E1-05 runs the published schema
//! with `jsonschema` before the types are used, which checks the dropped
//! rules. The steps are those of "Choosing the type generators" in the E1
//! stories, plus the split of the M and L path commands and the item type of
//! the Z command, which the trial did not need to name. Each step checks the
//! shape it expects and fails otherwise, so a schema change that a step does
//! not handle stops the generator instead of changing the types silently.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

type Error = String;

/// Titles for inline schemas, by JSON pointer into the published schema.
/// Without them typify names an inline type after its place
/// (`PaintStopsItem`, and `ElementPath` for the path a text frame follows,
/// next to `Element::Path`); the names stay private to the generated module,
/// so they only have to read well there.
const TITLES: &[(&str, &str)] = &[
    ("/$defs/colorRef/oneOf/1", "SwatchRef"),
    (
        "/$defs/paint/oneOf/1/properties/stops/items",
        "GradientStop",
    ),
    ("/$defs/page/properties/trim", "PageTrim"),
    ("/$defs/page/properties/guides/items", "Guide"),
    ("/$defs/common/properties/constraints", "Constraints"),
    ("/$defs/textFrame/allOf/1/properties/path", "TextOnPath"),
    ("/$defs/image/allOf/1/properties/crop", "ImageCrop"),
    ("/$defs/image/allOf/1/properties/rasterHint", "RasterHint"),
    (
        "/$defs/path/allOf/2/properties/outlinedText",
        "OutlinedText",
    ),
    (
        "/$defs/pathGenerator/oneOf/1/properties/vanishing/items",
        "VanishingPoint",
    ),
    ("/$defs/story/properties/runs/items", "Run"),
    (
        "/$defs/story/properties/paragraphs/items",
        "ParagraphSettings",
    ),
    (
        "/$defs/outputProfile/properties/imposition/properties/sheet",
        "Sheet",
    ),
    (
        "/$defs/outputProfile/properties/imposition/properties/sheet/oneOf/0",
        "SheetPreset",
    ),
    ("/$defs/data/properties/fields/items", "DataField"),
    ("/$defs/data/properties/derived/items", "DerivedField"),
];

/// Runs every step in order and returns the schema typify reads.
pub fn normalise(mut schema: Value) -> Result<Value, Error> {
    let root = object_mut(&mut schema, "the schema")?;
    // Only the definitions and the document itself become types. `$id` and
    // `$comment` describe the file, not the document.
    root.remove("$id");
    root.remove("$comment");
    // The root type is named from its title; StudioDocument keeps the names
    // of its inline types (StudioDocumentDisplay) short.
    root.insert("title".into(), json!("StudioDocument"));

    add_titles(&mut schema)?;
    drop_conditionals(&mut schema)?;
    flatten_all_of(&mut schema)?;
    split_multi_value_tags(&mut schema, "paint", &[("radial", "angle")])?;
    split_multi_value_tags(&mut schema, "pathCommand", &[])?;
    type_empty_z_values(&mut schema)?;
    inline_elements(&mut schema)?;
    rewrite_keywords(&mut schema);
    remove_unreferenced_definitions(&mut schema)?;
    Ok(schema)
}

fn object_mut<'a>(value: &'a mut Value, what: &str) -> Result<&'a mut Map<String, Value>, Error> {
    value
        .as_object_mut()
        .ok_or_else(|| format!("{what} is not an object"))
}

fn definitions(schema: &Value) -> Result<&Map<String, Value>, Error> {
    schema["$defs"]
        .as_object()
        .ok_or_else(|| "the schema has no $defs".to_string())
}

fn definition_mut<'a>(schema: &'a mut Value, name: &str) -> Result<&'a mut Value, Error> {
    schema
        .get_mut("$defs")
        .and_then(|definitions| definitions.get_mut(name))
        .ok_or_else(|| format!("the schema has no $defs/{name}"))
}

/// The definition name of a local `$ref`, if `value` is one.
fn reference(value: &Value) -> Option<&str> {
    value.get("$ref")?.as_str()?.strip_prefix("#/$defs/")
}

/// Step: remove the `if`/`then` rules. They sit in the `allOf` of
/// `outputProfile` (thermal needs `dpi` and mono, label-sheet needs
/// `imposition`, image needs `dpi`); typify cannot express them and E1-05
/// checks them with `jsonschema`. Any other conditional is an error, so a new
/// one is noticed here rather than dropped silently.
fn drop_conditionals(schema: &mut Value) -> Result<(), Error> {
    let profile = object_mut(definition_mut(schema, "outputProfile")?, "outputProfile")?;
    let all_of = profile
        .remove("allOf")
        .ok_or("outputProfile has no allOf of if/then rules")?;
    let rules = all_of
        .as_array()
        .ok_or("outputProfile allOf is not an array")?;
    for rule in rules {
        let keys: BTreeSet<&str> = rule
            .as_object()
            .ok_or("an outputProfile rule is not an object")?
            .keys()
            .map(String::as_str)
            .collect();
        if keys != BTreeSet::from(["if", "then"]) {
            return Err(format!(
                "outputProfile allOf holds more than if/then: {keys:?}"
            ));
        }
    }
    let mut found = Vec::new();
    find_keys(schema, "", &["if", "then", "else"], &mut found);
    if found.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "conditionals the generator does not handle: {found:?}"
        ))
    }
}

fn find_keys(value: &Value, at: &str, keys: &[&str], found: &mut Vec<String>) {
    match value {
        Value::Object(object) => {
            for (key, child) in object {
                let path = format!("{at}/{key}");
                // A property may be called "if"; only schema keywords count,
                // and every property map is under "properties".
                if keys.contains(&key.as_str()) && !at.ends_with("/properties") {
                    found.push(path.clone());
                }
                find_keys(child, &path, keys, found);
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                find_keys(child, &format!("{at}/{index}"), keys, found);
            }
        }
        _ => {}
    }
}

/// Step: merge every `allOf` into one flat object schema with
/// `additionalProperties: false`. The schema closes these objects with
/// `unevaluatedProperties: false`, which typify ignores; on the flat object
/// the same rule becomes serde's `deny_unknown_fields`. The members are
/// `$ref`s to the shared parts (`common`, `shapePaint`, `randomness`,
/// `charStyle`, `paragraphStyle`) and inline objects; a property defined by
/// two members with different schemas is an error.
fn flatten_all_of(schema: &mut Value) -> Result<(), Error> {
    let shared = definitions(schema)?.clone();
    flatten_in(schema, &shared, "")
}

fn flatten_in(value: &mut Value, shared: &Map<String, Value>, at: &str) -> Result<(), Error> {
    match value {
        Value::Object(object) => {
            for (key, child) in object.iter_mut() {
                flatten_in(child, shared, &format!("{at}/{key}"))?;
            }
            if object.contains_key("allOf") {
                flatten_object(object, shared, at)?;
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter_mut().enumerate() {
                flatten_in(child, shared, &format!("{at}/{index}"))?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn flatten_object(
    object: &mut Map<String, Value>,
    shared: &Map<String, Value>,
    at: &str,
) -> Result<(), Error> {
    let Some(Value::Array(members)) = object.remove("allOf") else {
        return Err(format!("{at}/allOf is not an array"));
    };
    match object.remove("unevaluatedProperties") {
        Some(Value::Bool(false)) => {}
        other => {
            return Err(format!(
                "{at} has allOf without unevaluatedProperties false: {other:?}"
            ));
        }
    }
    let mut properties = match object.remove("properties") {
        Some(Value::Object(properties)) => properties,
        None => Map::new(),
        Some(_) => return Err(format!("{at}/properties is not an object")),
    };
    let mut required: Vec<Value> = match object.remove("required") {
        Some(Value::Array(required)) => required,
        None => Vec::new(),
        Some(_) => return Err(format!("{at}/required is not an array")),
    };
    for member in members {
        let mut member = match reference(&member) {
            Some(name) => shared
                .get(name)
                .cloned()
                .ok_or_else(|| format!("{at}/allOf names a missing $defs/{name}"))?,
            None => member,
        };
        // A shared part may itself hold an allOf; none does today.
        flatten_in(&mut member, shared, at)?;
        let member = member
            .as_object()
            .ok_or_else(|| format!("an allOf member of {at} is not an object"))?;
        for key in member.keys() {
            if !matches!(key.as_str(), "type" | "properties" | "required") {
                return Err(format!(
                    "an allOf member of {at} has {key}, which the merge does not handle"
                ));
            }
        }
        if let Some(member_properties) = member.get("properties").and_then(Value::as_object) {
            for (name, property) in member_properties {
                match properties.get(name) {
                    Some(existing) if existing != property => {
                        return Err(format!(
                            "{at}: property {name} is defined twice, differently"
                        ));
                    }
                    Some(_) => {}
                    None => {
                        properties.insert(name.clone(), property.clone());
                    }
                }
            }
        }
        for name in member
            .get("required")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if !required.contains(name) {
                required.push(name.clone());
            }
        }
    }
    object.insert("type".into(), json!("object"));
    object.insert("additionalProperties".into(), json!(false));
    if !required.is_empty() {
        object.insert("required".into(), Value::Array(required));
    }
    object.insert("properties".into(), Value::Object(properties));
    Ok(())
}

/// Step: split a `oneOf` variant whose tag is an `enum` of several values
/// into one variant per value, so that every variant has a one-value tag and
/// typify can make the union an internally tagged enum. That is the linear
/// and radial gradients of `paint` (tag `type`) and the M and L commands of
/// `pathCommand` (tag `kind`). The copies keep every property, `angle` of a
/// radial gradient included: the schema accepts it, so the types must too.
///
/// `no_default` lists `(tag value, property)` pairs whose `default` the copy
/// for that tag value drops, so the property becomes an `Option` that is
/// written only when the document has it. `angle` is for linear gradients
/// only; with its default, every radial gradient would be written with an
/// `angle: 0` it never had.
fn split_multi_value_tags(
    schema: &mut Value,
    name: &str,
    no_default: &[(&str, &str)],
) -> Result<(), Error> {
    let definition = definition_mut(schema, name)?;
    let variants = definition["oneOf"]
        .as_array_mut()
        .ok_or_else(|| format!("$defs/{name} has no oneOf"))?;
    let tag = ["type", "kind"]
        .into_iter()
        .find(|tag| {
            variants
                .iter()
                .all(|variant| variant["properties"].get(tag).is_some())
        })
        .ok_or_else(|| format!("$defs/{name}: no tag property common to every variant"))?;
    let mut split = Vec::new();
    let mut applied = 0;
    for variant in variants.drain(..) {
        match variant["properties"][tag]
            .get("enum")
            .and_then(Value::as_array)
        {
            Some(values) if values.len() > 1 => {
                for value in values {
                    let mut copy = variant.clone();
                    copy["properties"][tag] = json!({ "const": value });
                    for (tag_value, property) in no_default {
                        if value != tag_value {
                            continue;
                        }
                        let removed = copy["properties"]
                            .get_mut(*property)
                            .and_then(Value::as_object_mut)
                            .and_then(|schema| schema.remove("default"));
                        if removed.is_none() {
                            return Err(format!(
                                "$defs/{name}: the {tag_value} variant has no {property} with a default"
                            ));
                        }
                        applied += 1;
                    }
                    split.push(copy);
                }
            }
            _ => split.push(variant),
        }
    }
    *variants = split;
    if applied == no_default.len() {
        Ok(())
    } else {
        Err(format!(
            "$defs/{name}: a tag value in {no_default:?} is not one of the split variants"
        ))
    }
}

/// Step: give the `values` of the Z path command an item type. The schema
/// says only `maxItems: 0`, so any item type accepts the same documents; a
/// number keeps it the same type as the other commands' values instead of
/// `serde_json::Value`.
fn type_empty_z_values(schema: &mut Value) -> Result<(), Error> {
    let command = definition_mut(schema, "pathCommand")?;
    let variants = command["oneOf"]
        .as_array_mut()
        .ok_or("$defs/pathCommand has no oneOf")?;
    let z = variants
        .iter_mut()
        .find(|variant| variant["properties"]["kind"]["const"] == "Z")
        .ok_or("$defs/pathCommand has no Z command")?;
    let values = object_mut(&mut z["properties"]["values"], "the Z command's values")?;
    if values.get("maxItems") != Some(&json!(0)) || values.contains_key("items") {
        return Err("the Z command's values are no longer an empty array".into());
    }
    values.insert("items".into(), json!({ "type": "number" }));
    Ok(())
}

/// Step: replace each `$ref` of `$defs/element/oneOf` by the element's
/// (already flattened) definition, so that typify makes `Element` an
/// internally tagged enum with one struct variant per element, named after
/// its `type` tag (`Element::Text`, `Element::QrCode`). The standalone definitions are removed afterwards by
/// [`remove_unreferenced_definitions`], so each element shape exists once.
/// An element definition referenced anywhere else is an error, because it
/// would then be generated twice.
fn inline_elements(schema: &mut Value) -> Result<(), Error> {
    let all = definitions(schema)?.clone();
    let element = definition_mut(schema, "element")?;
    let variants = element["oneOf"]
        .as_array_mut()
        .ok_or("$defs/element has no oneOf")?;
    let mut inlined = BTreeSet::new();
    for variant in variants.iter_mut() {
        let name = reference(variant)
            .ok_or("an element variant is not a $ref")?
            .to_string();
        let definition = all
            .get(&name)
            .cloned()
            .ok_or_else(|| format!("$defs/element names a missing $defs/{name}"))?;
        *variant = definition;
        inlined.insert(name);
    }
    for name in &inlined {
        if is_referenced(schema, name) {
            return Err(format!(
                "$defs/{name} is an element and is also used elsewhere"
            ));
        }
    }
    Ok(())
}

/// Whether a `$ref` anywhere in `value` names `$defs/<name>`.
fn is_referenced(value: &Value, name: &str) -> bool {
    match value {
        Value::Object(object) => {
            reference(value) == Some(name)
                || object.values().any(|child| is_referenced(child, name))
        }
        Value::Array(items) => items.iter().any(|child| is_referenced(child, name)),
        _ => false,
    }
}

/// Step: keyword rewrites everywhere in the schema.
///
/// - `const` becomes a one-value `enum` with its JSON type, so `format` and
///   `version` become one-value enums that serde enforces, and the element,
///   paint and command tags become serde tags.
/// - `format: date-time` is dropped: the value stays a string, `chrono` is
///   not needed, and `jsonschema` checks the format.
fn rewrite_keywords(value: &mut Value) {
    match value {
        Value::Object(object) => {
            if let Some(constant) = object.remove("const") {
                let kind = match &constant {
                    Value::String(_) => Some("string"),
                    Value::Number(number) if number.is_i64() || number.is_u64() => Some("integer"),
                    _ => None,
                };
                if let Some(kind) = kind {
                    object.insert("type".into(), json!(kind));
                }
                object.insert("enum".into(), json!([constant]));
            }
            if object.get("format") == Some(&json!("date-time")) {
                object.remove("format");
            }
            for child in object.values_mut() {
                rewrite_keywords(child);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(rewrite_keywords),
        _ => {}
    }
}

/// Step, run first so the pointers address the published schema: title the
/// inline schemas listed in [`TITLES`]. A pointer that no longer resolves, or
/// a schema that already has a title, is an error.
fn add_titles(schema: &mut Value) -> Result<(), Error> {
    for (pointer, title) in TITLES {
        let target = schema
            .pointer_mut(pointer)
            .ok_or_else(|| format!("no schema at {pointer} to title {title}"))?;
        let target = object_mut(target, pointer)?;
        if target.contains_key("title") {
            return Err(format!("{pointer} already has a title"));
        }
        target.insert("title".into(), json!(title));
    }
    Ok(())
}

/// Step: remove every definition that nothing references any more: the
/// element definitions after inlining, and the shared parts after the
/// `allOf` merge. Repeated until nothing changes, since removing one
/// definition can leave another unreferenced.
fn remove_unreferenced_definitions(schema: &mut Value) -> Result<(), Error> {
    loop {
        let names: Vec<String> = definitions(schema)?.keys().cloned().collect();
        let unused: Vec<String> = names
            .into_iter()
            .filter(|name| !is_referenced(schema, name))
            .collect();
        if unused.is_empty() {
            return Ok(());
        }
        let definitions = object_mut(&mut schema["$defs"], "$defs")?;
        for name in unused {
            definitions.remove(&name);
        }
    }
}
