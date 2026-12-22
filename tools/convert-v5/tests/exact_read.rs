// SPDX-License-Identifier: AGPL-3.0-or-later
//! Story E1-13: why the converter reads numbers from their text.
//!
//! `serde_json` without `float_roundtrip`, as this workspace builds it,
//! reads 47 numbers of `shapes-drawn.mbs.json` one unit in the last place
//! away from the number `JSON.parse` reads. `convert_v5::json::parse` reads
//! every one exactly, and those numbers are path values of the editor view,
//! so a converter built on plain `serde_json` would write different digits
//! than E3's writer, which reads the file in JavaScript.

mod support;

use std::collections::BTreeSet;

use convert_v5::canonical::ecmascript_number;
use convert_v5::editor_view::ElementKind;
use convert_v5::json::{self, Json};
use support::corpus_file;

/// The number tokens of a JSON text, in order, strings skipped.
fn number_tokens(text: &str) -> Vec<&str> {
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
fn numbers(value: &Json, out: &mut Vec<f64>) {
    match value {
        Json::Number(number) => out.push(*number),
        Json::Array(items) => items.iter().for_each(|item| numbers(item, out)),
        Json::Object(object) => object.iter().for_each(|(_, item)| numbers(item, out)),
        _ => {}
    }
}

#[test]
fn plain_serde_json_misreads_47_path_values_that_the_exact_read_keeps() {
    let bytes = corpus_file("shapes-drawn");
    let text = std::str::from_utf8(&bytes).unwrap();
    let tokens = number_tokens(text);
    let mut exact = Vec::new();
    numbers(&json::parse(text).unwrap(), &mut exact);
    assert_eq!(tokens.len(), exact.len());

    let mut misread = Vec::new();
    for (token, exact) in tokens.iter().zip(&exact) {
        // The exact read is the correctly rounded number of the text, and
        // writes back as the text: the editor wrote the shortest digits.
        assert_eq!(
            exact.to_bits(),
            token.parse::<f64>().unwrap().to_bits(),
            "{token}"
        );
        assert_eq!(ecmascript_number(*exact), *token);
        let plain: f64 = serde_json::from_str(token).unwrap();
        if plain.to_bits() != exact.to_bits() {
            // One unit in the last place away, so it writes other digits.
            assert_eq!(plain.to_bits().abs_diff(exact.to_bits()), 1, "{token}");
            assert_ne!(ecmascript_number(plain), *token);
            misread.push((*token, *exact));
        }
    }
    assert_eq!(misread.len(), 47, "{misread:?}");

    // Every misread number is a path command value of the editor view,
    // which carries the exact one.
    let (view, _) = convert_v5::editor_view(&bytes).unwrap();
    let path_values: BTreeSet<u64> = view
        .elements
        .iter()
        .filter_map(|element| match &element.kind {
            ElementKind::Path(path) => Some(path),
            _ => None,
        })
        .flat_map(|path| path.commands.iter().flat_map(|command| &command.values))
        .map(|value| value.to_bits())
        .collect();
    for (token, exact) in &misread {
        assert!(
            path_values.contains(&exact.to_bits()),
            "{token} is not a path value of the view"
        );
    }
}
