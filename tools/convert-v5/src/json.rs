// SPDX-License-Identifier: AGPL-3.0-or-later
//! The exact read of a v5 file: JSON as `JSON.parse` reads it.
//!
//! `serde_json` without its `float_roundtrip` feature reads about one
//! 17-digit fraction in five one unit in the last place away from the
//! nearest number, which is the number `JSON.parse` gives (47 numbers of
//! `shapes-drawn.mbs.json`). [`parse`] reads every number from its text with
//! `str::parse::<f64>`, which is correctly rounded, so a value read here is
//! bit for bit the value the editor read.
//!
//! The reader is written here rather than built on `serde_json`'s
//! `raw_value` feature, because features unify across a workspace build and
//! `raw_value` is not purely additive: with it on, `serde_json::Value`
//! parses an object whose first key is `$serde_json::private::RawValue` as
//! the JSON text held in that key's string, so mb-printer-core would read
//! such an extension differently in a workspace build than in a `-p` or
//! WebAssembly build. The reader needs no feature at all; it uses
//! `serde_json` only to unescape strings.
//!
//! Objects keep their keys in the file's order, and a key that appears twice
//! keeps its first place and its last value, as `JSON.parse` builds an
//! object. (JavaScript also puts keys that look like array indices first;
//! nothing the converter compares in key order can hold such a key.) The
//! file has been read by `serde_json` before, so the reader only meets text
//! that is valid JSON; it still refuses anything else.

use std::collections::HashMap;
use std::fmt;

use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Serialize, Serializer};

/// One more than the deepest nesting accepted: 127 arrays or objects, one
/// inside the other, as `serde_json`'s default recursion limit of 128
/// accepts, so the reader refuses nothing `serde_json` read before it.
const MAX_DEPTH: usize = 128;

/// A JSON value with its numbers read exactly.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number, the closest `f64` to its text, as `JSON.parse` reads it.
    Number(f64),
    /// A string.
    String(String),
    /// An array.
    Array(Vec<Json>),
    /// An object, in the file's key order.
    Object(Object),
}

/// The members of a JSON object, in the file's order, each key once.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Object(Vec<(String, Json)>);

impl Object {
    /// The value of `key`.
    pub fn get(&self, key: &str) -> Option<&Json> {
        self.0
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    /// Whether the object has `key`.
    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// The members in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Json)> {
        self.0.iter().map(|(name, value)| (name.as_str(), value))
    }

    /// The number of members.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the object has no member.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Sets `key`: in its place when the object has it, as `JSON.parse` and
    /// JavaScript assignment do, otherwise at the end. Each call looks
    /// through the members; [`FromIterator`] builds a large object in
    /// linear time.
    pub fn insert(&mut self, key: String, value: Json) {
        match self.0.iter_mut().find(|(name, _)| *name == key) {
            Some((_, slot)) => *slot = value,
            None => self.0.push((key, value)),
        }
    }
}

impl FromIterator<(String, Json)> for Object {
    /// The object of `members` in order, a repeated key keeping its first
    /// place and its last value, with the places of the keys indexed.
    fn from_iter<I: IntoIterator<Item = (String, Json)>>(members: I) -> Self {
        let mut object = Object::default();
        let mut places: HashMap<String, usize> = HashMap::new();
        for (key, value) in members {
            match places.get(&key) {
                Some(&place) => object.0[place].1 = value,
                None => {
                    places.insert(key.clone(), object.0.len());
                    object.0.push((key, value));
                }
            }
        }
        object
    }
}

impl Json {
    /// The object, when the value is one: JavaScript's `isRecord`, an
    /// object that is neither `null` nor an array.
    pub fn as_object(&self) -> Option<&Object> {
        match self {
            Json::Object(object) => Some(object),
            _ => None,
        }
    }

    /// The array, when the value is one.
    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    /// The string, when the value is one.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(text) => Some(text),
            _ => None,
        }
    }

    /// The boolean, when the value is one.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// The number, when the value is one.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Number(value) => Some(*value),
            _ => None,
        }
    }

    /// The number when it is finite: `Number.isFinite`, which is false for
    /// anything but a number.
    pub fn as_finite(&self) -> Option<f64> {
        self.as_f64().filter(|value| value.is_finite())
    }

    /// The JSON type of the value, with its article, for a message.
    pub fn kind(&self) -> &'static str {
        match self {
            Json::Null => "null",
            Json::Bool(_) => "a boolean",
            Json::Number(_) => "a number",
            Json::String(_) => "a string",
            Json::Array(_) => "an array",
            Json::Object(_) => "an object",
        }
    }

    /// The value as a `serde_json::Value`, numbers unchanged: a whole number
    /// below 2^53 as an integer, any other as a float. A number that is not
    /// finite, which no JSON text holds, becomes `null`, as
    /// `JSON.stringify` writes it.
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).expect("a JSON value always serialises")
    }
}

impl Serialize for Json {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Json::Null => serializer.serialize_unit(),
            Json::Bool(value) => serializer.serialize_bool(*value),
            Json::Number(value) => serialize_number(*value, serializer),
            Json::String(text) => serializer.serialize_str(text),
            Json::Array(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            Json::Object(object) => object.serialize(serializer),
        }
    }
}

impl Serialize for Object {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.len()))?;
        for (key, value) in self.iter() {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

/// The largest whole number below which every whole `f64` is exact.
const SAFE: f64 = 9_007_199_254_740_992.0;

/// Writes a whole number below 2^53 as an integer (minus zero as 0, as
/// `JSON.stringify` writes it) and any other number as a float.
pub(crate) fn serialize_number<S: Serializer>(
    value: f64,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    if value.fract() == 0.0 && value.abs() < SAFE {
        // A whole number below 2^53 fits an i64 exactly.
        #[allow(clippy::cast_possible_truncation)]
        let whole = value as i64;
        serializer.serialize_i64(whole)
    } else if value.is_finite() {
        serializer.serialize_f64(value)
    } else {
        serializer.serialize_unit()
    }
}

/// Why [`parse`] refused a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// The byte offset where reading stopped.
    pub offset: usize,
    /// What was wrong.
    pub reason: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at byte {}", self.reason, self.offset)
    }
}

impl std::error::Error for ParseError {}

/// Reads `text` as one JSON value, with surrounding whitespace.
///
/// # Errors
///
/// A [`ParseError`] when `text` is not one JSON value or nests deeper than
/// 128 levels.
pub fn parse(text: &str) -> Result<Json, ParseError> {
    let mut parser = Parser {
        text,
        bytes: text.as_bytes(),
        at: 0,
    };
    let value = parser.value(0)?;
    parser.whitespace();
    if parser.at != parser.bytes.len() {
        return Err(parser.error("trailing characters"));
    }
    Ok(value)
}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn error(&self, reason: &str) -> ParseError {
        ParseError {
            offset: self.at,
            reason: reason.to_owned(),
        }
    }

    fn whitespace(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.bytes.get(self.at) {
            self.at += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn expect(&mut self, byte: u8) -> Result<(), ParseError> {
        if self.peek() == Some(byte) {
            self.at += 1;
            Ok(())
        } else {
            Err(self.error(&format!("expected `{}`", byte as char)))
        }
    }

    fn literal(&mut self, word: &str, value: Json) -> Result<Json, ParseError> {
        if self.bytes[self.at..].starts_with(word.as_bytes()) {
            self.at += word.len();
            Ok(value)
        } else {
            Err(self.error("expected a value"))
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json, ParseError> {
        self.whitespace();
        match self.peek() {
            Some(b'{') => self.object(depth + 1),
            Some(b'[') => self.array(depth + 1),
            Some(b'"') => self.string().map(Json::String),
            Some(b't') => self.literal("true", Json::Bool(true)),
            Some(b'f') => self.literal("false", Json::Bool(false)),
            Some(b'n') => self.literal("null", Json::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => Err(self.error("expected a value")),
            None => Err(self.error("unexpected end of the text")),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, ParseError> {
        if depth >= MAX_DEPTH {
            return Err(self.error("nested too deeply"));
        }
        self.expect(b'{')?;
        let mut members = Vec::new();
        self.whitespace();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(Json::Object(Object::default()));
        }
        loop {
            self.whitespace();
            if self.peek() != Some(b'"') {
                return Err(self.error("expected a key"));
            }
            let key = self.string()?;
            self.whitespace();
            self.expect(b':')?;
            let value = self.value(depth)?;
            members.push((key, value));
            self.whitespace();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    return Ok(Json::Object(members.into_iter().collect()));
                }
                _ => return Err(self.error("expected `,` or `}`")),
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Json, ParseError> {
        if depth >= MAX_DEPTH {
            return Err(self.error("nested too deeply"));
        }
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.whitespace();
        if self.peek() == Some(b']') {
            self.at += 1;
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.value(depth)?);
            self.whitespace();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    return Ok(Json::Array(items));
                }
                _ => return Err(self.error("expected `,` or `]`")),
            }
        }
    }

    /// A string: its extent is found here, and `serde_json` unescapes it,
    /// refusing control characters and lone surrogates as it does
    /// everywhere else.
    fn string(&mut self) -> Result<String, ParseError> {
        let start = self.at;
        self.expect(b'"')?;
        loop {
            match self.peek() {
                Some(b'"') => {
                    self.at += 1;
                    break;
                }
                Some(b'\\') => self.at += 2,
                Some(_) => self.at += 1,
                None => return Err(self.error("unterminated string")),
            }
        }
        let token = self
            .text
            .get(start..self.at)
            .ok_or_else(|| self.error("unterminated string"))?;
        serde_json::from_str(token).map_err(|error| ParseError {
            offset: start,
            reason: format!("invalid string: {error}"),
        })
    }

    /// A number, checked against the JSON grammar and read from its text
    /// with `str::parse::<f64>`, which rounds to the nearest `f64` as
    /// `JSON.parse` does.
    fn number(&mut self) -> Result<Json, ParseError> {
        let start = self.at;
        if self.peek() == Some(b'-') {
            self.at += 1;
        }
        match self.peek() {
            Some(b'0') => self.at += 1,
            Some(b'1'..=b'9') => self.digits(),
            _ => return Err(self.error("invalid number")),
        }
        if self.peek() == Some(b'.') {
            self.at += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.error("invalid number"));
            }
            self.digits();
        }
        if let Some(b'e' | b'E') = self.peek() {
            self.at += 1;
            if let Some(b'+' | b'-') = self.peek() {
                self.at += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.error("invalid number"));
            }
            self.digits();
        }
        let token = &self.text[start..self.at];
        token
            .parse::<f64>()
            .map(Json::Number)
            .map_err(|_| self.error("invalid number"))
    }

    fn digits(&mut self) {
        while let Some(b'0'..=b'9') = self.peek() {
            self.at += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Json, parse};

    #[test]
    fn nests_as_deep_as_serde_json_and_no_deeper() {
        for depth in [127, 128] {
            for (open, close) in [("[", "]"), ("{\"a\":", "}")] {
                let text = format!("{}1{}", open.repeat(depth), close.repeat(depth));
                let ours = parse(&text).is_ok();
                let theirs = serde_json::from_str::<serde_json::Value>(&text).is_ok();
                assert_eq!(ours, depth == 127, "{open} {depth}");
                assert_eq!(ours, theirs, "{open} {depth}");
            }
        }
    }

    #[test]
    fn reads_every_kind_of_value() {
        let value =
            parse(r#" {"a": [1, -2.5e3, true, false, null, "x\u00e9\n"], "b": {}} "#).unwrap();
        let object = value.as_object().unwrap();
        let a = object.get("a").unwrap().as_array().unwrap();
        assert_eq!(a[0], Json::Number(1.0));
        assert_eq!(a[1], Json::Number(-2500.0));
        assert_eq!(a[2], Json::Bool(true));
        assert_eq!(a[3], Json::Bool(false));
        assert_eq!(a[4], Json::Null);
        assert_eq!(a[5], Json::String("x\u{e9}\n".to_owned()));
        assert!(object.get("b").unwrap().as_object().unwrap().is_empty());
    }

    #[test]
    fn keeps_key_order_and_takes_the_last_of_a_repeated_key_in_its_first_place() {
        let value = parse(r#"{"z": 1, "a": 2, "z": 3}"#).unwrap();
        let members: Vec<(&str, f64)> = value
            .as_object()
            .unwrap()
            .iter()
            .map(|(key, value)| (key, value.as_f64().unwrap()))
            .collect();
        assert_eq!(members, [("z", 3.0), ("a", 2.0)]);
    }

    #[test]
    fn reads_numbers_exactly() {
        // serde_json 1.0.151 without float_roundtrip reads this as
        // 0.4463633049779483, one unit in the last place away.
        let text = "0.44636330497794835";
        assert_eq!(parse(text).unwrap(), Json::Number(text.parse().unwrap()));
        assert_eq!(
            parse("-0").unwrap().as_f64().unwrap().to_bits(),
            (-0.0f64).to_bits()
        );
        assert_eq!(parse("1E2").unwrap(), Json::Number(100.0));
    }

    #[test]
    fn refuses_what_is_not_json() {
        for text in [
            "",
            "{",
            "[1,]",
            "{\"a\" 1}",
            "01",
            "1.",
            ".5",
            "+1",
            "1e",
            "tru",
            "\"a",
            "[1] x",
            "{\"a\":1,}",
            "\"\u{1}\"",
            "NaN",
            "\"\\ud800\"",
        ] {
            assert!(parse(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn serialises_whole_numbers_as_integers() {
        let value = parse(r#"[5, 0.5, -0, 1e300]"#).unwrap();
        assert_eq!(serde_json::to_string(&value).unwrap(), "[5,0.5,0,1e+300]");
    }
}
