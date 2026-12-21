// SPDX-License-Identifier: AGPL-3.0-or-later
//! The schema step of [`validate`](super::validate): `studio-v6.schema.json`
//! checked by a small JSON Schema interpreter written for it, which builds
//! for wasm32 as well as natively.
//!
//! It knows the keywords the v6 schema uses and no others: `$ref` to
//! `#/$defs/...`, `type`, `const`, `enum`, `properties`, `required`,
//! `additionalProperties`, `unevaluatedProperties`, `propertyNames`,
//! `items`, `minItems`, `maxItems`, `uniqueItems`, `minLength`, `maxLength`
//! (counted in code points), `pattern` (ECMAScript, with `regress`),
//! `minimum`, `maximum`, `allOf`, `oneOf`, `if` with `then`, `not` and
//! `format: date-time`, read as the `jsonschema` crate reads it. A unit test
//! fails when the schema starts using another keyword, and
//! `tests/agreement.rs` holds the interpreter to `jsonschema` (feature
//! `schema`, native only) on every fixture and on hostile documents.
//!
//! It is bounded by the document: it checks each value once to report
//! errors, plus a check without reporting of each `oneOf` branch and each
//! `if`, which stops at the first failure. It reports a `oneOf` that no
//! branch matches inside the one branch whose tags fit the value, or as one
//! error at the value, and stops after [`MAX_ERRORS`] errors.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde_json::{Map, Value};

use super::error::{ErrorCode, ModelError};
use super::validate::MAX_ERRORS;

/// The schema this crate validates against: its copy of the repository's
/// `schema/studio-v6.schema.json`, which CI keeps identical.
pub(crate) const SCHEMA: &str = include_str!("../../schema/studio-v6.schema.json");

/// The keywords the interpreter checks, and those it reads as notes.
#[cfg(test)]
const CHECKED: &[&str] = &[
    "$ref",
    "type",
    "const",
    "enum",
    "properties",
    "required",
    "additionalProperties",
    "unevaluatedProperties",
    "propertyNames",
    "items",
    "minItems",
    "maxItems",
    "uniqueItems",
    "minLength",
    "maxLength",
    "pattern",
    "minimum",
    "maximum",
    "allOf",
    "oneOf",
    "if",
    "then",
    "not",
    "format",
];
#[cfg(test)]
const NOTES: &[&str] = &[
    "$schema",
    "$id",
    "$comment",
    "$defs",
    "title",
    "description",
    "default",
];

pub(crate) fn schema() -> &'static Value {
    static SCHEMA_VALUE: OnceLock<Value> = OnceLock::new();
    SCHEMA_VALUE
        .get_or_init(|| serde_json::from_str(SCHEMA).expect("the crate's copy of the v6 schema"))
}

/// The schema's patterns, compiled once.
fn patterns() -> &'static BTreeMap<String, regress::Regex> {
    static PATTERNS: OnceLock<BTreeMap<String, regress::Regex>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        let mut found = BTreeMap::new();
        visit_schemas(schema(), &mut |keywords| {
            if let Some(Value::String(pattern)) = keywords.get("pattern") {
                let regex = regress::Regex::new(pattern).expect("the schema's patterns compile");
                found.insert(pattern.clone(), regex);
            }
        });
        found
    })
}

/// Calls `visit` on every schema object in `schema`.
fn visit_schemas(schema: &Value, visit: &mut impl FnMut(&Map<String, Value>)) {
    let Value::Object(keywords) = schema else {
        return;
    };
    visit(keywords);
    for (keyword, child) in keywords {
        match (keyword.as_str(), child) {
            ("properties" | "$defs", Value::Object(named)) => {
                named.values().for_each(|child| visit_schemas(child, visit));
            }
            ("allOf" | "oneOf", Value::Array(children)) => {
                children
                    .iter()
                    .for_each(|child| visit_schemas(child, visit));
            }
            (
                "items"
                | "additionalProperties"
                | "unevaluatedProperties"
                | "propertyNames"
                | "if"
                | "then"
                | "not",
                child,
            ) => visit_schemas(child, visit),
            _ => {}
        }
    }
}

/// Every name the schema gives a property. A pointer segment that is not one
/// of them, or an array index, came from the user.
pub(crate) fn schema_names() -> &'static BTreeSet<String> {
    static NAMES: OnceLock<BTreeSet<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names = BTreeSet::new();
        visit_schemas(schema(), &mut |keywords| {
            if let Some(Value::Object(properties)) = keywords.get("properties") {
                names.extend(properties.keys().cloned());
            }
        });
        names
    })
}

/// The schema step of [`validate`](super::validate) alone: the errors of
/// `document` against `studio-v6.schema.json`, formats included, at most
/// [`MAX_ERRORS`], all [`ErrorCode::Schema`]. Run it on a value read with
/// [`parse_document_json`](super::parse_document_json), whose integers the
/// schema's `integer` type expects.
pub fn check_schema(document: &Value) -> Vec<ModelError> {
    let mut errors = Vec::new();
    let mut at = String::new();
    let mut names = Vec::new();
    if !matches(schema(), document, &mut names, None) {
        matches(schema(), document, &mut names, Some((&mut at, &mut errors)));
        if errors.is_empty() {
            errors.push(error(ErrorCode::Schema, GENERIC, ""));
        }
    }
    errors
}

/// Where errors go while reporting: the pointer of the value being checked,
/// and the errors so far.
type Report<'r> = Option<(&'r mut String, &'r mut Vec<ModelError>)>;

const GENERIC: &str = "The document does not match the v6 schema.";

/// Whether `value` matches `schema`. With a report, it goes on after a
/// failure and adds an error for each, until there are [`MAX_ERRORS`];
/// without, it stops at the first. `evaluated` gathers the names of the
/// properties this schema and its subschemas evaluated, for
/// `unevaluatedProperties`.
fn matches<'s>(
    schema: &'s Value,
    value: &Value,
    evaluated: &mut Vec<&'s str>,
    mut report: Report<'_>,
) -> bool {
    let keywords = match schema {
        Value::Bool(accepts) => {
            if !accepts {
                fail(&mut report, GENERIC);
            }
            return *accepts;
        }
        Value::Object(keywords) => keywords,
        _ => return true,
    };
    let mut ok = true;
    // Stops early: without a report at the first failure, with one once the
    // errors are full.
    macro_rules! failed {
        ($message:expr) => {{
            ok = false;
            if !fail(&mut report, $message) {
                return false;
            }
        }};
    }

    if let Some(Value::String(reference)) = keywords.get("$ref") {
        let target = reference
            .strip_prefix('#')
            .and_then(|pointer| self::schema().pointer(pointer))
            .unwrap_or(&Value::Bool(false));
        if !matches(target, value, evaluated, reborrow(&mut report)) {
            ok = false;
            if stop(&report) {
                return false;
            }
        }
    }
    if let Some(Value::String(kind)) = keywords.get("type")
        && !type_matches(kind, value)
    {
        // The other keywords do not apply to a value of another type.
        fail(&mut report, "A value has the wrong type.");
        return false;
    }
    if let Some(constant) = keywords.get("const")
        && !equal(constant, value)
    {
        failed!("A value is not one of the allowed values.");
    }
    if let Some(Value::Array(allowed)) = keywords.get("enum")
        && !allowed.iter().any(|allowed| equal(allowed, value))
    {
        failed!("A value is not one of the allowed values.");
    }
    match value {
        Value::Object(members) => {
            if let Some(Value::Array(required)) = keywords.get("required") {
                for name in required.iter().filter_map(Value::as_str) {
                    if !members.contains_key(name) {
                        ok = false;
                        if let Some((at, errors)) = report.as_mut() {
                            let field = if schema_names().contains(name) {
                                format!("{at}/{name}")
                            } else {
                                at.to_string()
                            };
                            push(errors, "A required property is missing.", &field);
                            if errors.len() >= MAX_ERRORS {
                                return false;
                            }
                        } else {
                            return false;
                        }
                    }
                }
            }
            let mut own: Vec<&'s str> = Vec::new();
            if let Some(Value::Object(properties)) = keywords.get("properties") {
                for (name, property) in properties {
                    let Some(member) = members.get(name) else {
                        continue;
                    };
                    own.push(name);
                    let ok_member = with_segment(&mut report, name, |report| {
                        matches(property, member, &mut Vec::new(), report)
                    });
                    if !ok_member {
                        ok = false;
                        if stop(&report) {
                            return false;
                        }
                    }
                }
            }
            match keywords.get("additionalProperties") {
                Some(Value::Bool(false)) => {
                    if members.keys().any(|key| !own.contains(&key.as_str())) {
                        failed!("An object has a property the schema does not define.");
                    }
                }
                Some(additional @ Value::Object(_)) => {
                    // Its keys are the user's: one error at the map.
                    let extra = members
                        .iter()
                        .filter(|(key, _)| !own.contains(&key.as_str()));
                    if extra
                        .clone()
                        .any(|(_, member)| !matches(additional, member, &mut Vec::new(), None))
                    {
                        failed!("A name or value under extensions or in a record is not allowed.");
                    }
                }
                _ => {}
            }
            if let Some(names) = keywords.get("propertyNames")
                && members
                    .keys()
                    .any(|key| !matches(names, &Value::String(key.clone()), &mut Vec::new(), None))
            {
                failed!(
                    "An extension name is not namespaced, or uses the reserved makersbrain namespace."
                );
            }
            evaluated.extend(own);
        }
        Value::Array(items) => {
            let count = items.len();
            if let Some(minimum) = keywords.get("minItems").and_then(Value::as_u64)
                && (count as u64) < minimum
            {
                failed!("A list has too few or too many items.");
            }
            if let Some(maximum) = keywords.get("maxItems").and_then(Value::as_u64)
                && (count as u64) > maximum
            {
                failed!("A list has too few or too many items.");
            }
            if keywords.get("uniqueItems") == Some(&Value::Bool(true)) && !unique(items) {
                failed!("A list repeats an item.");
            }
            if let Some(item_schema) = keywords.get("items") {
                for (index, item) in items.iter().enumerate() {
                    let ok_item = with_segment(&mut report, &index.to_string(), |report| {
                        matches(item_schema, item, &mut Vec::new(), report)
                    });
                    if !ok_item {
                        ok = false;
                        if stop(&report) {
                            return false;
                        }
                    }
                }
            }
        }
        Value::String(text) => {
            let length = || text.chars().count() as u64;
            if let Some(minimum) = keywords.get("minLength").and_then(Value::as_u64)
                && length() < minimum
            {
                failed!("A text is too short or too long.");
            }
            if let Some(maximum) = keywords.get("maxLength").and_then(Value::as_u64)
                && length() > maximum
            {
                failed!("A text is too short or too long.");
            }
            if let Some(Value::String(pattern)) = keywords.get("pattern")
                && !patterns()
                    .get(pattern)
                    .is_some_and(|regex| regex.find(text).is_some())
            {
                failed!("A text does not have the required form.");
            }
            if keywords.get("format").and_then(Value::as_str) == Some("date-time")
                && !is_date_time(text)
            {
                failed!("A date and time is not in RFC 3339 form.");
            }
        }
        Value::Number(number) => {
            let number = number.as_f64().unwrap_or(f64::NAN);
            if let Some(minimum) = keywords.get("minimum").and_then(Value::as_f64)
                && number
                    .partial_cmp(&minimum)
                    .is_none_or(|order| order.is_lt())
            {
                failed!("A number is out of range.");
            }
            if let Some(maximum) = keywords.get("maximum").and_then(Value::as_f64)
                && number
                    .partial_cmp(&maximum)
                    .is_none_or(|order| order.is_gt())
            {
                failed!("A number is out of range.");
            }
        }
        Value::Null | Value::Bool(_) => {}
    }
    if let Some(Value::Array(all)) = keywords.get("allOf") {
        for member in all {
            if !matches(member, value, evaluated, reborrow(&mut report)) {
                ok = false;
                if stop(&report) {
                    return false;
                }
            }
        }
    }
    if let Some(Value::Array(branches)) = keywords.get("oneOf") {
        // A branch that does not fit cannot match, and the fit is cheap to
        // learn: it spares checking a value against every element type.
        let fitting: Vec<&Value> = branches
            .iter()
            .filter(|branch| fits(branch, value))
            .collect();
        let mut matching = 0;
        let mut names = Vec::new();
        for branch in &fitting {
            let mut branch_names = Vec::new();
            if matches(branch, value, &mut branch_names, None) {
                matching += 1;
                names = branch_names;
            }
        }
        match matching {
            1 => evaluated.extend(names),
            0 => {
                ok = false;
                match (fitting.as_slice(), report.as_mut()) {
                    (_, None) => return false,
                    ([only], Some(_)) => {
                        matches(only, value, &mut Vec::new(), reborrow(&mut report));
                    }
                    _ => {
                        fail(
                            &mut report,
                            "A value matches none of the forms the schema allows.",
                        );
                    }
                }
                if stop(&report) {
                    return false;
                }
            }
            _ => failed!("A value matches more than one form the schema allows."),
        }
    }
    if let Some(condition) = keywords.get("if") {
        let mut if_names = Vec::new();
        if matches(condition, value, &mut if_names, None) {
            evaluated.extend(if_names);
            if let Some(then) = keywords.get("then")
                && !matches(then, value, evaluated, reborrow(&mut report))
            {
                ok = false;
                if stop(&report) {
                    return false;
                }
            }
        }
    }
    if let Some(not) = keywords.get("not")
        && matches(not, value, &mut Vec::new(), None)
    {
        failed!("A value is one the schema rules out.");
    }
    if keywords.get("unevaluatedProperties") == Some(&Value::Bool(false))
        && let Value::Object(members) = value
        && members.keys().any(|key| !evaluated.contains(&key.as_str()))
    {
        failed!("An object has a property the schema does not define.");
    }
    ok
}

/// Adds an error at the current pointer, and returns whether checking should
/// go on: only while reporting, and while there is room for errors.
fn fail(report: &mut Report<'_>, message: &'static str) -> bool {
    match report {
        Some((at, errors)) => {
            push(errors, message, at);
            errors.len() < MAX_ERRORS
        }
        None => false,
    }
}

/// Whether checking should stop after a failure below.
fn stop(report: &Report<'_>) -> bool {
    report
        .as_ref()
        .is_none_or(|(_, errors)| errors.len() >= MAX_ERRORS)
}

fn reborrow<'a>(report: &'a mut Report<'_>) -> Report<'a> {
    report
        .as_mut()
        .map(|(at, errors)| (&mut **at, &mut **errors))
}

/// Runs `check` with `segment` added to the report's pointer.
fn with_segment(
    report: &mut Report<'_>,
    segment: &str,
    check: impl FnOnce(Report<'_>) -> bool,
) -> bool {
    match report {
        Some((at, errors)) => {
            let length = at.len();
            at.push('/');
            at.push_str(&segment.replace('~', "~0").replace('/', "~1"));
            let ok = check(Some((&mut **at, &mut **errors)));
            at.truncate(length);
            ok
        }
        None => check(None),
    }
}

fn push(errors: &mut Vec<ModelError>, message: &'static str, at: &str) {
    if errors.len() < MAX_ERRORS {
        errors.push(error(ErrorCode::Schema, message, at));
    }
}

fn error(code: ErrorCode, message: &'static str, at: &str) -> ModelError {
    ModelError::at(code, message, safe_pointer(at))
}

fn type_matches(kind: &str, value: &Value) -> bool {
    match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        "number" => value.is_number(),
        "integer" => match value {
            Value::Number(number) => {
                number.is_i64()
                    || number.is_u64()
                    || number.as_f64().is_some_and(|f| f.fract() == 0.0)
            }
            _ => false,
        },
        _ => false,
    }
}

/// JSON equality, with numbers equal when their values are.
fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => match (a.as_i64(), b.as_i64()) {
            (Some(a), Some(b)) => a == b,
            _ => a.as_f64() == b.as_f64(),
        },
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| equal(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(key).is_some_and(|b| equal(a, b)))
        }
        _ => a == b,
    }
}

/// Whether no two items are equal: sorted by [`order`], equal items are
/// neighbours. Time `n log n` and four bytes per item, whatever the items.
fn unique(items: &[Value]) -> bool {
    // A document holds far fewer than 2^32 values; the count is only kept
    // small.
    let Ok(count) = u32::try_from(items.len()) else {
        return false;
    };
    let item = |index: u32| &items[index as usize];
    let mut sorted: Vec<u32> = (0..count).collect();
    sorted.sort_unstable_by(|&a, &b| order(item(a), item(b)));
    sorted
        .windows(2)
        .all(|pair| !equal(item(pair[0]), item(pair[1])))
}

/// A total order of JSON values under which the values [`equal`] calls
/// equal compare equal: by kind, then numbers by value, strings by their
/// bytes, arrays item by item and objects member by member in key order.
fn order(a: &Value, b: &Value) -> Ordering {
    fn kind(value: &Value) -> u8 {
        match value {
            Value::Null => 0,
            Value::Bool(_) => 1,
            Value::Number(_) => 2,
            Value::String(_) => 3,
            Value::Array(_) => 4,
            Value::Object(_) => 5,
        }
    }
    match (a, b) {
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        (Value::Number(a), Value::Number(b)) => match (a.as_i64(), b.as_i64()) {
            (Some(a), Some(b)) => a.cmp(&b),
            _ => {
                let (a, b) = (a.as_f64().unwrap_or(0.0), b.as_f64().unwrap_or(0.0));
                a.partial_cmp(&b).unwrap_or(Ordering::Equal)
            }
        },
        (Value::String(a), Value::String(b)) => a.cmp(b),
        (Value::Array(a), Value::Array(b)) => a
            .iter()
            .zip(b)
            .map(|(a, b)| order(a, b))
            .find(|ordering| ordering.is_ne())
            .unwrap_or_else(|| a.len().cmp(&b.len())),
        (Value::Object(a), Value::Object(b)) => {
            fn sorted(map: &Map<String, Value>) -> Vec<&String> {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort_unstable();
                keys
            }
            let (keys_a, keys_b) = (sorted(a), sorted(b));
            keys_a
                .iter()
                .zip(&keys_b)
                .map(|(key_a, key_b)| key_a.cmp(key_b).then_with(|| order(&a[*key_a], &b[*key_b])))
                .find(|ordering| ordering.is_ne())
                .unwrap_or_else(|| keys_a.len().cmp(&keys_b.len()))
        }
        _ => kind(a).cmp(&kind(b)),
    }
}

/// Whether a `oneOf` branch could be the form `value` meant: its `type`, its
/// required members and the `const` or `enum` of its properties, gathered
/// through `$ref` and `allOf`, do not rule it out. Each is a condition of
/// the branch, so a branch that does not fit does not match.
pub(crate) fn fits(branch: &Value, value: &Value) -> bool {
    fn gather<'s>(schema: &'s Value, depth: usize, parts: &mut Vec<&'s Map<String, Value>>) {
        let Value::Object(keywords) = schema else {
            return;
        };
        if depth > 16 {
            return;
        }
        parts.push(keywords);
        if let Some(Value::String(reference)) = keywords.get("$ref")
            && let Some(target) = reference
                .strip_prefix('#')
                .and_then(|p| self::schema().pointer(p))
        {
            gather(target, depth + 1, parts);
        }
        if let Some(Value::Array(members)) = keywords.get("allOf") {
            members
                .iter()
                .for_each(|member| gather(member, depth + 1, parts));
        }
    }
    let mut parts = Vec::new();
    gather(branch, 0, &mut parts);
    parts.iter().all(|keywords| {
        if let Some(Value::String(kind)) = keywords.get("type")
            && !type_matches(kind, value)
        {
            return false;
        }
        let Value::Object(members) = value else {
            return true;
        };
        let required_fit = keywords
            .get("required")
            .and_then(Value::as_array)
            .is_none_or(|names| {
                names
                    .iter()
                    .all(|name| name.as_str().is_some_and(|name| members.contains_key(name)))
            });
        let tags_fit = keywords
            .get("properties")
            .and_then(Value::as_object)
            .is_none_or(|properties| {
                properties.iter().all(|(name, property)| {
                    let Some(present) = members.get(name) else {
                        return true;
                    };
                    match (property.get("const"), property.get("enum")) {
                        (Some(constant), _) => equal(constant, present),
                        (None, Some(Value::Array(allowed))) => {
                            allowed.iter().any(|allowed| equal(allowed, present))
                        }
                        _ => true,
                    }
                })
            });
        required_fit && tags_fit
    })
}

/// Whether `text` is a date-time as the schema's `format: date-time` reads
/// it, so a value it accepts passes the schema step of
/// [`validate`](super::validate). The v5 converter uses it to decide which
/// times it keeps.
///
/// RFC 3339, with the choices the `jsonschema` crate 0.33 makes: `T` or `t`
/// between date and time, `Z`, `z` or an offset, a leap second only at 23:59
/// UTC. It is stricter than `jsonschema` in one case: `jsonschema` parses
/// digits a pair or four at a time and takes any byte from `0` to `?` for a
/// digit, so it accepts `:;<=>?` in digit positions (`2026-12-2:T10:00:00Z`
/// is its day 30). This takes ASCII digits only, as RFC 3339 does. The agreement test writes no such date,
/// and `jsonschema_0_33_reads_colon_as_a_digit` there records the
/// difference.
pub fn is_date_time(text: &str) -> bool {
    let Some(split) = text.bytes().position(|b| b == b'T' || b == b't') else {
        return false;
    };
    is_date(&text[..split]) && is_time(&text[split + 1..])
}

fn digits(bytes: &[u8]) -> Option<u32> {
    bytes.iter().try_fold(0, |total, &b| {
        b.is_ascii_digit().then(|| total * 10 + u32::from(b - b'0'))
    })
}

fn is_date(date: &str) -> bool {
    let b = date.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let (Some(year), Some(month), Some(day)) = (digits(&b[..4]), digits(&b[5..7]), digits(&b[8..]))
    else {
        return false;
    };
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let last = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=last).contains(&day)
}

fn is_time(time: &str) -> bool {
    let b = time.as_bytes();
    if b.len() < 9 || b[2] != b':' || b[5] != b':' {
        return false;
    }
    let (Some(hour), Some(minute), Some(second)) =
        (digits(&b[..2]), digits(&b[3..5]), digits(&b[6..8]))
    else {
        return false;
    };
    if hour > 23 || minute > 59 || second > 60 {
        return false;
    }
    let mut i = 8;
    if b[i] == b'.' {
        i += 1;
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    let Some(&zone) = b.get(i) else {
        return false;
    };
    let (sign, offset) = match zone {
        b'Z' | b'z' => return i == b.len() - 1 && (second != 60 || (hour == 23 && minute == 59)),
        b'+' => (-1, &b[i + 1..]),
        b'-' => (1, &b[i + 1..]),
        _ => return false,
    };
    if offset.len() != 5 || offset[2] != b':' {
        return false;
    }
    let (Some(offset_hour), Some(offset_minute)) = (digits(&offset[..2]), digits(&offset[3..]))
    else {
        return false;
    };
    if offset_hour > 23 || offset_minute > 59 {
        return false;
    }
    if second != 60 {
        return true;
    }
    // A leap second must fall at 23:59 UTC.
    let local = i64::from(hour * 60 + minute);
    let utc = (local + sign * i64::from(offset_hour * 60 + offset_minute)).rem_euclid(24 * 60);
    utc == 23 * 60 + 59
}

/// Whether the keys below `pointer` are the user's: the members of
/// `extensions` and of one record in `data.records`.
pub(crate) fn stops_at_user_keys(pointer: &str) -> bool {
    pointer == "/extensions"
        || pointer
            .strip_prefix("/data/records/")
            .is_some_and(|index| !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit()))
}

/// `pointer` cut before its first segment that the user chose: a key of a
/// map the user fills, or anything that is neither a schema property name
/// nor an array index.
pub(crate) fn safe_pointer(pointer: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::{CHECKED, NOTES, check_schema, is_date_time, safe_pointer, schema, visit_schemas};
    use serde_json::json;

    #[test]
    fn the_schema_uses_only_keywords_the_interpreter_knows() {
        visit_schemas(schema(), &mut |keywords| {
            for keyword in keywords.keys() {
                assert!(
                    CHECKED.contains(&keyword.as_str()) || NOTES.contains(&keyword.as_str()),
                    "the interpreter does not check {keyword}"
                );
            }
            if let Some(format) = keywords.get("format") {
                assert_eq!(format, "date-time");
            }
            for keyword in ["$ref", "type"] {
                assert!(
                    keywords
                        .get(keyword)
                        .is_none_or(serde_json::Value::is_string)
                );
            }
        });
    }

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
    fn date_times_follow_rfc_3339() {
        for good in [
            "2026-12-21T10:00:00Z",
            "2026-12-21t10:00:00.5z",
            "2024-02-29T23:59:60Z",
            "2026-12-21T10:00:00+01:00",
            "2026-12-31T23:59:60-00:00",
            "2027-01-01T00:59:60+01:00",
        ] {
            assert!(is_date_time(good), "{good}");
        }
        for bad in [
            "2026-12-21",
            "2026-12-21 10:00:00Z",
            "2025-02-29T10:00:00Z",
            "2026-12-21T10:00:00",
            "2026-12-21T10:00:00.Z",
            "2026-12-21T10:00:60Z",
            "2026-12-21T24:00:00Z",
            "2026-12-21T10:00:00+1:00",
            "2026-13-01T10:00:00Z",
            "2026-12-31T23:59:61Z",
            "2026-12-2:T10:00:00Z",
            "2026-12-21T1;:00:00Z",
        ] {
            assert!(!is_date_time(bad), "{bad}");
        }
    }

    #[test]
    fn an_invalid_value_always_has_an_error() {
        for document in [json!(null), json!([]), json!({}), json!({"pages": [[[]]]})] {
            assert!(!check_schema(&document).is_empty(), "{document}");
        }
    }
}
