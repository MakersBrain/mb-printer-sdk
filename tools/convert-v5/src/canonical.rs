// SPDX-License-Identifier: AGPL-3.0-or-later
//! The canonical form of a converted document and of its report (row H6).
//!
//! It is defined by this code, and E3's TypeScript writer must produce the
//! same bytes. A value is serialised into a `serde_json::Value` and written
//! out:
//!
//! - Keys sorted by code point at every level, the element tag `type`
//!   included. `serde_json`'s `Map` is a `BTreeMap<String, _>`, whose order
//!   is the byte order of UTF-8, which is code point order, while its
//!   `preserve_order` feature is off; nothing in the workspace turns it on,
//!   and `tests/canonical.rs` fails if it does. The generated structs alone
//!   would not do: typify orders fields by their Rust names.
//! - Which fields appear follows the generated types: a scalar with a schema
//!   default is always written, an empty array or map whose default is empty
//!   is left out, and an absent optional field is left out.
//! - Two-space indent, `": "` between key and value, LF line ends and a final
//!   newline; empty arrays and objects as `[]` and `{}`.
//! - Strings in UTF-8 without escaping anything but `"`, `\`, and the
//!   control characters below U+0020: `\b`, `\t`, `\n`, `\f`, `\r` by
//!   name, the others as `\u00xx` in lower-case hex. `/`, U+007F and
//!   U+2028/U+2029 are written as they are.
//! - Integers in decimal. Floating-point numbers, which only path commands
//!   hold (W5), as ECMAScript's `Number.prototype.toString` writes them: the
//!   shortest digits that read back to the same number (the closest of
//!   them, the even one on a tie), `0` for zero and
//!   minus zero, no fraction for a whole number (`1`, not `1.0`), plain
//!   decimals from 1e-6 up to but not including 1e21, and exponents such as
//!   `1e-7` and `1e+21` outside that range. `serde_json` 1.0.151 alone would
//!   write `1.0`, `-0.0`, `1e-6` and `1e+16`, so `tests/canonical.rs` checks
//!   a table of numbers against what Node.js writes.
//!
//! So E3's writer is `JSON.stringify(value, null, 2) + "\n"` over a value
//! whose keys were sorted by code point. JavaScript's default sort compares
//! UTF-16 code units, which differs from code points only for keys outside
//! the Basic Multilingual Plane, so E3 sorts with a code point comparison.

use std::io::{self, Write};

use serde::Serialize;
use serde_json::Value;
use serde_json::ser::{Formatter, PrettyFormatter, Serializer};

/// `value` as a `serde_json::Value`, whose maps are sorted by key.
///
/// # Panics
///
/// When `value` does not serialise to JSON, which the converter's types
/// always do: their maps have string keys.
pub fn to_value<T: Serialize + ?Sized>(value: &T) -> Value {
    serde_json::to_value(value).expect("the converter's types serialise to JSON")
}

/// `value` in the canonical form.
pub fn to_bytes<T: Serialize + ?Sized>(value: &T) -> Vec<u8> {
    write(&to_value(value))
}

/// A JSON value in the canonical form.
pub fn write(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    let mut serializer = Serializer::with_formatter(&mut out, Canonical::default());
    value
        .serialize(&mut serializer)
        .expect("writing JSON into a Vec does not fail");
    out.push(b'\n');
    out
}

/// A finite number as ECMAScript's `Number.prototype.toString` writes it
/// (ECMA-262, Number::toString with radix 10).
///
/// The digits come from `serde_json`, which writes the shortest digits that
/// read back to the same number with Ryu and, as ECMAScript requires, the
/// closest of them, the even one on a tie. Rust's own `{}` and `{:e}` round a
/// tie up instead (they write 608621664822954.3 where ECMAScript writes
/// 608621664822954.2), so they are not used. Only the layout is ECMAScript's
/// here.
pub fn ecmascript_number(value: f64) -> String {
    assert!(value.is_finite(), "JSON has no infinite or NaN number");
    if value == 0.0 {
        return "0".to_owned();
    }
    let sign = if value < 0.0 { "-" } else { "" };
    let ryu = serde_json::Number::from_f64(value.abs())
        .expect("a finite number")
        .to_string();
    let (mantissa, exponent) = match ryu.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (
            mantissa,
            exponent
                .trim_start_matches('+')
                .parse::<i32>()
                .expect("serde_json writes an integer exponent"),
        ),
        None => (ryu.as_str(), 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    // value = 0.digits × 10^n, with digits free of leading and trailing zeros:
    // ECMAScript's s (the digits), k (their number) and n.
    let mut digits = format!("{whole}{fraction}");
    let mut n = i32::try_from(whole.len()).expect("a short mantissa") + exponent;
    while digits.len() > 1 && digits.starts_with('0') {
        digits.remove(0);
        n -= 1;
    }
    while digits.len() > 1 && digits.ends_with('0') {
        digits.pop();
    }
    let k = i32::try_from(digits.len()).expect("at most 17 digits");
    let body = if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        let (whole, fraction) = digits.split_at(n as usize);
        format!("{whole}.{fraction}")
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let sign = if n - 1 < 0 { '-' } else { '+' };
        let power = (n - 1).abs();
        let (first, rest) = digits.split_at(1);
        if rest.is_empty() {
            format!("{first}e{sign}{power}")
        } else {
            format!("{first}.{rest}e{sign}{power}")
        }
    };
    format!("{sign}{body}")
}

/// `serde_json`'s pretty printer with two-space indent, writing
/// floating-point numbers as ECMAScript does.
#[derive(Default)]
struct Canonical(PrettyFormatter<'static>);

impl Formatter for Canonical {
    fn write_f32<W: ?Sized + Write>(&mut self, writer: &mut W, value: f32) -> io::Result<()> {
        writer.write_all(ecmascript_number(f64::from(value)).as_bytes())
    }

    fn write_f64<W: ?Sized + Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        writer.write_all(ecmascript_number(value).as_bytes())
    }

    fn begin_array<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.begin_array(writer)
    }

    fn end_array<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_array(writer)
    }

    fn begin_array_value<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.0.begin_array_value(writer, first)
    }

    fn end_array_value<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_array_value(writer)
    }

    fn begin_object<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.begin_object(writer)
    }

    fn end_object<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_object(writer)
    }

    fn begin_object_key<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.0.begin_object_key(writer, first)
    }

    fn begin_object_value<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.begin_object_value(writer)
    }

    fn end_object_value<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_object_value(writer)
    }
}
