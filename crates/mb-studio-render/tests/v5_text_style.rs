// SPDX-License-Identifier: AGPL-3.0-or-later
//! Document v5: italic and underlined text, with an embedded face and with the built-in one.
use mb_studio_render::v5::raster::MonoRaster;
use mb_studio_render::v5::{Document, render};

/// ttf-parser's AGPL-compatible demo font (upright), the same face the render tests embed.
const DEMO_FONT: &str = include_str!("fixtures/demo-font.ttf.base64");
const DEMO_SHA: &str = "cb40a3b0aed56dbd2465355ff5ac53ea5e6b567877132844d8f780fd600bdade";

fn label(version: u8, embedded: bool, extra: &str) -> Document {
    let font = if embedded {
        r#""fontResource":"demo","#
    } else {
        ""
    };
    Document::from_json(&format!(
        r#"{{"version":{version},"name":"style","media":{{"width":30000,"height":15000,"unit":"micrometre","dpi":254,"orientation":"landscape","printableBounds":{{"x":0,"y":0,"width":30000,"height":15000}},"shape":"rectangle"}},"coordinateSystem":{{"unit":"micrometre","origin":"top-left","rounding":"half-away-from-zero"}},"elements":[{{"type":"text","id":"t","transform":{{"x":2000,"y":2000,"width":26000,"height":10000}},"zOrder":0,"text":"AA AA",{font}"fontSize":6000,"horizontalAlign":"center","verticalAlign":"middle","overflow":"clip"{extra}}}],"resources":[{{"id":"demo","mediaType":"font/ttf","sha256":"{DEMO_SHA}","dataBase64":"{DEMO_FONT}"}}],"fields":[],"extensions":{{}}}}"#
    ))
    .unwrap()
}
fn print(doc: &Document) -> MonoRaster {
    doc.validate().unwrap();
    render::render(doc, Default::default()).unwrap()
}
fn dots(raster: &MonoRaster) -> usize {
    raster.pixels.iter().filter(|pixel| **pixel == 1).count()
}
/// Lowest row with ink: an underline sits below the glyphs.
fn bottom(raster: &MonoRaster) -> u32 {
    (0..raster.height)
        .rev()
        .find(|y| (0..raster.width).any(|x| raster.pixels[(y * raster.width + x) as usize] == 1))
        .unwrap()
}

#[test]
fn underline_draws_a_rule_below_the_text() {
    for embedded in [true, false] {
        let plain = print(&label(5, embedded, ""));
        let underlined = print(&label(5, embedded, r#","underline":true"#));
        assert!(dots(&underlined) > dots(&plain), "embedded {embedded}");
        assert!(bottom(&underlined) >= bottom(&plain), "embedded {embedded}");
    }
}

#[test]
fn italic_slants_an_upright_face() {
    for embedded in [true, false] {
        let plain = print(&label(5, embedded, ""));
        let italic = print(&label(5, embedded, r#","fontStyle":"italic""#));
        assert_ne!(plain, italic, "embedded {embedded}");
        // A shear moves dots sideways; it neither adds nor removes many.
        let (a, b) = (dots(&plain) as f64, dots(&italic) as f64);
        assert!((a - b).abs() / a < 0.1, "embedded {embedded}: {a} vs {b}");
        // "normal" is the default: the same dots as no style at all.
        assert_eq!(
            print(&label(5, embedded, r#","fontStyle":"normal""#)),
            plain
        );
    }
}

#[test]
fn text_styles_need_version_5() {
    assert!(label(4, true, r#","underline":true"#).validate().is_err());
    assert!(
        label(4, true, r#","fontStyle":"italic""#)
            .validate()
            .is_err()
    );
}
