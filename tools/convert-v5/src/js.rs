// SPDX-License-Identifier: AGPL-3.0-or-later
//! The JavaScript the editor's decoder relies on, ported exactly: number
//! rounding (`Math.round`, the editor's `mm`), `String(value)`, string
//! lengths in UTF-16 code units, and the colour helpers `sdkColour` and
//! `fromSdkColour` (mb-studio `packages/studio-editor/src/core/colour.ts:38-57`),
//! with a variant of `sdkColour` that keeps the alpha (W4).

use crate::canonical::ecmascript_number;
use crate::json::Json;

/// `Math.round`: the nearest integer, a half rounded up (towards +∞), and
/// minus zero for a number in [-0.5, -0], as ECMAScript specifies.
pub(crate) fn round(value: f64) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let floor = value.floor();
    // value - floor is exact for every finite f64.
    let rounded = if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    };
    if rounded == 0.0 && value.is_sign_negative() {
        -0.0
    } else {
        rounded
    }
}

/// `Math.sign`: -1, 1, or the value itself for ±0 and NaN.
fn sign(value: f64) -> f64 {
    if value > 0.0 {
        1.0
    } else if value < 0.0 {
        -1.0
    } else {
        value
    }
}

/// The editor's `mm`, millimetres to micrometres, half away from zero
/// (`sdk-document.ts:67`).
pub(crate) fn mm(value: f64) -> f64 {
    sign(value) * (value.abs() * 1000.0 + 0.5).floor()
}

/// The editor's `fromMm`, micrometres to millimetres (`sdk-document.ts:68`).
pub(crate) fn from_mm(value: f64) -> f64 {
    value / 1000.0
}

/// `ToUint32`, as `value >>> 0` applies it: the integer part, wrapped modulo
/// 2^32; 0 for NaN and the infinities.
pub(crate) fn to_uint32(value: f64) -> u32 {
    if !value.is_finite() {
        return 0;
    }
    let wrapped = value.trunc().rem_euclid(4_294_967_296.0);
    // `rem_euclid` leaves a whole number in [0, 2^32).
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let wrapped = wrapped as u32;
    wrapped
}

/// `Number.isSafeInteger`.
pub(crate) fn is_safe_integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0
}

/// `Number.isInteger`.
pub(crate) fn is_integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0
}

/// A string's `length`: its UTF-16 code units.
pub(crate) fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// A number as `String(number)` writes it.
pub(crate) fn number_string(value: f64) -> String {
    if value.is_nan() {
        "NaN".to_owned()
    } else if value.is_infinite() {
        if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned()
    } else {
        ecmascript_number(value)
    }
}

/// `String(value)` of a JSON value: an array joins its items' strings with
/// commas, `null` items as empty strings, and an object is
/// `[object Object]`.
pub(crate) fn string(value: &Json) -> String {
    match value {
        Json::Null => "null".to_owned(),
        Json::Bool(value) => value.to_string(),
        Json::Number(value) => number_string(*value),
        Json::String(text) => text.clone(),
        Json::Array(items) => items
            .iter()
            .map(|item| match item {
                Json::Null => String::new(),
                other => string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Json::Object(_) => "[object Object]".to_owned(),
    }
}

/// A character of JavaScript's `\s` and `String.prototype.trim`:
/// WhiteSpace and LineTerminator of ECMA-262.
fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// The named colours `sdkColour` knows.
const NAMED: &[(&str, &str)] = &[
    ("black", "#000000"),
    ("white", "#ffffff"),
    ("red", "#ff0000"),
    ("green", "#008000"),
    ("lime", "#00ff00"),
    ("blue", "#0000ff"),
    ("yellow", "#ffff00"),
    ("cyan", "#00ffff"),
    ("aqua", "#00ffff"),
    ("magenta", "#ff00ff"),
    ("fuchsia", "#ff00ff"),
    ("gray", "#808080"),
    ("grey", "#808080"),
    ("silver", "#c0c0c0"),
    ("maroon", "#800000"),
    ("navy", "#000080"),
    ("olive", "#808000"),
    ("purple", "#800080"),
    ("teal", "#008080"),
    ("orange", "#ffa500"),
];

/// The editor's `sdkColour` (`core/colour.ts:38-52`): `#rrggbb` for a CSS hex,
/// `rgb()`/`rgba()` or a named colour, the alpha dropped; `None` for
/// anything else. A channel that `parseFloat` cannot read is written `NaN`,
/// as the editor writes it.
///
/// One difference: the editor looks a named colour up in a plain object
/// (`named[text]`), so a name that `Object.prototype` has, such as
/// `constructor`, `toString` or `__proto__`, gives that member, a function
/// or `Object.prototype` itself, where this gives `None`. Where the
/// converter uses the result the two agree: no such member equals a
/// colour string (the `lossless` comparisons), and `JSON.stringify` leaves
/// out a function (the comparison of runs). A run saved with the colour
/// `__proto__` would be written by the editor as `"color": {}`, which
/// mb-printer-core refuses, so no file the converter reads has one. Code
/// that writes a colour (E1-15) must not take `None` for what the editor
/// wrote for such a name.
pub(crate) fn sdk_colour(value: &str) -> Option<String> {
    let text = value.trim_matches(is_space).to_lowercase();
    if let Some((_, hex)) = NAMED.iter().find(|(name, _)| *name == text) {
        return Some((*hex).to_owned());
    }
    if let Some(hex) = text.strip_prefix('#') {
        let digits: Vec<char> = hex.chars().collect();
        let all_hex = digits.iter().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
        if all_hex && (digits.len() == 3 || digits.len() == 4) {
            return Some(format!(
                "#{0}{0}{1}{1}{2}{2}",
                digits[0], digits[1], digits[2]
            ));
        }
        if all_hex && (digits.len() == 6 || digits.len() == 8) {
            return Some(format!("#{}", &hex[..6]));
        }
    }
    let ([red, green, blue], _) = rgb_channels(&text)?;
    Some(format!(
        "#{}{}{}",
        hex2(channel(red)),
        hex2(channel(green)),
        hex2(channel(blue))
    ))
}

/// [`sdk_colour`] keeping the alpha (W4): the same colours, read the same
/// way, as `#rrggbb` when opaque and `#rrggbbaa` otherwise, the alpha in the
/// lower-case hex digits of `round(alpha × 255)`. The alpha is that of
/// `#rgba`, `#rrggbbaa`, or the fourth value of `rgb()` and `rgba()`, a
/// number or a percentage clamped to 0 to 1, as CSS and resvg read it.
/// `transparent`, which `sdk_colour` does not read, is `#00000000`, the
/// colour CSS and resvg give it.
///
/// `None` for anything [`sdk_colour`] does not read, and for a colour it
/// writes with `NaN` (a channel or alpha `parseFloat` cannot read), which no
/// SVG renderer reads either.
pub(crate) fn sdk_colour_alpha(value: &str) -> Option<String> {
    let text = value.trim_matches(is_space).to_lowercase();
    if text == "transparent" {
        return Some("#00000000".to_owned());
    }
    let (rgb, alpha) = if let Some(hex) = text.strip_prefix('#') {
        let digits: Vec<char> = hex.chars().collect();
        let all_hex = digits.iter().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
        match digits.len() {
            3 | 4 if all_hex => (
                sdk_colour(&text)?,
                digits
                    .get(3)
                    .map(|digit| format!("{digit}{digit}"))
                    .unwrap_or_else(|| "ff".to_owned()),
            ),
            6 | 8 if all_hex => (
                format!("#{}", &hex[..6]),
                hex.get(6..).unwrap_or("ff").to_owned(),
            ),
            _ => return None,
        }
    } else if let Some((_, hex)) = NAMED.iter().find(|(name, _)| *name == text) {
        ((*hex).to_owned(), "ff".to_owned())
    } else {
        let (_, alpha) = rgb_channels(&text)?;
        let rgb = sdk_colour(&text)?;
        let alpha = match alpha {
            None => 1.0,
            Some(token) => match token.strip_suffix('%') {
                Some(number) => parse_float(number) / 100.0,
                None => parse_float(token),
            },
        };
        if alpha.is_nan() {
            return None;
        }
        (rgb, hex2(alpha.clamp(0.0, 1.0) * 255.0))
    };
    if rgb.contains("NaN") {
        return None;
    }
    Some(if alpha == "ff" {
        rgb
    } else {
        format!("{rgb}{alpha}")
    })
}

/// A colour of [`sdk_colour_alpha`] with its alpha multiplied by `opacity`,
/// 0 to 1, as an SVG `stop-opacity` multiplies a stop's colour.
pub(crate) fn with_opacity(colour: &str, opacity: f64) -> String {
    let alpha = colour
        .get(7..9)
        .and_then(|alpha| u8::from_str_radix(alpha, 16).ok())
        .unwrap_or(255);
    let alpha = hex2(f64::from(alpha) * opacity.clamp(0.0, 1.0));
    if alpha == "ff" {
        colour[..7].to_owned()
    } else {
        format!("{}{alpha}", &colour[..7])
    }
}

/// The three channels of `rgb(...)` or `rgba(...)`, and the alpha token if
/// there is one, as the editor's pattern
/// `^rgba?\(\s*([\d.]+%?)[\s,]+([\d.]+%?)[\s,]+([\d.]+%?)(?:\s*[,/]\s*[\d.]+%?)?\s*\)$`
/// finds them. Its parts cannot overlap, so one pass finds what the
/// pattern finds.
fn rgb_channels(text: &str) -> Option<([&str; 3], Option<&str>)> {
    let rest = text
        .strip_prefix("rgba(")
        .or_else(|| text.strip_prefix("rgb("))?;
    let rest = rest.trim_start_matches(is_space);
    let (red, rest) = number_token(rest)?;
    let rest = separator(rest)?;
    let (green, rest) = number_token(rest)?;
    let rest = separator(rest)?;
    let (blue, rest) = number_token(rest)?;
    let mut rest = rest.trim_start_matches(is_space);
    let mut alpha = None;
    if let Some(after) = rest.strip_prefix([',', '/']) {
        let (token, after) = number_token(after.trim_start_matches(is_space))?;
        alpha = Some(token);
        rest = after.trim_start_matches(is_space);
    }
    (rest == ")").then_some(([red, green, blue], alpha))
}

/// `[\d.]+%?` at the start of `text`, and what follows it.
fn number_token(text: &str) -> Option<(&str, &str)> {
    let digits = text
        .bytes()
        .take_while(|b| b.is_ascii_digit() || *b == b'.')
        .count();
    if digits == 0 {
        return None;
    }
    let end = if text[digits..].starts_with('%') {
        digits + 1
    } else {
        digits
    };
    Some((&text[..end], &text[end..]))
}

/// `[\s,]+` at the start of `text`, and what follows it.
fn separator(text: &str) -> Option<&str> {
    let rest = text.trim_start_matches(|c: char| is_space(c) || c == ',');
    (rest.len() < text.len()).then_some(rest)
}

/// A channel token as the editor reads it: `parseFloat`, times 255/100 for
/// a percentage.
fn channel(token: &str) -> f64 {
    match token.strip_suffix('%') {
        Some(number) => parse_float(number) * 255.0 / 100.0,
        None => parse_float(token),
    }
}

/// `parseFloat` of a run of digits and dots: the longest prefix of digits,
/// at most one dot and more digits, with at least one digit; NaN without.
fn parse_float(token: &str) -> f64 {
    let integer: String = token.chars().take_while(char::is_ascii_digit).collect();
    let rest = &token[integer.len()..];
    let fraction: String = match rest.strip_prefix('.') {
        Some(after) => after.chars().take_while(char::is_ascii_digit).collect(),
        None => String::new(),
    };
    if integer.is_empty() && fraction.is_empty() {
        return f64::NAN;
    }
    let integer = if integer.is_empty() { "0" } else { &integer };
    let fraction = if fraction.is_empty() { "0" } else { &fraction };
    format!("{integer}.{fraction}")
        .parse()
        .expect("digits, a dot and digits are a number")
}

/// The editor's `hex2`: the channel rounded and clamped to 0..255, in two
/// lower-case hex digits; NaN stays `NaN`, as `Number.prototype.toString`
/// writes it.
fn hex2(value: f64) -> String {
    let rounded = round(value);
    if rounded.is_nan() {
        return "NaN".to_owned();
    }
    let clamped = rounded.clamp(0.0, 255.0);
    // A whole number from 0 to 255.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let byte = clamped as u8;
    format!("{byte:02x}")
}

/// The editor's `fromSdkColour` (`core/colour.ts:55-57`): a `#rrggbb` string
/// in lower case, anything else `None`.
pub(crate) fn from_sdk_colour(value: Option<&str>) -> Option<String> {
    let text = value?;
    let hex = text.strip_prefix('#')?;
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| text.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::{
        from_sdk_colour, mm, parse_float, round, sdk_colour, sdk_colour_alpha, string, to_uint32,
        with_opacity,
    };
    use crate::json::parse;

    #[test]
    fn to_uint32_is_unsigned_shift_by_zero() {
        // What `value >>> 0` gives in JavaScript.
        for (value, expected) in [
            (7.6, 7),
            (-1.0, 4_294_967_295),
            (-7.6, 4_294_967_289),
            (4_294_967_296.0, 0),
            (4_294_967_297.5, 1),
            (-0.0, 0),
            (f64::NAN, 0),
            (f64::INFINITY, 0),
        ] {
            assert_eq!(to_uint32(value), expected, "{value}");
        }
    }

    #[test]
    fn rounds_as_math_round() {
        assert_eq!(round(2.5), 3.0);
        assert_eq!(round(-2.5), -2.0);
        assert_eq!(round(0.49999999999999994), 0.0);
        assert_eq!(round(1200.0000000000002), 1200.0);
        // Math.round gives -0 for [-0.5, -0] and +0 for [+0, 0.5).
        for (value, negative) in [
            (-0.5, true),
            (-0.3, true),
            (-0.0, true),
            (0.0, false),
            (0.3, false),
        ] {
            let rounded = round(value);
            assert_eq!(rounded, 0.0, "{value}");
            assert_eq!(rounded.is_sign_negative(), negative, "{value}");
        }
        assert_eq!(round(-0.5000000000000001), -1.0);
    }

    #[test]
    fn mm_rounds_half_away_from_zero() {
        assert_eq!(mm(1.0005), 1001.0);
        assert_eq!(mm(-1.0005), -1001.0);
        assert_eq!(mm(0.0), 0.0);
    }

    #[test]
    fn string_is_javascript_string() {
        let cases = [
            ("[\"cover\"]", "cover"),
            ("[[\"a\"], null, 1]", "a,,1"),
            ("{}", "[object Object]"),
            ("null", "null"),
            ("1e21", "1e+21"),
            ("0.5", "0.5"),
            ("true", "true"),
        ];
        for (json, expected) in cases {
            assert_eq!(string(&parse(json).unwrap()), expected, "{json}");
        }
    }

    #[test]
    fn sdk_colour_is_the_editors() {
        let cases = [
            ("Red", Some("#ff0000")),
            ("  #ABC ", Some("#aabbcc")),
            ("#abcd", Some("#aabbcc")),
            ("#11223344", Some("#112233")),
            ("#12345", None),
            ("rgb(255, 128, 0)", Some("#ff8000")),
            ("rgba(10%,20%,30%,0.5)", Some("#1a334d")),
            ("rgb(1 2 3 / 50%)", Some("#010203")),
            ("rgb(300, -1, 0)", None),
            ("rgb(300, 1.5.5, 0)", Some("#ff0200")),
            ("rgb(., 1, 1)", Some("#NaN0101")),
            ("rgb(1 2 3 4)", None),
            ("transparent", None),
            ("\u{feff}blue\u{3000}", Some("#0000ff")),
            ("\u{85}blue", None),
        ];
        for (input, expected) in cases {
            assert_eq!(sdk_colour(input).as_deref(), expected, "{input:?}");
        }
    }

    #[test]
    fn sdk_colour_alpha_keeps_the_alpha_of_the_same_colours() {
        let cases = [
            ("Red", Some("#ff0000")),
            ("  #ABC ", Some("#aabbcc")),
            ("#abcd", Some("#aabbccdd")),
            ("#abcf", Some("#aabbcc")),
            ("#11223344", Some("#11223344")),
            ("#112233ff", Some("#112233")),
            ("#12345", None),
            ("rgb(255, 128, 0)", Some("#ff8000")),
            ("rgba(10%,20%,30%,0.5)", Some("#1a334d80")),
            ("rgba(200, 0, 0, 0.5)", Some("#c8000080")),
            ("rgb(1 2 3 / 50%)", Some("#01020380")),
            ("rgba(1, 2, 3, 1.5)", Some("#010203")),
            ("rgba(1, 2, 3, 0)", Some("#01020300")),
            ("rgb(300, 1.5.5, 0)", Some("#ff0200")),
            ("rgb(., 1, 1)", None),
            ("rgba(1, 1, 1, .)", None),
            ("rgb(1 2 3 4)", None),
            ("transparent", Some("#00000000")),
            (" Transparent ", Some("#00000000")),
            ("none", None),
            ("rebeccapurple", None),
        ];
        for (input, expected) in cases {
            assert_eq!(sdk_colour_alpha(input).as_deref(), expected, "{input:?}");
            // The same colour as sdkColour, opaque.
            if let (Some(opaque), Some(alpha)) = (sdk_colour(input), sdk_colour_alpha(input)) {
                assert_eq!(opaque, alpha[..7], "{input:?}");
            }
        }
    }

    #[test]
    fn opacity_multiplies_the_alpha() {
        assert_eq!(with_opacity("#ffffff", 0.5), "#ffffff80");
        assert_eq!(with_opacity("#ffffff80", 0.5), "#ffffff40");
        assert_eq!(with_opacity("#123456", 1.0), "#123456");
        assert_eq!(with_opacity("#123456", 0.0), "#12345600");
        assert_eq!(with_opacity("#12345680", 2.0), "#12345680");
    }

    #[test]
    fn parse_float_reads_a_prefix() {
        assert_eq!(parse_float("1.2.3"), 1.2);
        assert_eq!(parse_float(".5"), 0.5);
        assert_eq!(parse_float("5."), 5.0);
        assert!(parse_float(".").is_nan());
    }

    #[test]
    fn from_sdk_colour_reads_six_hex_digits() {
        assert_eq!(from_sdk_colour(Some("#AbCdEf")).as_deref(), Some("#abcdef"));
        assert_eq!(from_sdk_colour(Some("#abc")), None);
        assert_eq!(from_sdk_colour(Some("#abcdef\n")), None);
        assert_eq!(from_sdk_colour(None), None);
    }
}
