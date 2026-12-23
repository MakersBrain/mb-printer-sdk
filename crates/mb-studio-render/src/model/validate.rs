// SPDX-License-Identifier: AGPL-3.0-or-later
//! [`validate`]: the one function that accepts or refuses a v6 document.

use serde_json::{Number, Value};

use super::StudioDocument;
use super::error::{ErrorCode, ModelError};
use super::{rules, schema};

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
/// 2. reads it with [`parse_document_json`]: UTF-8 JSON as I-JSON (RFC 7493)
///    wants it read, with every integral number an integer within
///    ±(2^53 - 1);
/// 3. hands the value to [`validate_value`], which checks the other
///    [`DocumentLimits`], validates it against `studio-v6.schema.json` with
///    formats checked ([`check_schema`](super::check_schema), the same on
///    every target and with every feature), deserialises it into
///    [`StudioDocument`] and checks rules 1 to 9 and 11 of
///    `schema/studio-v6.md`. Rule 7 depends on the [`Container`]. Rule 10,
///    printer models and media presets known to a printer, is checked by
///    mb-printer-core when a job is prepared.
///
/// It stops after the first step that finds an error and returns that
/// step's errors, at most [`MAX_ERRORS`] of them. No error carries document
/// data: each has a code, a fixed message, and at most a page index and a
/// field made of schema names and indices (see [`ModelError`]).
///
/// Memory: within the 16 MiB cap, the parsed value of a hostile input can
/// take about 1.3 GB (many small objects, or deeply nested arrays), and a
/// schema-valid document with many small records about 1.5 GB once
/// deserialised. Epic E2 is to bound this with a counting scan before
/// parsing. The steps after parsing add at most a few bytes per input byte
/// besides the deserialised document, and keep at most [`MAX_ERRORS`]
/// errors (`tests/hostile.rs`).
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
    let value = parse_document_json(json).map_err(|error| vec![error])?;
    validate_value(value, container, limits)
}

/// The largest integer a document may hold, 2^53 - 1: the largest that
/// every JSON reader, JavaScript's included, holds exactly.
pub const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

/// Reads a document's bytes as JSON the way rule P13 of
/// `schema/studio-package.md` and [`validate`] read it, so that a package
/// reader and `validate` agree on every input:
///
/// - UTF-8 without a byte order mark, decoded strictly;
/// - no escaped lone surrogate (`"\udc00"`);
/// - every number finite (`1e400` is refused, not read as infinity);
/// - a number with no fractional part is an integer (`6.0` is `6`, `5e4` is
///   `50000`), and every integer lies within ±[`MAX_SAFE_INTEGER`]. "No
///   fractional part" is about the number as an IEEE 754 double, so
///   `9007199254740992.5` is the double 9007199254740992 and is refused;
/// - of an object's members with the same name the last one counts, as in
///   JavaScript's `JSON.parse`.
///
/// It does not bound the input's size: [`validate`] refuses an input over
/// [`DocumentLimits::max_input_bytes`] before calling it, and a package
/// reader caps `document.json` at [`MAX_DOCUMENT_BYTES`]. Anything refused
/// is [`ErrorCode::NotJson`].
pub fn parse_document_json(json: &[u8]) -> Result<Value, ModelError> {
    let refused = || ModelError::new(ErrorCode::NotJson, "The document is not I-JSON.");
    if json.starts_with(b"\xEF\xBB\xBF") {
        return Err(refused());
    }
    // serde_json decodes UTF-8 strictly, refuses lone surrogates and numbers
    // outside the f64 range, and keeps the last of repeated members.
    let mut value: Value = serde_json::from_slice(json).map_err(|_| refused())?;
    if normalise_numbers(&mut value) {
        Ok(value)
    } else {
        Err(refused())
    }
}

/// Checks a document already read by [`parse_document_json`]: the
/// [`DocumentLimits`] other than the input size, the schema, the model types
/// and the rules, as step 3 of [`validate`]. A value read
/// otherwise is first held to the same number rules.
pub fn validate_value(
    mut document: Value,
    container: Container,
    limits: &DocumentLimits,
) -> Result<StudioDocument, Vec<ModelError>> {
    if !normalise_numbers(&mut document) {
        return Err(vec![ModelError::new(
            ErrorCode::NotJson,
            "The document is not I-JSON.",
        )]);
    }
    finish(check_limits(&document, limits))?;
    finish(schema::check_schema(&document))?;
    let document: StudioDocument = serde_json::from_value(document).map_err(|_| {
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

/// Writes every number with no fractional part as an integer, and returns
/// false when a number is not finite or an integer is outside
/// ±[`MAX_SAFE_INTEGER`]. JSON Schema counts `1000.0` as an integer, but the
/// generated types read integers as `i64` or `u64`, which serde refuses to
/// fill from a float. Path coordinates, the only floats of the format,
/// deserialise from an integer as well.
fn normalise_numbers(value: &mut Value) -> bool {
    match value {
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                return integer.unsigned_abs() <= MAX_SAFE_INTEGER.unsigned_abs();
            }
            if number.is_u64() {
                return false; // above i64::MAX
            }
            let Some(float) = number.as_f64().filter(|float| float.is_finite()) else {
                return false;
            };
            if float.fract() == 0.0 {
                if float.abs() > 9_007_199_254_740_991.0 {
                    return false;
                }
                // Exact: |float| < 2^53, so the cast loses nothing.
                #[allow(clippy::cast_possible_truncation)]
                let integer = float as i64;
                *number = Number::from(integer);
            }
            true
        }
        Value::Array(items) => items.iter_mut().all(normalise_numbers),
        Value::Object(members) => members.values_mut().all(normalise_numbers),
        Value::Null | Value::Bool(_) | Value::String(_) => true,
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

#[cfg(test)]
mod tests {
    use super::{MAX_SAFE_INTEGER, normalise_numbers};
    use serde_json::{Value, json};

    fn read(text: &str) -> Option<Value> {
        let mut value: Value = serde_json::from_str(text).ok()?;
        normalise_numbers(&mut value).then_some(value)
    }

    #[test]
    fn integral_numbers_become_integers() {
        let value =
            read(r#"{"a": 50000.0, "b": 5e4, "c": 0.5, "d": -0.0, "e": [1.0, 2]}"#).unwrap();
        assert!(value["a"].is_i64() && value["a"] == 50000);
        assert!(value["b"].is_i64() && value["b"] == 50000);
        assert!(value["c"].is_f64());
        assert!(value["d"].is_i64() && value["d"] == 0);
        assert_eq!(value["e"], json!([1, 2]));
    }

    /// The examples of P13 in `schema/studio-package.md`.
    #[test]
    fn integers_stay_within_two_to_the_53() {
        assert_eq!(MAX_SAFE_INTEGER, 9_007_199_254_740_991);
        for accepted in [
            "9007199254740991",
            "-9007199254740991",
            "9007199254740991.0",
            "1e15",
        ] {
            assert!(read(accepted).is_some(), "{accepted}");
        }
        for refused in [
            "9007199254740992",
            "-9007199254740992",
            "9007199254740993",
            "9223372036854775807",
            "18446744073709551615",
            "100000000000000000000000",
            "9007199254740992.5",
            "1e17",
            "1e19",
            "1e23",
            "1e300",
            "[1, 2, 1e400]",
        ] {
            assert!(read(refused).is_none(), "{refused}");
        }
    }
}
