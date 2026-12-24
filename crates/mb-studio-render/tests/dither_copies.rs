// SPDX-License-Identifier: AGPL-3.0-or-later
//! `raster.rs` exists twice until phase 4 moves the dithering to
//! mb-printer-core: in `mb_studio_render::v5::raster`, whose dithering ends
//! the v5 render, and in `mb_printer_core::raster`. This test holds the two
//! copies to the same bits (story E2-12): every render golden of
//! `fixtures/wasm/render-goldens.json`, rendered to its grey canvas, dithers
//! to the same dots with each copy, for every dithering mode.
use mb_printer_core::raster as printer;
use mb_studio_render::v5::{Document, limits::ProcessingLimits, raster as studio, render};
use serde_json::Value;
use std::{fs, path::Path};

/// The same mode on the printer side.
fn printer_mode(mode: studio::Dither) -> printer::Dither {
    match mode {
        studio::Dither::Auto => printer::Dither::Auto,
        studio::Dither::Threshold(level) => printer::Dither::Threshold(level),
        studio::Dither::Bayer2 => printer::Dither::Bayer2,
        studio::Dither::Bayer4 => printer::Dither::Bayer4,
        studio::Dither::FloydSteinberg => printer::Dither::FloydSteinberg,
        studio::Dither::Atkinson => printer::Dither::Atkinson,
    }
}

#[test]
fn both_copies_of_raster_dither_the_render_goldens_to_the_same_bits() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/wasm/render-goldens.json");
    let goldens: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let cases = goldens["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 6, "the render goldens have six documents");
    let modes = [
        studio::Dither::Auto,
        studio::Dither::Threshold(1),
        studio::Dither::Threshold(128),
        studio::Dither::Threshold(200),
        studio::Dither::Threshold(255),
        studio::Dither::Bayer2,
        studio::Dither::Bayer4,
        studio::Dither::FloydSteinberg,
        studio::Dither::Atkinson,
    ];
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let document = Document::from_json(&case["document"].to_string()).unwrap();
        let options = render::options_for_document(&document);
        let grey =
            render::render_gray_with_limits(&document, options, &ProcessingLimits::default())
                .unwrap_or_else(|error| panic!("{name}: {error}"));
        // The grey canvas, dithered with the document's own setting, is the
        // render the golden records.
        assert_eq!(
            grey.dither(options.dither).unwrap(),
            render::render_with_limits(&document, options, &ProcessingLimits::default()).unwrap(),
            "{name}"
        );
        let copy = printer::GrayRaster {
            width: grey.width,
            height: grey.height,
            pixels: grey.pixels.clone(),
        };
        let mut inked = 0;
        for mode in modes {
            let ours = grey.dither(mode).unwrap();
            let theirs = copy.dither(printer_mode(mode)).unwrap();
            assert_eq!(
                (ours.width, ours.height),
                (theirs.width, theirs.height),
                "{name} {mode:?}"
            );
            assert!(
                ours.pixels == theirs.pixels,
                "{name} {mode:?}: the copies dither differently"
            );
            assert_eq!(
                ours.pack_msb().unwrap(),
                theirs.pack_msb().unwrap(),
                "{name} {mode:?}"
            );
            inked += usize::from(ours.pixels.contains(&1));
        }
        assert!(inked > 0, "{name} dithers to white in every mode");
    }
}
