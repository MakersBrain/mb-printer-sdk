// SPDX-License-Identifier: AGPL-3.0-or-later
//! The numbers of a JSON text, read from their own text, for the tests that
//! check the exact read.

use convert_v5::json::Json;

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
