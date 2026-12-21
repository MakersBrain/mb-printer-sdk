// SPDX-License-Identifier: AGPL-3.0-or-later
//! [`validate`]: the one function that accepts or refuses a v6 document.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use serde_json::{Number, Value};

use super::StudioDocument;
use super::error::{ErrorCode, ModelError};
use super::rules;

/// The schema this crate validates against: its copy of the repository's
/// `schema/studio-v6.schema.json`, which CI keeps identical.
const SCHEMA: &str = include_str!("../../schema/studio-v6.schema.json");

/// At most this many errors are returned; the rest are dropped.
pub const MAX_ERRORS: usize = 100;

/// The default cap on the bytes of one document: a flat `.mbs.json` file,
/// or the `document.json` of a package. 16 MiB, as `WireLimits` caps a
/// request in mb-printer-core. The package reader uses the same number.
pub const MAX_DOCUMENT_BYTES: usize = 16 * 1024 * 1024;

/// Where the document comes from. Rule 7 of `schema/studio-v6.md` differs
/// between the two.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Container {
    /// A flat `.mbs.json` file: every resource carries its bytes in
    /// `dataBase64`, which must match its `sha256` and `byteLength`.
    Flat,
    /// The `document.json` of a `.mbs` package: no resource carries
    /// `dataBase64`, because the bytes are in `resources/<sha256>`. The
    /// package reader checks those entries against `sha256` and
    /// `byteLength`.
    Package,
}

/// The per-document limits of the universal editor plan (10.6, X3), checked
/// before the schema so that a document over a limit is refused for that,
/// whatever else is wrong with it. The schema's own caps (200 pages, 10,000
/// elements on one page, 50 MiB per resource) still apply, so raising a
/// limit above them changes nothing. Saved records are not limited (W13).
/// The renderer's pixel and output limits are not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct DocumentLimits {
    /// The size of the input: a flat file, or a package's `document.json`.
    /// [`MAX_DOCUMENT_BYTES`], 16 MiB. In a flat
    /// file this also limits its resources to about 12 MiB after base64, so
    /// larger artwork needs a package.
    pub max_input_bytes: usize,
    /// Pages in the document: 200.
    pub max_pages: usize,
    /// Elements on all pages together, groups included: 10,000, as
    /// `ProcessingLimits` has today.
    pub max_elements: usize,
    /// Entries in `resources`: 1,000.
    pub max_resources: usize,
    /// The `byteLength` of one resource: 50 MiB (52,428,800 bytes).
    pub max_resource_bytes: u64,
}

impl Default for DocumentLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: MAX_DOCUMENT_BYTES,
            max_pages: 200,
            max_elements: 10_000,
            max_resources: 1_000,
            max_resource_bytes: 50 * 1024 * 1024,
        }
    }
}

/// Accepts or refuses a v6 document, and returns it as the model types.
///
/// In order, it:
///
/// 1. refuses an input larger than [`DocumentLimits::max_input_bytes`]
///    before parsing it;
/// 2. parses it as UTF-8 JSON into a `serde_json::Value`, as I-JSON
///    (RFC 7493) wants it read: a byte order mark, invalid UTF-8, a lone
///    surrogate escape such as `"\ud800"` and a number too large for an
///    `f64`, such as `1e400`, are refused, and of an object's members with
///    the same name the last one counts. It then writes every number that
///    has a zero fraction and fits in an integer, such as `6.0`, `50000.0`
///    or `5e4`, as that integer. The schema counts them as integers, and so
///    does `validate`. Everything after this step reads that one value;
/// 3. checks the other [`DocumentLimits`];
/// 4. validates it against `studio-v6.schema.json` with formats checked;
/// 5. deserialises it into [`StudioDocument`];
/// 6. checks rules 1 to 9 of `schema/studio-v6.md`. Rule 7 depends on the
///    [`Container`]. Rule 10, printer models and media presets, is checked by
///    mb-printer-core when a job is prepared.
///
/// It stops after the first step that finds an error and returns that
/// step's errors, at most [`MAX_ERRORS`] of them. No error carries document
/// data: each has a code, a fixed message, and at most a page index and a
/// field made of schema names and indices (see [`ModelError`]).
///
/// ```
/// use mb_studio_render::model::{Container, DocumentLimits, ErrorCode, validate};
///
/// let errors = validate(b"{\"format\": 5}", Container::Flat, &DocumentLimits::default())
///     .unwrap_err();
/// assert!(errors.iter().all(|error| error.code == ErrorCode::Schema));
/// ```
pub fn validate(
    json: impl AsRef<[u8]>,
    container: Container,
    limits: &DocumentLimits,
) -> Result<StudioDocument, Vec<ModelError>> {
    let json = json.as_ref();
    if json.len() > limits.max_input_bytes {
        let message = match container {
            Container::Flat => {
                "The file is larger than a flat file may be. Save the design as a .mbs package."
            }
            Container::Package => "The package's document.json is larger than it may be.",
        };
        return Err(vec![ModelError::new(ErrorCode::TooLarge, message)]);
    }
    let mut value: Value = serde_json::from_slice(json).map_err(|_| {
        vec![ModelError::new(
            ErrorCode::NotJson,
            "The document is not UTF-8 JSON.",
        )]
    })?;
    normalise_integers(&mut value);
    finish(check_limits(&value, limits))?;
    finish(check_schema(&value))?;
    let document: StudioDocument = serde_json::from_value(value).map_err(|_| {
        vec![ModelError::new(
            ErrorCode::Model,
            "The document matches the schema but not the model types.",
        )]
    })?;
    finish(rules::check(&document, container))?;
    Ok(document)
}

fn finish(mut errors: Vec<ModelError>) -> Result<(), Vec<ModelError>> {
    if errors.is_empty() {
        return Ok(());
    }
    errors.truncate(MAX_ERRORS);
    Err(errors)
}

/// The largest integer below which every `f64` with a zero fraction is exact.
const EXACT: f64 = 9_007_199_254_740_992.0;

/// Writes every float with a zero fraction that is exactly an integer as
/// that integer. JSON Schema counts `1000.0` as an integer, but the
/// generated types read integers as `i64` or `u64`, which serde refuses to
/// fill from a float. Path coordinates, the only floats of the format,
/// deserialise from an integer as well.
fn normalise_integers(value: &mut Value) {
    match value {
        Value::Number(number) => {
            if let Some(float) = number.as_f64().filter(|_| number.is_f64())
                && float.fract() == 0.0
                && float.abs() < EXACT
            {
                // Exact: |float| < 2^53, so the cast loses nothing.
                #[allow(clippy::cast_possible_truncation)]
                let integer = float as i64;
                *number = Number::from(integer);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(normalise_integers),
        Value::Object(members) => members.values_mut().for_each(normalise_integers),
        Value::Null | Value::Bool(_) | Value::String(_) => {}
    }
}

/// The limits, read from the parsed JSON before the schema has checked its
/// shape: anything that is not where the schema puts it is left to the
/// schema.
fn check_limits(document: &Value, limits: &DocumentLimits) -> Vec<ModelError> {
    let mut errors = Vec::new();
    let pages = array(document, "pages");
    if pages.len() > limits.max_pages {
        errors.push(ModelError::at(
            ErrorCode::TooManyPages,
            "The document has more pages than allowed.",
            "/pages".into(),
        ));
    }
    let elements: usize = pages.iter().map(|page| array(page, "elements").len()).sum();
    if elements > limits.max_elements {
        errors.push(ModelError::at(
            ErrorCode::TooManyElements,
            "The document has more elements than allowed.",
            "/pages".into(),
        ));
    }
    let resources = array(document, "resources");
    if resources.len() > limits.max_resources {
        errors.push(ModelError::at(
            ErrorCode::TooManyResources,
            "The document has more resources than allowed.",
            "/resources".into(),
        ));
    }
    for (index, resource) in resources.iter().enumerate() {
        let too_large = resource
            .get("byteLength")
            .and_then(Value::as_u64)
            .is_some_and(|length| length > limits.max_resource_bytes);
        if too_large {
            errors.push(ModelError::at(
                ErrorCode::ResourceTooLarge,
                "A resource is larger than allowed.",
                format!("/resources/{index}/byteLength"),
            ));
        }
    }
    errors
}

fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn validator() -> &'static jsonschema::Validator {
    static VALIDATOR: OnceLock<jsonschema::Validator> = OnceLock::new();
    VALIDATOR.get_or_init(|| {
        jsonschema::draft202012::options()
            .should_validate_formats(true)
            .build(&schema())
            .expect("the crate's copy of the v6 schema compiles")
    })
}

fn schema() -> Value {
    serde_json::from_str(SCHEMA).expect("the crate's copy of the v6 schema is JSON")
}

/// Every name the schema gives a property. A pointer segment that is not one
/// of them, or an array index, came from the user.
fn schema_names() -> &'static BTreeSet<String> {
    static NAMES: OnceLock<BTreeSet<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        fn collect(value: &Value, names: &mut BTreeSet<String>) {
            match value {
                Value::Object(members) => {
                    if let Some(Value::Object(properties)) = members.get("properties") {
                        names.extend(properties.keys().cloned());
                    }
                    members.values().for_each(|child| collect(child, names));
                }
                Value::Array(items) => items.iter().for_each(|child| collect(child, names)),
                _ => {}
            }
        }
        let mut names = BTreeSet::new();
        collect(&schema(), &mut names);
        names
    })
}

fn check_schema(document: &Value) -> Vec<ModelError> {
    validator()
        .iter_errors(document)
        .take(MAX_ERRORS)
        .map(|error| {
            let mut field = safe_pointer(error.instance_path.as_str());
            if let jsonschema::error::ValidationErrorKind::Required {
                property: Value::String(property),
            } = &error.kind
                && schema_names().contains(property)
                && !stops_at_user_keys(&field)
            {
                field.push('/');
                field.push_str(property);
            }
            ModelError::at(ErrorCode::Schema, schema_message(&error.kind), field)
        })
        .collect()
}

/// Whether the keys below `pointer` are the user's: the members of
/// `extensions` and of one record in `data.records`.
fn stops_at_user_keys(pointer: &str) -> bool {
    pointer == "/extensions"
        || pointer
            .strip_prefix("/data/records/")
            .is_some_and(|index| !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit()))
}

/// `pointer` cut before its first segment that the user chose: a key of a
/// map the user fills, or anything that is neither a schema property name
/// nor an array index.
fn safe_pointer(pointer: &str) -> String {
    let mut safe = String::new();
    for segment in pointer.split('/').skip(1) {
        if stops_at_user_keys(&safe) {
            break;
        }
        let segment = segment.replace("~1", "/").replace("~0", "~");
        let index = !segment.is_empty() && segment.bytes().all(|b| b.is_ascii_digit());
        if !index && !schema_names().contains(&segment) {
            break;
        }
        safe.push('/');
        safe.push_str(&segment);
    }
    safe
}

fn schema_message(kind: &jsonschema::error::ValidationErrorKind) -> &'static str {
    use jsonschema::error::ValidationErrorKind as Kind;
    match kind {
        Kind::Required { .. } => "A required property is missing.",
        Kind::AdditionalProperties { .. } | Kind::UnevaluatedProperties { .. } => {
            "An object has a property the schema does not define."
        }
        Kind::Type { .. } => "A value has the wrong type.",
        Kind::Minimum { .. }
        | Kind::Maximum { .. }
        | Kind::ExclusiveMinimum { .. }
        | Kind::ExclusiveMaximum { .. } => "A number is out of range.",
        Kind::MinItems { .. } | Kind::MaxItems { .. } => "A list has too few or too many items.",
        Kind::UniqueItems => "A list repeats an item.",
        Kind::MinLength { .. } | Kind::MaxLength { .. } => "A text is too short or too long.",
        Kind::Pattern { .. } => "A text does not have the required form.",
        Kind::Format { .. } => "A date and time is not in RFC 3339 form.",
        Kind::Constant { .. } | Kind::Enum { .. } => "A value is not one of the allowed values.",
        Kind::OneOfNotValid { .. } | Kind::AnyOf { .. } => {
            "A value matches none of the forms the schema allows."
        }
        Kind::OneOfMultipleValid { .. } => "A value matches more than one form the schema allows.",
        Kind::PropertyNames { .. } => {
            "An extension name is not namespaced, or uses the reserved makersbrain namespace."
        }
        _ => "The document does not match the v6 schema.",
    }
}

#[cfg(test)]
mod tests {
    use super::{normalise_integers, safe_pointer};
    use serde_json::json;

    #[test]
    fn pointers_stop_at_user_keys() {
        assert_eq!(safe_pointer(""), "");
        assert_eq!(
            safe_pointer("/pages/0/elements/3/children/1"),
            "/pages/0/elements/3/children/1"
        );
        assert_eq!(safe_pointer("/extensions/example:key/title"), "/extensions");
        assert_eq!(safe_pointer("/data/records/2/title"), "/data/records/2");
        assert_eq!(safe_pointer("/data/records/2/12"), "/data/records/2");
        assert_eq!(safe_pointer("/pages/0/secret/x"), "/pages/0");
        assert_eq!(safe_pointer("/pages/0/el~1ements"), "/pages/0");
    }

    #[test]
    fn integral_floats_become_integers() {
        let mut value =
            json!({"a": 50000.0, "b": 5e4, "c": 0.5, "d": -0.0, "e": [1.0, 2], "f": 1e300});
        normalise_integers(&mut value);
        let members = &value;
        assert!(members["a"].is_i64() && members["a"] == 50000);
        assert!(members["b"].is_i64() && members["b"] == 50000);
        assert!(members["c"].is_f64());
        assert!(members["d"].is_i64() && members["d"] == 0);
        assert_eq!(members["e"], json!([1, 2]));
        assert!(members["f"].is_f64());
    }
}
