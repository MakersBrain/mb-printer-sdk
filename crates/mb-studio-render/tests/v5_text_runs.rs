// SPDX-License-Identifier: AGPL-3.0-or-later
//! Document v5: text in styled runs, with an embedded face and with the built-in one.
use mb_studio_render::v5::document::{Element, TextRun};
use mb_studio_render::v5::raster::MonoRaster;
use mb_studio_render::v5::{Document, ValidationError, materialize, render};
use std::collections::BTreeMap;

/// ttf-parser's AGPL-compatible demo font (upright), the same face the render tests embed.
const DEMO_FONT: &str = include_str!("fixtures/demo-font.ttf.base64");
const DEMO_SHA: &str = "cb40a3b0aed56dbd2465355ff5ac53ea5e6b567877132844d8f780fd600bdade";

/// A 30 x 15 mm label with one text box; `extra` (`,"key":value...`) overrides its fields.
fn label(version: u8, embedded: bool, text: &str, extra: &str) -> Document {
    let font = if embedded {
        r#""fontResource":"demo","#
    } else {
        ""
    };
    let mut value: serde_json::Value = serde_json::from_str(&format!(
        r#"{{"version":{version},"name":"runs","media":{{"width":30000,"height":15000,"unit":"micrometre","dpi":254,"orientation":"landscape","printableBounds":{{"x":0,"y":0,"width":30000,"height":15000}},"shape":"rectangle"}},"coordinateSystem":{{"unit":"micrometre","origin":"top-left","rounding":"half-away-from-zero"}},"elements":[{{"type":"text","id":"t","transform":{{"x":2000,"y":2000,"width":26000,"height":11000}},"zOrder":0,"text":{text},{font}"fontSize":4000,"horizontalAlign":"center","verticalAlign":"middle","overflow":"clip"}}],"resources":[{{"id":"demo","mediaType":"font/ttf","sha256":"{DEMO_SHA}","dataBase64":"{DEMO_FONT}"}}],"fields":[],"extensions":{{}}}}"#,
        text = serde_json::to_string(text).unwrap(),
    ))
    .unwrap();
    let extra: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&format!("{{{}}}", extra.trim_start_matches(','))).unwrap();
    value["elements"][0].as_object_mut().unwrap().extend(extra);
    serde_json::from_value(value).unwrap()
}
fn runs_of(document: &mut Document) -> &mut Option<Vec<TextRun>> {
    match &mut document.elements[0] {
        Element::Text { runs, .. } => runs,
        _ => unreachable!(),
    }
}
fn run(text: &str) -> TextRun {
    TextRun {
        text: text.into(),
        font_resource: None,
        font_size: None,
        color: None,
        font_style: None,
        underline: None,
        letter_spacing: None,
    }
}
/// The same label with its text cut into runs that set nothing of their own.
fn split(document: &Document, pieces: &[&str]) -> Document {
    let mut split = document.clone();
    *runs_of(&mut split) = Some(pieces.iter().map(|piece| run(piece)).collect());
    split
}
fn print(doc: &Document) -> MonoRaster {
    doc.validate().unwrap();
    render::render(doc, Default::default()).unwrap()
}
fn dots(raster: &MonoRaster) -> usize {
    raster.pixels.iter().filter(|pixel| **pixel == 1).count()
}
fn dots_in_columns(raster: &MonoRaster, from: u32, to: u32) -> usize {
    (0..raster.height)
        .flat_map(|y| (from..to).map(move |x| (x, y)))
        .filter(|(x, y)| raster.pixels[(y * raster.width + x) as usize] == 1)
        .count()
}
/// Lowest row with ink in the columns `from..to`.
fn bottom(raster: &MonoRaster, from: u32, to: u32) -> u32 {
    (0..raster.height)
        .rev()
        .find(|y| (from..to).any(|x| raster.pixels[(y * raster.width + x) as usize] == 1))
        .unwrap()
}

#[test]
fn runs_without_styles_print_like_plain_text() {
    let styles = [
        "",
        r#","underline":true"#,
        r#","fontStyle":"italic""#,
        r#","lineHeightPermille":1300"#,
        r#","letterSpacing":300"#,
        r##","color":"#808080""##,
    ];
    for embedded in [true, false] {
        for style in styles {
            for (text, pieces) in [("AA AA", vec!["AA AA"]), ("AA AA", vec!["AA", " AA"])] {
                let plain = label(5, embedded, text, style);
                assert_eq!(
                    print(&split(&plain, &pieces)),
                    print(&plain),
                    "embedded {embedded}, style {style:?}, pieces {pieces:?}"
                );
            }
        }
        // Wrapping breaks at the same places when every run has the element's style.
        let wrapped = label(
            5,
            embedded,
            "AA AA AA AA AA AA",
            r#","overflow":"word-wrap""#,
        );
        assert_eq!(
            print(&split(&wrapped, &["AA AA A", "A AA ", "AA AA"])),
            print(&wrapped),
            "embedded {embedded}, wrapped"
        );
    }
    // A line break starts a new line in a run as it does in plain wrapped text. (Plain text
    // in the built-in face, or not wrapped, prints `\n` as a space or a glyph; runs never do.)
    let broken = label(5, true, "AA\nAA", r#","overflow":"word-wrap""#);
    assert_eq!(print(&split(&broken, &["AA\n", "AA"])), print(&broken));
}

#[test]
fn each_run_prints_in_its_own_colour() {
    for embedded in [true, false] {
        for rotation in [0, 180_000] {
            let mut document = label(5, embedded, "AAA AAA", r#","horizontalAlign":"left""#);
            if let Element::Text { common, .. } = &mut document.elements[0] {
                common.transform.rotation_millidegrees = rotation;
            }
            let black = print(&split(&document, &["AAA", " AAA"]));
            let mut white = split(&document, &["AAA", " AAA"]);
            runs_of(&mut white).as_mut().unwrap()[1].color = Some("#FFFFFF".into());
            let white = print(&white);
            // The white run leaves no ink; the black one is untouched.
            assert!(
                dots(&white) < dots(&black),
                "embedded {embedded}, rotation {rotation}"
            );
            assert!(
                dots(&white) * 3 > dots(&black),
                "embedded {embedded}, rotation {rotation}"
            );
        }
    }
}

#[test]
fn a_run_may_ask_for_the_built_in_face() {
    let embedded = label(5, true, "AA AA", "");
    let builtin = label(5, false, "AA AA", "");
    let mut mixed = split(&embedded, &["AA ", "AA"]);
    runs_of(&mut mixed).as_mut().unwrap()[1].font_resource = Some(None);
    let printed = print(&mixed);
    assert_ne!(printed, print(&embedded));
    assert_ne!(printed, print(&builtin));
    // The null survives a round trip and still means the built-in face.
    let json = serde_json::to_value(&mixed).unwrap();
    assert!(json["elements"][0]["runs"][1]["fontResource"].is_null());
    assert!(json["elements"][0]["runs"][0].get("fontResource").is_none());
    let again: Document = serde_json::from_value(json).unwrap();
    assert_eq!(print(&again), printed);
}

#[test]
fn larger_runs_share_the_baseline_and_make_the_line_taller() {
    for embedded in [true, false] {
        let base = label(
            5,
            embedded,
            "AA AA",
            r#","horizontalAlign":"left","verticalAlign":"top""#,
        );
        let mut mixed = split(&base, &["AA ", "AA"]);
        runs_of(&mut mixed).as_mut().unwrap()[1].font_size = Some(8000);
        let small = print(&base);
        let mixed = print(&mixed);
        // The small word sits on the big word's baseline, so it moved down the box.
        let left = (0, mixed.width / 6);
        assert!(
            bottom(&mixed, left.0, left.1) > bottom(&small, left.0, left.1),
            "embedded {embedded}"
        );
        // And the big word's glyphs end on that same baseline (A has no descender; the
        // built-in face leaves its bottom row blank, which grows with the size).
        let right = (mixed.width / 3, mixed.width);
        let blank_row = if embedded { 1 } else { 8000 * 254 / 25400 / 8 };
        assert!(
            bottom(&mixed, right.0, right.1).abs_diff(bottom(&mixed, left.0, left.1)) <= blank_row,
            "embedded {embedded}"
        );
        assert!(
            dots_in_columns(&mixed, right.0, right.1) > dots_in_columns(&small, right.0, right.1)
        );
    }
}

#[test]
fn shrink_to_fit_scales_every_run_alike() {
    for embedded in [true, false] {
        let base = label(
            5,
            embedded,
            "AAAA AAAA AAAA AAAA",
            r#","overflow":"shrink-to-fit""#,
        );
        let mut mixed = split(&base, &["AAAA AAAA ", "AAAA AAAA"]);
        runs_of(&mut mixed).as_mut().unwrap()[1].font_size = Some(8000);
        let raster = print(&mixed);
        // Nothing is clipped at the sides: the line shrank to the box.
        let margin = (2000 * 254 / 25400) as u32;
        assert_eq!(
            dots_in_columns(&raster, 0, margin),
            0,
            "embedded {embedded}"
        );
        assert_eq!(
            dots_in_columns(&raster, raster.width - margin, raster.width),
            0,
            "embedded {embedded}"
        );
        assert!(dots(&raster) > 0);
    }
}

#[test]
fn runs_are_validated() {
    let base = label(5, true, "hello", "");
    assert!(split(&base, &["he", "llo"]).validate().is_ok());
    for pieces in [&["he", "lp"][..], &["hello", ""], &["he"], &[]] {
        let errors = split(&base, pieces).validate().unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| matches!(e, ValidationError::TextRuns(_))),
            "{pieces:?}: {errors:?}"
        );
    }
    // Runs are a version 5 field.
    let old = split(&label(4, true, "hello", ""), &["he", "llo"]);
    assert!(
        old.validate()
            .unwrap_err()
            .iter()
            .any(|e| matches!(e, ValidationError::NeedsVersion5(_)))
    );
    let mut checked = split(&base, &["he", "llo"]);
    let runs = runs_of(&mut checked).as_mut().unwrap();
    runs[0].font_resource = Some(Some("missing".into()));
    runs[1].color = Some("red".into());
    let errors = checked.validate().unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| matches!(e, ValidationError::MissingResource(_)))
    );
    assert!(
        errors
            .iter()
            .any(|e| matches!(e, ValidationError::Color(_)))
    );
}

#[test]
fn data_merge_keeps_each_value_in_the_style_of_its_placeholder() {
    let base = label(5, true, "Hi {{name}}! {{date}}", "");
    let mut document = split(&base, &["Hi {{na", "me}}! ", "{{date}}"]);
    runs_of(&mut document).as_mut().unwrap()[1].color = Some("#FF0000".into());
    let fields = BTreeMap::from([
        ("name".to_owned(), "Ada".to_owned()),
        ("date".to_owned(), String::new()),
    ]);
    let merged = materialize::materialize_record(&document, &fields, Default::default()).unwrap();
    let Element::Text { text, runs, .. } = &merged.elements[0] else {
        unreachable!()
    };
    assert_eq!(text, "Hi Ada! ");
    let runs = runs.as_ref().unwrap();
    // The name took the first run's style; the empty date's run is gone.
    assert_eq!(
        runs.iter().map(|run| run.text.as_str()).collect::<Vec<_>>(),
        ["Hi Ada", "! "]
    );
    assert_eq!(runs[1].color.as_deref(), Some("#FF0000"));
    merged.validate().unwrap();
}

#[test]
fn auto_height_grows_with_the_largest_run() {
    for embedded in [true, false] {
        let measure = |document: &Document| {
            render::measure_with_limits(document, &Default::default())
                .unwrap()
                .content_bounds
                .unwrap()
                .height
        };
        let base = label(
            5,
            embedded,
            "AA AA AA AA AA AA AA AA",
            r#","overflow":"auto-height","verticalAlign":"top","transform":{"x":2000,"y":2000,"width":12000,"height":1000}"#,
        );
        let plain = measure(&split(&base, &["AA AA AA AA ", "AA AA AA AA"]));
        let mut mixed = split(&base, &["AA AA AA AA ", "AA AA AA AA"]);
        runs_of(&mut mixed).as_mut().unwrap()[1].font_size = Some(8000);
        assert!(measure(&mixed) > plain, "embedded {embedded}");
        // With the element's own style, runs measure like plain text.
        assert_eq!(plain, measure(&base), "embedded {embedded}");
    }
}
