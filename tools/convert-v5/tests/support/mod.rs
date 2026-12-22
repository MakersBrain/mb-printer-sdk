// SPDX-License-Identifier: AGPL-3.0-or-later
//! Helpers shared by the converter's tests.
#![allow(dead_code)]

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use mb_studio_render::model::{Container, DocumentLimits, ErrorCode, validate};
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
    // The exact read: serde_json would misread some path values (see the
    // README, "Reading numbers exactly").
    let value = convert_v5::json::parse(text).unwrap().to_value();
    assert_eq!(convert_v5::canonical::write(&value), json, "not canonical");
}

/// What `model::validate` still refuses in a converted document until the
/// rest of the converter lands, as (error code, JSON pointer), sorted.
fn expected_unmapped(document: &serde_json::Value) -> Vec<(ErrorCode, String)> {
    let mut expected = Vec::new();
    for (p, page) in document["pages"].as_array().unwrap().iter().enumerate() {
        for (e, element) in page["elements"].as_array().unwrap().iter().enumerate() {
            let at = format!("/pages/{p}/elements/{e}");
            match element["type"].as_str().unwrap() {
                // E1-15 writes the resources.
                "image" | "svg" => expected.push((ErrorCode::Reference, format!("{at}/resource"))),
                // E1-15 maps the line's stroke paint.
                "line" => expected.push((
                    ErrorCode::Reference,
                    format!("{at}/stroke/paint/color/swatch"),
                )),
                _ => {}
            }
        }
    }
    // E1-15 writes the resources of embedded fonts too.
    let fonts = document["fonts"].as_array().into_iter().flatten();
    for (f, font) in fonts.enumerate() {
        if font["source"].get("resource").is_some() {
            expected.push((ErrorCode::Reference, format!("/fonts/{f}/source/resource")));
        }
    }
    expected.sort();
    expected
}

/// Checks a converted document against `model::validate` while E1-15 to
/// E1-17 are not done.
///
/// The document fails the schema only for its missing output profile (E1-17).
/// With a placeholder profile, it fails the rules only for the references the
/// later stories resolve (see [`expected_unmapped`]). With placeholders for
/// those too (test data, never converter output: the v5 file's own resource
/// for each hash an image, an SVG or a font names, a swatch for
/// `UNMAPPED_PAINT`), it passes the whole validation. `input` is the v5 file,
/// whose resources the placeholders use.
pub fn assert_valid_but_unmapped(bytes: &[u8], input: &[u8]) {
    use serde_json::{Value, json};
    assert_eq!(
        convert_v5::UNMAPPED.len(),
        2,
        "update this check as stories map areas"
    );
    let limits = DocumentLimits::default();
    let errors = validate(bytes, Container::Flat, &limits).unwrap_err();
    let places: Vec<(ErrorCode, Option<&str>)> = errors
        .iter()
        .map(|error| (error.code, error.details.field.as_deref()))
        .collect();
    assert_eq!(
        places,
        [(ErrorCode::Schema, Some("/outputs"))],
        "{errors:?}"
    );

    let mut value: Value = serde_json::from_slice(bytes).unwrap();
    value["outputs"] = json!([{
        "id": "placeholder-profile",
        "name": "Placeholder",
        "kind": "thermal",
        "colour": {"space": "mono"},
        "dpi": 203
    }]);
    let expected = expected_unmapped(&value);
    match validate(
        serde_json::to_vec(&value).unwrap(),
        Container::Flat,
        &limits,
    ) {
        Ok(_) => assert!(expected.is_empty(), "expected {expected:?}"),
        Err(errors) => {
            let mut found: Vec<(ErrorCode, String)> = errors
                .iter()
                .map(|error| (error.code, error.details.field.clone().unwrap_or_default()))
                .collect();
            found.sort();
            assert_eq!(found, expected, "{errors:?}");
        }
    }

    let source: Value = serde_json::from_slice(input).unwrap();
    let mut hashes = std::collections::BTreeSet::new();
    for font in value["fonts"].as_array().into_iter().flatten() {
        if let Some(hash) = font["source"].get("resource") {
            hashes.insert(hash.as_str().unwrap().to_owned());
        }
    }
    let mut swatch = false;
    for element in value["pages"][0]["elements"].as_array().unwrap() {
        match element["type"].as_str().unwrap() {
            "image" | "svg" => {
                hashes.insert(element["resource"].as_str().unwrap().to_owned());
            }
            "line" => swatch = true,
            _ => {}
        }
    }
    let resources: Vec<Value> = hashes
        .iter()
        .map(|hash| {
            // The v5 file's resource with that hash, or a font only the
            // editor state holds, whose bytes have that hash.
            let (media_type, data) = source["resources"]
                .as_array()
                .unwrap()
                .iter()
                .find(|resource| resource["sha256"] == json!(hash))
                .map(|resource| (&resource["mediaType"], &resource["dataBase64"]))
                .or_else(|| {
                    source["extensions"]["makersbrain.editor:state"]["fonts"]
                        .as_array()?
                        .iter()
                        .find(|font| {
                            font["data"].as_str().is_some_and(|data| {
                                sha256_hex(&base64_bytes(data)) == hash.as_str()
                            })
                        })
                        .map(|font| (&font["mimeType"], &font["data"]))
                })
                .expect("the v5 file or its editor state has the resource");
            let data = data.as_str().unwrap();
            json!({
                "sha256": hash,
                "mediaType": media_type,
                "byteLength": base64_length(data),
                "dataBase64": data
            })
        })
        .collect();
    value["resources"] = Value::Array(resources);
    if swatch {
        value["swatches"] = json!([{
            "id": convert_v5::UNMAPPED_PAINT,
            "name": "Placeholder",
            "color": "#000000"
        }]);
    }
    validate(
        serde_json::to_vec(&value).unwrap(),
        Container::Flat,
        &limits,
    )
    .unwrap_or_else(|errors| panic!("{errors:?}"));
}

/// The number of bytes standard base64 text holds.
fn base64_length(data: &str) -> usize {
    let padding = data.bytes().rev().take_while(|byte| *byte == b'=').count();
    data.len() / 4 * 3 - padding
}

/// The bytes of standard base64 text with padding.
fn base64_bytes(data: &str) -> Vec<u8> {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let values: Vec<u32> = data
        .bytes()
        .filter(|byte| *byte != b'=')
        .map(|byte| {
            let at = DIGITS.iter().position(|digit| *digit == byte);
            u32::try_from(at.expect("base64")).unwrap()
        })
        .collect();
    let mut bytes = Vec::new();
    for chunk in values.chunks(4) {
        let value = chunk
            .iter()
            .enumerate()
            .fold(0, |value, (index, digit)| value | digit << (18 - 6 * index));
        for index in 0..chunk.len().saturating_sub(1) {
            bytes.push(u8::try_from(value >> (16 - 8 * index) & 0xff).unwrap());
        }
    }
    bytes
}

/// The SHA-256 of `bytes` in lower-case hex.
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}
