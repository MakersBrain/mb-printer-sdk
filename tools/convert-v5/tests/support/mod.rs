// SPDX-License-Identifier: AGPL-3.0-or-later
//! Helpers shared by the converter's tests.
#![allow(dead_code)]

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use convert_v5::json::Json;
use serde::Deserialize;
use serde::de::{Deserializer, MapAccess, SeqAccess, Visitor};

/// The repository root.
pub fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `fixtures/<folder>` of this crate.
pub fn fixtures(folder: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(folder)
}

/// The corpus names: every `<name>.mbs.json` in `fixtures/v5`, in byte order.
pub fn corpus() -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(fixtures("v5"))
        .expect("fixtures/v5")
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter_map(|name| name.strip_suffix(".mbs.json").map(str::to_owned))
        .collect();
    names.sort();
    assert_eq!(names.len(), 18, "the corpus has 18 files");
    names
}

/// The bytes of a corpus file.
pub fn corpus_file(name: &str) -> Vec<u8> {
    let path = fixtures("v5").join(format!("{name}.mbs.json"));
    fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Reads JSON and fails unless the keys of every object appear in code
/// point order, as written. A `serde_json::Value` cannot tell, because its
/// map sorts the keys again when it reads them.
struct SortedKeys;

impl<'de> Deserialize<'de> for SortedKeys {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(SortedKeys)
    }
}

impl<'de> Visitor<'de> for SortedKeys {
    type Value = SortedKeys;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self, A::Error> {
        let mut previous: Option<String> = None;
        while let Some(key) = map.next_key::<String>()? {
            if let Some(previous) = &previous
                && previous.as_str() >= key.as_str()
            {
                return Err(serde::de::Error::custom(format!(
                    "key {key:?} after {previous:?}"
                )));
            }
            map.next_value::<SortedKeys>()?;
            previous = Some(key);
        }
        Ok(SortedKeys)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self, A::Error> {
        while seq.next_element::<SortedKeys>()?.is_some() {}
        Ok(SortedKeys)
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
        Ok(SortedKeys)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
        Ok(SortedKeys)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
        Ok(SortedKeys)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Self, E> {
        Ok(SortedKeys)
    }

    fn visit_str<E>(self, _: &str) -> Result<Self, E> {
        Ok(SortedKeys)
    }

    fn visit_unit<E>(self) -> Result<Self, E> {
        Ok(SortedKeys)
    }
}

/// Fails unless every object in `json` has its keys in code point order.
pub fn assert_keys_sorted(json: &[u8]) {
    serde_json::from_slice::<SortedKeys>(json).unwrap_or_else(|error| panic!("{error}"));
    // And the checker does catch unsorted keys.
    assert!(serde_json::from_slice::<SortedKeys>(br#"{"b": 1, "a": 2}"#).is_err());
}

/// Fails unless `json` has the canonical layout: UTF-8, LF line ends, one
/// final newline, indents of two spaces, and the bytes the canonical writer
/// gives for the value they hold.
pub fn assert_canonical_text(json: &[u8]) {
    let text = std::str::from_utf8(json).expect("UTF-8");
    assert!(!text.contains('\r'), "CR in the output");
    assert!(!text.contains('\t'), "a tab in the layout");
    assert!(
        text.ends_with("}\n") && !text.ends_with("\n\n"),
        "one final newline"
    );
    for line in text.lines() {
        let indent = line.len() - line.trim_start_matches(' ').len();
        assert_eq!(indent % 2, 0, "odd indent: {line}");
    }
    let value: serde_json::Value = serde_json::from_slice(json).unwrap();
    assert_eq!(convert_v5::canonical::write(&value), json, "not canonical");
}

/// The number tokens of a JSON text, in order, strings skipped.
pub fn number_tokens(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => {
                at += 1;
                while bytes[at] != b'"' {
                    at += if bytes[at] == b'\\' { 2 } else { 1 };
                }
                at += 1;
            }
            b'-' | b'0'..=b'9' => {
                let start = at;
                while at < bytes.len()
                    && matches!(bytes[at], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
                {
                    at += 1;
                }
                tokens.push(&text[start..at]);
            }
            _ => at += 1,
        }
    }
    tokens
}

/// The numbers of a value, in document order.
pub fn numbers(value: &Json, out: &mut Vec<f64>) {
    match value {
        Json::Number(number) => out.push(*number),
        Json::Array(items) => items.iter().for_each(|item| numbers(item, out)),
        Json::Object(object) => object.iter().for_each(|(_, item)| numbers(item, out)),
        _ => {}
    }
}
