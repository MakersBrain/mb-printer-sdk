// SPDX-License-Identifier: AGPL-3.0-or-later
//! The grey conversion's shared test vector (stories E4-19 and E4-20):
//! `fixtures/grey-vector.json`, mirrored in `crates/mb-printer-core/fixtures/`,
//! holds about 1,000 colours with the grey each prints as. mb-printer-core's
//! `raster::grey_of` is held to it here; mb-studio-sdk keeps the same file for
//! mb-studio-render's conversion and mb-studio's `greyOf`, so the grey a page
//! is rendered in and the grey a colour page is prepared in are the same.
//!
//! Run with `UPDATE_GREY_VECTOR=1` to rewrite both copies; without it the
//! test compares them with the colours and greys it would write.
use mb_printer_core::raster::grey_of;
use serde_json::Value;
use std::{fs, path::Path};

const UPDATE: &str = "UPDATE_GREY_VECTOR";
const FILES: [&str; 2] = [
    "../../fixtures/grey-vector.json",
    "fixtures/grey-vector.json",
];
const DESCRIPTION: &str = "The grey a colour prints as, shared by the Studio and printer SDKs (stories E4-19 and E4-20): each entry is [red, green, blue, grey], where grey is (2126 red + 7152 green + 722 blue) / 10000 truncated, the rec709_luma of v5's renderer. mb-printer-core's raster::grey_of is held to it by crates/mb-printer-core/tests/grey_vector.rs, which writes it with UPDATE_GREY_VECTOR=1, and mb-studio-sdk keeps the same file for its own conversion. The entries are the 256 neutral greys, the six other corners of the colour cube, then 738 colours of a fixed pseudo-random sequence.";
/// The entries: 256 + 6 + 738.
const COLOURS: usize = 1_000;

/// The colours of the vector, in order.
fn colours() -> Vec<[u8; 3]> {
    let mut colours: Vec<[u8; 3]> = (0..=255).map(|value| [value, value, value]).collect();
    colours.extend([
        [255, 0, 0],
        [0, 255, 0],
        [0, 0, 255],
        [255, 255, 0],
        [0, 255, 255],
        [255, 0, 255],
    ]);
    let mut state = 0x4d42_4734_u32;
    let mut next = || {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (state >> 24) as u8
    };
    while colours.len() < COLOURS {
        colours.push([next(), next(), next()]);
    }
    colours
}

/// The file as the update writes it: one entry to a line.
fn text() -> String {
    let entries: Vec<String> = colours()
        .into_iter()
        .map(|[red, green, blue]| {
            format!(
                "    [{red}, {green}, {blue}, {}]",
                grey_of(red, green, blue)
            )
        })
        .collect();
    format!(
        "{{\n  \"spdxLicense\": \"AGPL-3.0-or-later\",\n  \"description\": {},\n  \"colours\": [\n{}\n  ]\n}}\n",
        Value::from(DESCRIPTION),
        entries.join(",\n")
    )
}

/// v5's `rec709_luma` (mb-studio-render `src/v5/resources.rs`), written out
/// again here, so that the vector is checked against the rule and not only
/// against `grey_of`.
fn rec709_luma([red, green, blue]: [u8; 3]) -> u8 {
    ((2126 * u64::from(red) + 7152 * u64::from(green) + 722 * u64::from(blue)) / 10_000) as u8
}

#[test]
fn grey_of_gives_every_grey_of_the_shared_vector() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let expected = text();
    if std::env::var_os(UPDATE).is_some() {
        for file in FILES {
            fs::write(manifest.join(file), &expected).unwrap();
        }
        return;
    }
    let written = include_str!("../fixtures/grey-vector.json");
    let file: Value = serde_json::from_str(written).unwrap();
    let entries = file["colours"].as_array().unwrap();
    assert_eq!(entries.len(), COLOURS);
    for entry in entries {
        let values: Vec<u8> = entry
            .as_array()
            .unwrap()
            .iter()
            .map(|value| u8::try_from(value.as_u64().unwrap()).unwrap())
            .collect();
        let [red, green, blue, grey] = values[..] else {
            panic!("not [red, green, blue, grey]: {entry}");
        };
        assert_eq!(grey_of(red, green, blue), grey, "{entry}");
        assert_eq!(rec709_luma([red, green, blue]), grey, "{entry}");
    }
    assert_eq!(
        written, expected,
        "fixtures/grey-vector.json differs from what the test writes; run with {UPDATE}=1 if the change is intended"
    );
    // Every grey from 0 to 255 is somewhere in the vector, and colours
    // that are not neutral reach both ends of the truncation.
    let greys: std::collections::BTreeSet<u8> = colours()
        .into_iter()
        .map(|[red, green, blue]| grey_of(red, green, blue))
        .collect();
    assert_eq!(greys.len(), 256);
    let fractions: std::collections::BTreeSet<u64> = colours()
        .into_iter()
        .skip(256)
        .map(|[red, green, blue]| {
            (2126 * u64::from(red) + 7152 * u64::from(green) + 722 * u64::from(blue)) % 10_000
        })
        .collect();
    assert!(fractions.iter().any(|&rest| rest > 9_000));
    assert!(fractions.iter().any(|&rest| rest < 1_000));
}
