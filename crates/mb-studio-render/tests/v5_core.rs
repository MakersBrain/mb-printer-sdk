// SPDX-License-Identifier: AGPL-3.0-or-later
use mb_studio_render::v5::{document::*, template};
use std::collections::BTreeMap;
#[test]
fn template_is_deterministic_and_allowlisted() {
    let f = BTreeMap::from([("name".into(), "  Été  ".into())]);
    assert_eq!(
        template::evaluate("{{name|trim|upper}}", &f).unwrap(),
        "ÉTÉ"
    );
    assert!(template::evaluate("{{name|eval}}", &f).is_err())
}
#[test]
fn template_numeric_conditional_date_and_locale_are_injected() {
    let f = BTreeMap::from([
        ("price".into(), "12.5".into()),
        ("state".into(), "ok".into()),
        ("empty".into(), String::new()),
    ]);
    let ctx = template::Context {
        fields: &f,
        locale: "fr-FR",
        current_date: "2026-08-29",
    };
    assert_eq!(template::evaluate_with_context("{{price|number:2}} {{state|if-eq:ok:YES:NO}} {{empty|if-empty:none:some}} {{@date|date:%d/%m/%Y}}",ctx).unwrap(),"12,50 YES none 29/08/2026")
}
#[test]
fn strict_json_rejects_unknown_fields() {
    let bad = r#"{"version":4,"name":"x","bogus":1,"media":{"width":1,"height":1,"unit":"micrometre","dpi":203,"orientation":"portrait","printableBounds":{"x":0,"y":0,"width":1,"height":1},"shape":"rectangle"},"coordinateSystem":{"unit":"micrometre","origin":"top-left","rounding":"half-away-from-zero"},"elements":[]}"#;
    assert!(Document::from_json(bad).is_err())
}
#[test]
fn qr_quiet_zone_is_configurable_and_defaults_to_four_modules() {
    fn dark_bounds(quiet_zone: Option<u8>) -> (u32, u32, u32, u32) {
        let zone = quiet_zone.map_or(String::new(), |z| format!(r#","quietZone":{z}"#));
        let json = format!(
            r#"{{"version":4,"name":"qr","media":{{"width":20000,"height":20000,"unit":"micrometre","dpi":254,"orientation":"portrait","printableBounds":{{"x":0,"y":0,"width":20000,"height":20000}},"shape":"rectangle"}},"coordinateSystem":{{"unit":"micrometre","origin":"top-left","rounding":"half-away-from-zero"}},"elements":[{{"type":"qr-code","id":"q","transform":{{"x":0,"y":0,"width":20000,"height":20000}},"zOrder":0,"data":"MB","errorCorrection":"L"{zone}}}]}}"#
        );
        let document = Document::from_json(&json).unwrap();
        document.validate().unwrap();
        let raster = mb_studio_render::v5::render::render(&document, Default::default()).unwrap();
        let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
        for y in 0..raster.height {
            for x in 0..raster.width {
                if raster.pixels[(y * raster.width + x) as usize] == 1 {
                    left = left.min(x);
                    top = top.min(y);
                    right = right.max(x);
                    bottom = bottom.max(y);
                }
            }
        }
        (left, top, right, bottom)
    }
    let default = dark_bounds(None);
    let four = dark_bounds(Some(4));
    let zero = dark_bounds(Some(0));
    assert_eq!(default, four, "an absent quiet zone means four modules");
    // Without a quiet zone the symbol grows to the box; with one it sits inside a margin.
    assert!(zero.0 < four.0 && zero.1 < four.1 && zero.2 > four.2 && zero.3 > four.3);
    assert!(
        zero.0 <= 10,
        "no quiet zone leaves at most the centring remainder"
    );
}
