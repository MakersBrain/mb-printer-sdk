// SPDX-License-Identifier: AGPL-3.0-or-later
//! Whether every `{{...}}` expression of a template string parses (rule 8 of
//! `schema/studio-v6.md`).
//!
//! Two evaluators read these expressions today: `template.rs` of
//! mb-printer-core and `core/template/evaluate.ts` of mb-studio. They find an
//! expression the same way: from `{{` to the next `}}`, split at `|`, each
//! part trimmed; the first part names a field and the others are transforms
//! applied in order. A string parses here when both evaluators accept every
//! transform it names, whatever the record holds. A field that no record
//! holds is not a parse error: the record is only known when printing.
//!
//! The two trims differ: Rust's `str::trim` removes Unicode `White_Space`,
//! which has U+0085 (next line), and JavaScript's `trim` removes
//! `WhiteSpace` and `LineTerminator`, which have U+FEFF (byte order mark)
//! instead. A part whose two trims differ would name another field or
//! transform in each evaluator, so it does not parse.

/// Why a template string does not parse. Carries nothing of the string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExpressionError {
    /// `{{` without a later `}}`.
    Unclosed,
    /// A transform that one of the evaluators refuses.
    Transform,
}

/// Checks every `{{...}}` expression of `source`.
pub(crate) fn check_template(source: &str) -> Result<(), ExpressionError> {
    let mut rest = source;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let close = after.find("}}").ok_or(ExpressionError::Unclosed)?;
        let parts: Vec<&str> = after[..close].split('|').collect();
        if parts.iter().any(|part| part.trim() != js_trim(part)) {
            return Err(ExpressionError::Transform);
        }
        // The field, the first part: any text, including none (with
        // `default:` the evaluators then print the default).
        if !parts
            .iter()
            .skip(1)
            .map(|part| part.trim())
            .all(transform_parses)
        {
            return Err(ExpressionError::Transform);
        }
        rest = &after[close + 2..];
    }
    Ok(())
}

/// `text` trimmed as JavaScript's `String.prototype.trim` trims it: of
/// `WhiteSpace` (tab, vertical tab, form feed, space, U+00A0, U+FEFF and
/// the other `Zs` characters) and `LineTerminator` (line feed, carriage
/// return, U+2028, U+2029).
fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| {
        matches!(
            c,
            '\t' | '\u{0B}'
                | '\u{0C}'
                | ' '
                | '\u{A0}'
                | '\u{FEFF}'
                | '\n'
                | '\r'
                | '\u{1680}'
                | '\u{2000}'
                ..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
        )
    })
}

/// A transform both evaluators accept. Where they differ, the stricter one
/// decides: `number:` and `decimals:` take ASCII digits up to 255 (Rust parses
/// a `u8`, TypeScript `\d+`), and a `date:` pattern has no `%` other than
/// `%Y`, `%m`, `%d` and `%%` (Rust refuses a lone `%` at the end, TypeScript a
/// `%` before any other character).
fn transform_parses(transform: &str) -> bool {
    if matches!(transform, "upper" | "lower" | "trim" | "ascii") {
        return true;
    }
    if ["default:", "prefix:", "suffix:"]
        .iter()
        .any(|prefix| transform.starts_with(prefix))
    {
        return true;
    }
    if let Some(digits) = transform
        .strip_prefix("number:")
        .or_else(|| transform.strip_prefix("decimals:"))
    {
        return !digits.is_empty()
            && digits.bytes().all(|byte| byte.is_ascii_digit())
            && digits.parse::<u8>().is_ok();
    }
    if let Some(arguments) = transform.strip_prefix("if-empty:") {
        return arguments.contains(':');
    }
    if let Some(arguments) = transform.strip_prefix("if-eq:") {
        return arguments.matches(':').count() >= 2;
    }
    if let Some(pattern) = transform.strip_prefix("date:") {
        let mut characters = pattern.chars();
        while let Some(character) = characters.next() {
            if character == '%' && !matches!(characters.next(), Some('Y' | 'm' | 'd' | '%')) {
                return false;
            }
        }
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{ExpressionError, check_template};

    #[test]
    fn accepts_what_both_evaluators_accept() {
        for source in [
            "",
            "no expression }} here",
            "{{name}}",
            "{{ name | upper | trim }} and {{@date | date:%d/%m/%Y %%}}",
            "{{price | number:2}} EUR",
            "{{price | decimals:255}}",
            "{{| default:\"none\"}}",
            "{{x | prefix:a|suffix:b}}",
            "{{x | if-empty:empty:full}}",
            "{{x | if-eq:a:b:c:d}}",
            "{{a {{b}}",
            "{{\u{3000}name\u{2028} |\tupper\u{A0}}}",
        ] {
            assert_eq!(check_template(source), Ok(()), "{source:?}");
        }
    }

    #[test]
    fn refuses_what_an_evaluator_refuses() {
        assert_eq!(check_template("{{name"), Err(ExpressionError::Unclosed));
        assert_eq!(check_template("{{a}} {{b"), Err(ExpressionError::Unclosed));
        for source in [
            "{{x | shout}}",
            "{{x |}}",
            "{{x | number:}}",
            "{{x | number:256}}",
            "{{x | number:+2}}",
            "{{x | decimals:two}}",
            "{{x | if-empty:only}}",
            "{{x | if-eq:a:b}}",
            "{{x | date:%Y-%q}}",
            "{{x | date:100%}}",
            "{{x | UPPER}}",
            "{{a | upper\u{85}}}",
            "{{a\u{85} | upper}}",
            "{{a | \u{FEFF}upper}}",
        ] {
            assert_eq!(
                check_template(source),
                Err(ExpressionError::Transform),
                "{source:?}"
            );
        }
    }
}
