// SPDX-License-Identifier: AGPL-3.0-or-later
//! Document v5: colours, opacity, page background, letter spacing and line height.
use mb_studio_render::v5::document::ValidationError;
use mb_studio_render::v5::raster::MonoRaster;
use mb_studio_render::v5::{Document, render};

/// A 20 x 10 mm label at 254 dpi (10 dots per mm), so millimetres map to whole dots.
fn document(version: u8, media_extra: &str, elements: &str) -> Document {
    Document::from_json(&format!(
        r#"{{"version":{version},"name":"colour","media":{{"width":20000,"height":10000,"unit":"micrometre","dpi":254,"orientation":"landscape","printableBounds":{{"x":0,"y":0,"width":20000,"height":10000}},"shape":"rectangle"{media_extra}}},"coordinateSystem":{{"unit":"micrometre","origin":"top-left","rounding":"half-away-from-zero"}},"elements":[{elements}],"resources":[],"fields":[],"extensions":{{}}}}"#
    ))
    .unwrap()
}
fn rect(id: &str, z: i32, extra: &str) -> String {
    format!(
        r#"{{"type":"rectangle","id":"{id}","transform":{{"x":2000,"y":2000,"width":16000,"height":6000}},"zOrder":{z},"strokeWidth":500,"fill":true{extra}}}"#
    )
}
fn black_dots(raster: &MonoRaster) -> usize {
    raster.pixels.iter().filter(|pixel| **pixel == 1).count()
}
fn dot(raster: &MonoRaster, x: u32, y: u32) -> u8 {
    raster.pixels[(y * raster.width + x) as usize]
}
fn render(doc: &Document) -> MonoRaster {
    render::render(doc, Default::default()).unwrap()
}

#[test]
fn version_4_documents_cannot_use_version_5_fields() {
    let fill = rect("box", 0, r##","fillColor":"#336699""##);
    let errors = document(4, "", &fill).validate().unwrap_err();
    assert!(errors.iter().any(
        |error| matches!(error, ValidationError::NeedsVersion5(place) if place.contains("box"))
    ));
    document(5, "", &fill).validate().unwrap();
    let background = document(4, r##","background":"#000000""##, "");
    assert!(background.validate().is_err());
    assert!(document(6, "", "").validate().is_err());
}

#[test]
fn colours_must_be_six_digit_hex() {
    for bad in ["red", "#fff", "#12345G", "336699"] {
        let doc = document(5, "", &rect("box", 0, &format!(r#","fillColor":"{bad}""#)));
        let errors = doc.validate().unwrap_err();
        assert!(
            errors.contains(&ValidationError::Color("box".into())),
            "{bad} must be rejected"
        );
    }
}

#[test]
fn colours_print_as_their_grey() {
    // Yellow is light (Rec. 709 grey 236) and drops out at the default threshold; navy prints.
    let yellow = render(&document(
        5,
        "",
        &rect("box", 0, r##","fillColor":"#FFFF00""##),
    ));
    assert_eq!(black_dots(&yellow), 0);
    let navy = render(&document(
        5,
        "",
        &rect("box", 0, r##","fillColor":"#003366""##),
    ));
    assert_eq!(dot(&navy, 100, 50), 1);
    // Without a colour a v5 fill is black, as in v4.
    let plain = render(&document(5, "", &rect("box", 0, "")));
    assert_eq!(dot(&plain, 100, 50), 1);
}

#[test]
fn white_ink_shows_on_a_dark_fill_even_when_rotated() {
    for rotation in [0, 30_000] {
        let text = format!(
            r##"{{"type":"text","id":"label","transform":{{"x":3000,"y":3000,"width":14000,"height":4000,"rotationMillidegrees":{rotation}}},"zOrder":1,"text":"HHHH","fontSize":3000,"horizontalAlign":"center","verticalAlign":"middle","overflow":"clip","color":"#FFFFFF"}}"##
        );
        let dark = rect("box", 0, "");
        let with_text = render(&document(5, "", &format!("{dark},{text}")));
        let without = render(&document(5, "", &dark));
        assert!(
            black_dots(&with_text) < black_dots(&without),
            "white text must clear dots at rotation {rotation}"
        );
    }
}

#[test]
fn opacity_mixes_with_what_is_underneath() {
    // Black at 40% is grey 153 and drops out; at 70% it is grey 77 and prints.
    let faint = render(&document(
        5,
        "",
        &rect("box", 0, r#","opacityPermille":400"#),
    ));
    assert_eq!(black_dots(&faint), 0);
    let strong = render(&document(
        5,
        "",
        &rect("box", 0, r#","opacityPermille":700"#),
    ));
    assert_eq!(dot(&strong, 100, 50), 1);
    // Group opacity applies to its children.
    let grouped = format!(
        r#"{},{{"type":"group","id":"g","transform":{{"x":0,"y":0,"width":20000,"height":10000}},"zOrder":1,"children":["box"],"opacityPermille":400}}"#,
        rect("box", 0, r#","groupId":"g""#)
    );
    assert_eq!(black_dots(&render(&document(5, "", &grouped))), 0);
    let invalid = document(5, "", &rect("box", 0, r#","opacityPermille":1001"#));
    assert!(invalid.validate().is_err());
}

#[test]
fn page_background_is_painted_under_everything() {
    let dark = render(&document(5, r##","background":"#000000""##, ""));
    assert_eq!(black_dots(&dark), dark.pixels.len());
    let light = render(&document(5, r##","background":"#F5F0E6""##, ""));
    assert_eq!(black_dots(&light), 0);
}

#[test]
fn a_filled_shape_gets_an_outline_only_when_it_names_one() {
    let outlined = render(&document(
        5,
        "",
        &rect(
            "box",
            0,
            r##","fillColor":"#FFFFFF","strokeColor":"#000000""##,
        ),
    ));
    assert_eq!(dot(&outlined, 21, 50), 1, "outline is drawn");
    assert_eq!(dot(&outlined, 100, 50), 0, "inside stays white");
    let unoutlined = render(&document(
        5,
        "",
        &rect("box", 0, r##","fillColor":"#FFFFFF""##),
    ));
    assert_eq!(black_dots(&unoutlined), 0);
}

#[test]
fn only_version_5_fills_may_drop_their_outline_width() {
    let zero = |version| {
        document(
            version,
            "",
            &rect("box", 0, "").replace(r#""strokeWidth":500"#, r#""strokeWidth":0"#),
        )
    };
    zero(5).validate().unwrap();
    assert!(zero(4).validate().is_err());
}

#[test]
fn letter_spacing_and_line_height_change_the_text_layout() {
    let measure = |extra: &str| {
        let text = format!(
            r#"{{"type":"text","id":"t","transform":{{"x":1000,"y":1000,"width":6000,"height":1000}},"zOrder":0,"text":"aa bb cc dd ee ff gg hh","fontSize":1500,"horizontalAlign":"left","verticalAlign":"top","overflow":"auto-height"{extra}}}"#
        );
        render::measure_with_limits(&document(5, "", &text), &Default::default())
            .unwrap()
            .content_bounds
            .unwrap()
    };
    let plain = measure("");
    let tall = measure(r#","lineHeightPermille":2000"#);
    assert!(
        tall.height > plain.height,
        "double line height grows the block"
    );
    // 1 mm spacing turns 8-dot cells into 18-dot ones: "aa bb" no longer fits a 60-dot line.
    let spaced = measure(r#","letterSpacing":1000"#);
    assert!(
        spaced.height > plain.height,
        "wider letters wrap onto more lines"
    );
    let invalid = document(
        5,
        "",
        r#"{"type":"text","id":"t","transform":{"x":0,"y":0,"width":1000,"height":1000},"zOrder":0,"text":"x","fontSize":1000,"horizontalAlign":"left","verticalAlign":"top","overflow":"clip","lineHeightPermille":0}"#,
    );
    assert!(invalid.validate().is_err());
}

#[test]
fn measurement_sees_white_and_translucent_ink() {
    let measure = |extra: &str| {
        let doc = document(5, "", &rect("box", 0, extra));
        render::measure_with_limits(&doc, &Default::default())
            .unwrap()
            .content_bounds
            .map(|b| (b.x, b.y, b.width, b.height))
    };
    let black = measure("");
    assert!(black.is_some());
    assert_eq!(measure(r##","fillColor":"#FFFFFF""##), black);
    assert_eq!(measure(r#","opacityPermille":100"#), black);
}

#[test]
fn version_4_output_is_unchanged_by_v5_fields_being_absent() {
    let v4 = render(&document(4, "", &rect("box", 0, "")));
    let v5 = render(&document(5, "", &rect("box", 0, "")));
    assert_eq!(v4, v5);
}

#[test]
fn codes_print_solid_never_dithered() {
    let qr = |colour: &str| {
        format!(
            r##"{{"type":"qr-code","id":"q","transform":{{"x":5000,"y":0,"width":10000,"height":10000}},"zOrder":0,"data":"MB","errorCorrection":"M","color":"{colour}"}}"##
        )
    };
    // Navy is grey 44: the same dots as black, with no dither speckle in the modules.
    let navy = render(&document(5, "", &qr("#003366")));
    let black = render(&document(5, "", &qr("#000000")));
    assert_eq!(navy, black);
    // A light colour drops out entirely rather than printing a faint, unscannable code.
    assert_eq!(black_dots(&render(&document(5, "", &qr("#C0C0C0")))), 0);
}
