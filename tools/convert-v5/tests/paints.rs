// SPDX-License-Identifier: AGPL-3.0-or-later
//! Story E1-15: rows M11, M12, M16 to M18, M20 and O7 of Appendix C, the
//! fills, strokes and colours, images, resources by hash, ids and
//! extensions.
//!
//! Each row has an assertion on a corpus file, and each lossy row asserts
//! its notice code. Where no corpus file has the case (colours a drawn shape
//! cannot read, paints that never painted, out-of-range crops, state fonts
//! whose bytes differ from the file's, long names and origin keys, reserved
//! extensions, resource ids v6 refuses), the test edits a corpus file. Every
//! output also passes the whole `model::validate` (`support::assert_valid`).

mod support;

use base64::Engine as _;
use convert_v5::{Conversion, NoticeCode, Options, Refusal, convert};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::{assert_valid, corpus, corpus_file, fixtures};

const CONVERTED_AT: &str = "2026-12-21T12:00:00Z";

fn options() -> Options {
    Options {
        converted_at: Some(CONVERTED_AT.parse().unwrap()),
    }
}

fn converted(input: &[u8]) -> Conversion {
    let conversion = convert(input, &options()).unwrap_or_else(|refusal| panic!("{refusal}"));
    assert_valid(&conversion.document_json());
    conversion
}

/// The converted document, read exactly, as the canonical writer wrote it.
fn output(conversion: &Conversion) -> Value {
    let bytes = conversion.document_json();
    convert_v5::json::parse(std::str::from_utf8(&bytes).unwrap())
        .unwrap()
        .to_value()
}

fn corpus_document(name: &str) -> (Conversion, Value) {
    let conversion = converted(&corpus_file(name));
    let value = output(&conversion);
    (conversion, value)
}

fn elements(document: &Value) -> &Vec<Value> {
    document["pages"][0]["elements"].as_array().unwrap()
}

/// The element with this v6 id.
fn element<'a>(document: &'a Value, id: &str) -> &'a Value {
    elements(document)
        .iter()
        .find(|element| element["id"] == json!(id))
        .unwrap_or_else(|| panic!("no element {id}"))
}

/// The notices with this code, as (page, element, message).
fn notices(conversion: &Conversion, code: NoticeCode) -> Vec<(Option<usize>, Option<usize>, &str)> {
    conversion
        .report
        .notices
        .iter()
        .filter(|notice| notice.code == code)
        .map(|notice| (notice.page, notice.element, notice.message.as_str()))
        .collect()
}

/// A corpus file with its JSON changed by `edit`.
fn edited(name: &str, edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut value: Value = serde_json::from_slice(&corpus_file(name)).unwrap();
    edit(&mut value);
    serde_json::to_vec(&value).unwrap()
}

fn state(value: &mut Value) -> &mut Value {
    &mut value["extensions"]["makersbrain.editor:state"]
}

/// The v5 file's element with this id.
fn v5_element<'a>(value: &'a mut Value, id: &str) -> &'a mut Value {
    value["elements"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|element| element["id"] == json!(id))
        .unwrap_or_else(|| panic!("no v5 element {id}"))
}

/// The editable shape the editor state keeps for an element it drew.
fn fallback<'a>(value: &'a mut Value, id: &str) -> &'a mut Value {
    &mut state(value)["elements"][id]["fallback"]
}

fn solid(colour: &str) -> Value {
    json!({"type": "solid", "color": colour})
}

fn stroke(width: i64, colour: &str, dash: &str, cap: &str, join: &str) -> Value {
    json!({"width": width, "paint": solid(colour), "dash": dash, "cap": cap, "join": join})
}

/// A plain stroke: solid, butt, mitre.
fn plain(width: i64, colour: &str) -> Value {
    stroke(width, colour, "solid", "butt", "miter")
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// The v5 file's resources, by id: (sha256, media type, bytes).
fn v5_resources(name: &str) -> Vec<(String, String, String, Vec<u8>)> {
    let value: Value = serde_json::from_slice(&corpus_file(name)).unwrap();
    value["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|resource| {
            let data = resource["dataBase64"].as_str().unwrap();
            (
                resource["id"].as_str().unwrap().to_owned(),
                resource["sha256"].as_str().unwrap().to_owned(),
                resource["mediaType"].as_str().unwrap().to_owned(),
                base64::engine::general_purpose::STANDARD
                    .decode(data)
                    .unwrap(),
            )
        })
        .collect()
}

fn hash_of(name: &str, id: &str) -> String {
    v5_resources(name)
        .into_iter()
        .find(|(item, ..)| item == id)
        .unwrap()
        .1
}

// The print path: every native shape, barcode and QR code of the corpus is
// painted as the editor sent it to the SDK.

/// What the SDK printed for a shape of the editor's thermal input: the fill
/// colour, and the outline's width and colour (`render.rs:928-939`).
fn printed(thermal: &Value) -> (Option<String>, Option<(i64, String)>) {
    let colour = |key: &str| {
        thermal
            .get(key)
            .and_then(Value::as_str)
            .map_or("#000000".to_owned(), str::to_lowercase)
    };
    let width = thermal["strokeWidth"].as_i64().unwrap();
    if thermal["type"] == json!("line") {
        return (None, Some((width, colour("strokeColor"))));
    }
    let filled = thermal["fill"] == json!(true);
    let fill = filled.then(|| colour("fillColor"));
    let outline = ((!filled || thermal.get("strokeColor").is_some()) && width > 0)
        .then(|| (width, colour("strokeColor")));
    (fill, outline)
}

#[test]
fn shapes_and_codes_the_sdk_printed_are_painted_as_it_printed_them() {
    let mut checked = 0;
    for name in corpus() {
        let (_, document) = corpus_document(&name);
        let path = fixtures("v5").join(format!("{name}.thermal-input.json"));
        let thermal: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        for item in thermal["elements"].as_array().unwrap() {
            let Some(element) = elements(&document)
                .iter()
                .find(|element| element["id"] == item["id"])
            else {
                // A replaced id.
                continue;
            };
            match item["type"].as_str().unwrap() {
                "rectangle" | "ellipse" | "triangle" | "line" => {
                    let (fill, outline) = printed(item);
                    let paint = element["fill"]["color"].as_str().map(str::to_owned);
                    assert_eq!(paint, fill, "{name} {element}");
                    let drawn = element.get("stroke").and_then(|stroke| {
                        let width = stroke["width"].as_i64().unwrap();
                        // A stroke of width 0 prints nothing.
                        (width > 0)
                            .then(|| (width, stroke["paint"]["color"].as_str().unwrap().to_owned()))
                    });
                    assert_eq!(drawn, outline, "{name} {element}");
                    if let Some(stroke) = element.get("stroke") {
                        assert_eq!(
                            (&stroke["dash"], &stroke["cap"]),
                            (&json!("solid"), &json!("butt")),
                            "{name} {element}"
                        );
                    }
                }
                "barcode" | "qr-code" => {
                    assert_eq!(element.get("color"), item.get("color"), "{name} {element}");
                }
                _ => continue,
            }
            checked += 1;
        }
    }
    // All 45 of the corpus but the one whose id is replaced (common).
    assert_eq!(checked, 44, "the native shapes and codes of the corpus");
}

// M11: fills.

#[test]
fn native_fills_are_opaque_as_the_sdk_printed_them() {
    let (conversion, document) = corpus_document("colours");
    // navy, rgb(), rgba() with its alpha dropped, #c63, #rrggbbaa with its
    // alpha dropped: sdkColour's reading, which the SDK printed.
    for (id, colour) in [
        ("fill-1", "#000080"),
        ("fill-2", "#0a141e"),
        ("fill-3", "#c80000"),
        ("fill-4", "#cc6633"),
        ("fill-5", "#336699"),
        // transparent and not-a-colour: left out of the SDK's fields, so
        // the SDK filled them in its default black.
        ("fill-6", "#000000"),
        ("fill-7", "#000000"),
    ] {
        assert_eq!(element(&document, id)["fill"], solid(colour), "{id}");
    }
    let fills: Vec<_> = notices(&conversion, NoticeCode::ColourUnparsed)
        .into_iter()
        .filter(|(.., message)| message.starts_with("The fill colour"))
        .collect();
    assert_eq!(
        fills,
        [
            (
                Some(0),
                Some(5),
                "The fill colour \"transparent\" is not a colour sdkColour reads; the shape is \
                 filled in black, as v5 printed it."
            ),
            (
                Some(0),
                Some(6),
                "The fill colour \"not-a-colour\" is not a colour sdkColour reads; the shape is \
                 filled in black, as v5 printed it."
            ),
        ]
    );
    // An unfilled shape has no fill.
    let (_, common) = corpus_document("common");
    assert!(element(&common, "rectangle-zone").get("fill").is_none());
    // A filled shape without a colour, black (groups).
    let (_, groups) = corpus_document("groups");
    assert_eq!(element(&groups, "outer-rect")["fill"], solid("#000000"));
}

#[test]
fn drawn_fills_keep_their_alpha() {
    let (_, document) = corpus_document("shapes-drawn");
    assert_eq!(element(&document, "star")["fill"], solid("#000000"));
    assert_eq!(element(&document, "dip-pen")["fill"], solid("#000000"));
    // An unfilled drawn shape has no fill.
    assert!(element(&document, "spiral").get("fill").is_none());

    let input = edited("shapes-drawn", |value| {
        fallback(value, "star")["fillColor"] = json!("rgba(200, 0, 0, 0.5)");
        fallback(value, "outlined-text")["fillColor"] = json!("transparent");
        fallback(value, "nonzero")["fillColor"] = json!("none");
        fallback(value, "dip-pen")["fillColor"] = json!("rgb(1, 2)");
        fallback(value, "dip-pen-plain")["fillColor"] = json!("lightgray");
        fallback(value, "spiral")["filled"] = json!(true);
        fallback(value, "spiral")["fillColor"] = json!("hsl(0, 0%, 90%)");
        fallback(value, "spiral-forward")["filled"] = json!(true);
        fallback(value, "spiral-forward")["fillColor"] = json!("rgb(300, 1.5.5, 0)");
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    assert_eq!(element(&document, "star")["fill"], solid("#c8000080"));
    // Colours sdkColour does not read, which resvg printed.
    assert_eq!(
        element(&document, "dip-pen-plain")["fill"],
        solid("#d3d3d3")
    );
    assert_eq!(element(&document, "spiral")["fill"], solid("#e6e6e6"));
    // svgtypes reads this as rgb(300, 1.5, .5, 0): red clamped, alpha 0, so
    // the drawing left the fill out (sdkColour reads #ff0200).
    assert_eq!(
        element(&document, "spiral-forward")["fill"],
        solid("#ff020100")
    );
    assert_eq!(
        element(&document, "outlined-text")["fill"],
        solid("#00000000")
    );
    // `none` is no fill, as SVG reads it.
    assert!(element(&document, "nonzero").get("fill").is_none());
    // A colour svgtypes cannot read is black, as resvg fills it.
    assert_eq!(element(&document, "dip-pen")["fill"], solid("#000000"));
    assert_eq!(
        notices(&conversion, NoticeCode::ColourUnparsed),
        [(
            Some(0),
            Some(15),
            "The fill colour \"rgb(1, 2)\" is not a colour resvg reads; the shape is filled in \
             black, as the printed drawing filled it."
        )]
    );
}

#[test]
fn drawn_paint_values_are_read_as_usvg_reads_them() {
    // (fillColor and strokeColor of a drawn star, its fill, its stroke, and
    // whether the value is reported): `None` is no paint.
    let cases: &[(&str, Option<&str>, Option<&str>, bool)] = &[
        // A url() names nothing in the drawing: its fallback, or nothing.
        ("url(#x)", None, None, false),
        ("url(#x) lightgray", Some("#d3d3d3"), Some("#d3d3d3"), false),
        ("url(#x) none", None, None, false),
        (
            "url(#x) currentColor",
            Some("#000000"),
            Some("#000000"),
            false,
        ),
        // No `color` in the drawing.
        ("currentColor", Some("#000000"), Some("#000000"), false),
        ("currentcolor", Some("#000000"), None, true),
        // Exactly `inherit` inherits the root's defaults; anything else
        // svgtypes reads as inherit draws nothing.
        ("inherit", Some("#000000"), None, false),
        (" inherit", None, None, false),
        ("INHERIT", Some("#000000"), None, true),
        ("context-fill", None, None, false),
        // svgtypes 0.15 refuses the space-separated form with an alpha.
        ("rgb(10% 20% 30% / 40%)", Some("#000000"), None, true),
    ];
    for (text, fill, stroke, reported) in cases {
        let input = edited("shapes-drawn", |value| {
            fallback(value, "star")["fillColor"] = json!(text);
            fallback(value, "star")["strokeColor"] = json!(text);
        });
        let conversion = converted(&input);
        let document = output(&conversion);
        let star = element(&document, "star");
        assert_eq!(
            star.get("fill").map(|fill| fill["color"].as_str().unwrap()),
            *fill,
            "{text:?}"
        );
        assert_eq!(
            star.get("stroke")
                .map(|stroke| stroke["paint"]["color"].as_str().unwrap()),
            *stroke,
            "{text:?}"
        );
        let unparsed = notices(&conversion, NoticeCode::ColourUnparsed);
        assert_eq!(unparsed.len(), if *reported { 2 } else { 0 }, "{text:?}");
    }
}

#[test]
fn gradients_have_permille_stops_with_their_opacity_in_the_alpha() {
    let (_, document) = corpus_document("shapes-drawn");
    assert_eq!(
        element(&document, "linear-gradient")["fill"],
        json!({"type": "linear", "angle": 45000, "stops": [
            {"offset": 0, "color": "#000000"},
            {"offset": 1000, "color": "#ffffff80"}
        ]})
    );
    // A radial gradient has no angle.
    assert_eq!(
        element(&document, "radial-gradient")["fill"],
        json!({"type": "radial", "stops": [
            {"offset": 0, "color": "#ffffff"},
            {"offset": 600, "color": "#808080"},
            {"offset": 1000, "color": "#000000"}
        ]})
    );

    let input = edited("shapes-drawn", |value| {
        fallback(value, "linear-gradient")["fillGradient"] = json!({
            "type": "linear",
            "angle": 405.0004,
            "stops": [
                {"offset": 0.6, "color": "rgba(0, 0, 255, 0.5)", "opacity": 0.5},
                {"offset": 0.2, "color": "bogus"},
                {"offset": 0.8115, "color": "#abc"},
                {"offset": 0.9, "color": "hsl(0, 0%, 90%)", "opacity": 0.25},
                {"offset": 1, "color": "lightgray"}
            ]
        });
        fallback(value, "radial-gradient")["filled"] = json!(false);
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    // One turn less draws the same; offsets never decrease, as SVG reads
    // them; the stop's colour alpha times its opacity; an unread colour is
    // black, as resvg makes it.
    assert_eq!(
        element(&document, "linear-gradient")["fill"],
        json!({"type": "linear", "angle": 45000, "stops": [
            {"offset": 600, "color": "#0000ff40"},
            {"offset": 600, "color": "#000000"},
            {"offset": 812, "color": "#aabbcc"},
            {"offset": 900, "color": "#e6e6e640"},
            {"offset": 1000, "color": "#d3d3d3"}
        ]})
    );
    assert_eq!(
        notices(&conversion, NoticeCode::ColourUnparsed),
        [(
            Some(0),
            Some(0),
            "The colour of gradient stop 1 \"bogus\" is not a colour resvg reads; the stop is \
             black, as the printed drawing made it."
        )]
    );
    // Not filled: no fill, and the gradient that never printed is reported.
    assert!(element(&document, "radial-gradient").get("fill").is_none());
    assert_eq!(
        notices(&conversion, NoticeCode::PaintUnusedDropped),
        [(
            Some(0),
            Some(1),
            "The fill gradient never printed, as the shape is not filled; it is dropped."
        )]
    );

    // More stops than v6 holds would print differently with fewer.
    let input = edited("shapes-drawn", |value| {
        let stops: Vec<Value> = (0..33)
            .map(|stop| json!({"offset": f64::from(stop) / 32.0, "color": "#000000"}))
            .collect();
        fallback(value, "linear-gradient")["fillGradient"]["stops"] = Value::Array(stops);
    });
    assert_eq!(
        convert(&input, &options()).unwrap_err(),
        Refusal::NotRepresentable(
            "the gradient of the element \"linear-gradient\" has 33 stops, more than the 32 v6 \
             holds"
                .into()
        )
    );
}

#[test]
fn patterns_have_their_colours_and_a_permille_scale() {
    let (_, document) = corpus_document("shapes-drawn");
    for (id, pattern, scale) in [
        ("dots", "dots", 2000),
        ("diagonal", "diagonal", 1000),
        ("grid", "grid", 3000),
    ] {
        assert_eq!(
            element(&document, id)["fill"],
            json!({"type": "pattern", "pattern": pattern, "foreground": "#000000",
                   "background": "#ffffff", "scale": scale}),
            "{id}"
        );
    }

    let input = edited("shapes-drawn", |value| {
        let pattern = &mut fallback(value, "diagonal")["fillPattern"];
        pattern["foreground"] = json!("bogus");
        pattern["background"] = json!("#ff000080");
        let pattern = &mut fallback(value, "dots")["fillPattern"];
        pattern["foreground"] = json!("bogus");
        pattern["background"] = json!("bogus");
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    // The lines of a diagonal pattern are stroked with the foreground, which
    // resvg leaves out; the dots and the background are filled, in black.
    assert_eq!(
        element(&document, "diagonal")["fill"],
        json!({"type": "pattern", "pattern": "diagonal", "foreground": "#00000000",
               "background": "#ff000080", "scale": 1000})
    );
    assert_eq!(
        element(&document, "dots")["fill"],
        json!({"type": "pattern", "pattern": "dots", "foreground": "#000000",
               "background": "#000000", "scale": 2000})
    );
    assert_eq!(
        notices(&conversion, NoticeCode::ColourUnparsed)
            .iter()
            .map(|(_, element, message)| (*element, *message))
            .collect::<Vec<_>>(),
        [
            (
                Some(2),
                "The pattern background \"bogus\" is not a colour resvg reads; it is black, as \
                 the printed drawing filled it."
            ),
            (
                Some(2),
                "The pattern foreground \"bogus\" is not a colour resvg reads; it is black, as \
                 the printed drawing filled it."
            ),
            (
                Some(3),
                "The pattern foreground \"bogus\" is not a colour resvg reads; it is \
                 transparent, as the printed drawing left the lines out."
            ),
        ]
    );
}

#[test]
fn a_gradient_or_pattern_that_never_painted_is_dropped_with_a_notice() {
    let gradient = json!({"type": "linear", "angle": 30, "stops": [
        {"offset": 0, "color": "#000000"}, {"offset": 1, "color": "#ffffff"}
    ]});
    let input = edited("shapes-drawn", |value| {
        // Not filled: neither the pattern nor the gradient painted.
        fallback(value, "dots")["filled"] = json!(false);
        fallback(value, "dots")["fillGradient"] = gradient.clone();
        // Filled with a pattern: the gradient beside it never painted.
        fallback(value, "diagonal")["fillGradient"] = gradient.clone();
        // Nothing to report: a gradient of one stop paints nothing anywhere,
        // a radial gradient's angle and an unfilled shape's colour are no
        // paint.
        fallback(value, "spiral")["fillGradient"] =
            json!({"type": "linear", "angle": 0, "stops": [{"offset": 0, "color": "#000000"}]});
        fallback(value, "spiral")["fillColor"] = json!("#123456");
        fallback(value, "radial-gradient")["fillGradient"]["angle"] = json!(90);
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    assert!(element(&document, "dots").get("fill").is_none());
    assert_eq!(
        element(&document, "diagonal")["fill"]["type"],
        json!("pattern")
    );
    assert!(element(&document, "spiral").get("fill").is_none());
    assert_eq!(
        element(&document, "radial-gradient")["fill"]["type"],
        json!("radial")
    );
    assert_eq!(
        notices(&conversion, NoticeCode::PaintUnusedDropped),
        [
            (
                Some(0),
                Some(2),
                "The fill pattern never printed, as the shape is not filled; it is dropped."
            ),
            (
                Some(0),
                Some(2),
                "The fill gradient never printed, as the shape is not filled; it is dropped."
            ),
            (
                Some(0),
                Some(3),
                "The fill gradient never printed, as the shape's pattern fills it; it is dropped."
            ),
        ]
    );
    // The corpus has none.
    for name in corpus() {
        let (conversion, _) = corpus_document(&name);
        assert!(
            notices(&conversion, NoticeCode::PaintUnusedDropped).is_empty(),
            "{name}"
        );
    }
}

// M12: strokes.

#[test]
fn native_strokes_are_the_outlines_the_sdk_printed() {
    let (conversion, document) = corpus_document("colours");
    for (id, colour) in [
        ("fill-1", "#0a141e"),
        ("fill-2", "#c80000"),
        ("fill-3", "#cc6633"),
        ("fill-4", "#336699"),
        ("fill-7", "#000080"),
    ] {
        assert_eq!(element(&document, id)["stroke"], plain(400, colour), "{id}");
    }
    // A filled shape whose stroke colour sdkColour cannot read printed
    // without an outline; a line, in black.
    assert!(element(&document, "fill-5").get("stroke").is_none());
    assert!(element(&document, "fill-6").get("stroke").is_none());
    assert_eq!(
        element(&document, "stroke-line")["stroke"],
        plain(600, "#000000")
    );
    let strokes: Vec<_> = notices(&conversion, NoticeCode::ColourUnparsed)
        .into_iter()
        .filter(|(.., message)| message.starts_with("The stroke colour"))
        .collect();
    assert_eq!(
        strokes,
        [
            (
                Some(0),
                Some(4),
                "The stroke colour \"transparent\" is not a colour sdkColour reads; the shape is \
                 filled, so v5 printed it without an outline, and it has no stroke."
            ),
            (
                Some(0),
                Some(5),
                "The stroke colour \"not-a-colour\" is not a colour sdkColour reads; the shape is \
                 filled, so v5 printed it without an outline, and it has no stroke."
            ),
            (
                Some(0),
                Some(7),
                "The stroke colour \"rebeccapurple\" is not a colour sdkColour reads; it is \
                 black, as v5 printed it."
            ),
        ]
    );

    // A filled shape without a stroke colour printed without an outline,
    // though the canvas drew one in black; an unfilled one, in black.
    let (_, groups) = corpus_document("groups");
    assert!(element(&groups, "outer-rect").get("stroke").is_none());
    assert_eq!(
        element(&groups, "hidden-child")["stroke"],
        plain(400, "#000000")
    );
    // The editor's join stays, though the SDK's outline did not follow it.
    let (_, elements_document) = corpus_document("elements");
    assert_eq!(
        element(&elements_document, "rectangle")["stroke"],
        // The editor's bevel: the SDK outlined the rectangle with square
        // corners, a mitre.
        plain(400, "#000000")
    );
    assert_eq!(
        element(&elements_document, "line")["stroke"],
        plain(500, "#222222")
    );
    // A triangle's or an ellipse's join is the editor's.
    let input = edited("elements", |value| {
        state(value)["elements"]["triangle"]["paint"]["strokeJoin"] = json!("round");
    });
    let document = output(&converted(&input));
    assert_eq!(
        element(&document, "triangle")["stroke"],
        stroke(400, "#111111", "solid", "butt", "round")
    );
}

#[test]
fn drawn_strokes_keep_their_dash_cap_join_and_alpha() {
    let (_, document) = corpus_document("shapes-drawn");
    for (id, expected) in [
        ("dashed", stroke(500, "#333333", "dashed", "butt", "miter")),
        ("dotted", stroke(500, "#000000", "dotted", "butt", "miter")),
        (
            "round-cap",
            stroke(1000, "#000000", "solid", "round", "miter"),
        ),
        (
            "square-cap",
            stroke(1000, "#000000", "solid", "square", "miter"),
        ),
        ("diagonal", stroke(400, "#000000", "solid", "butt", "round")),
        ("grid", stroke(400, "#000000", "solid", "butt", "bevel")),
        ("nonzero", stroke(400, "#000000", "solid", "round", "round")),
        (
            "dashed-ellipse",
            stroke(400, "#000000", "dashed", "butt", "miter"),
        ),
        // A filled drawn shape is stroked in black without a colour, as
        // the drawing strokes it.
        ("dots", plain(400, "#000000")),
    ] {
        assert_eq!(element(&document, id)["stroke"], expected, "{id}");
    }
    // A width of 0 without a colour is no stroke; with one, a stroke of
    // width 0, which prints nothing either.
    assert!(element(&document, "dip-pen").get("stroke").is_none());
    let input = edited("shapes-drawn", |value| {
        fallback(value, "dip-pen")["strokeColor"] = json!("#123456");
    });
    let document = output(&converted(&input));
    assert_eq!(element(&document, "dip-pen")["stroke"], plain(0, "#123456"));

    let input = edited("shapes-drawn", |value| {
        fallback(value, "star")["strokeColor"] = json!("#11223380");
        fallback(value, "nonzero")["strokeColor"] = json!("bogus");
        fallback(value, "spiral")["strokeColor"] = json!("none");
        fallback(value, "dashed")["strokeColor"] = json!("bogus");
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    assert_eq!(
        element(&document, "star")["stroke"],
        plain(400, "#11223380")
    );
    // resvg draws no stroke whose colour it cannot read, and none for `none`.
    assert!(element(&document, "nonzero").get("stroke").is_none());
    assert!(element(&document, "spiral").get("stroke").is_none());
    // A line keeps the stroke v6 requires, transparent as it printed.
    assert_eq!(
        element(&document, "dashed")["stroke"],
        stroke(500, "#00000000", "dashed", "butt", "miter")
    );
    assert_eq!(
        notices(&conversion, NoticeCode::ColourUnparsed),
        [
            (
                Some(0),
                Some(5),
                "The stroke colour \"bogus\" is not a colour resvg reads; the line is \
                 transparent, as the printed drawing left it out."
            ),
            (
                Some(0),
                Some(17),
                "The stroke colour \"bogus\" is not a colour resvg reads; it has no stroke, as \
                 the printed drawing had none."
            ),
        ]
    );
}

#[test]
fn a_3d_box_keeps_its_face_fills() {
    let (_, document) = corpus_document("shapes-drawn");
    assert_eq!(
        element(&document, "box3d-one")["generator"]["faceFills"],
        json!(["#ffffff", "#e8e8e8", "#d0d0d0", "#b8b8b8"])
    );
    assert!(
        element(&document, "box3d-two")["generator"]
            .get("faceFills")
            .is_none()
    );

    let input = edited("shapes-drawn", |value| {
        fallback(value, "box3d-one")["generator"]["faceFills"] = json!([
            "none",
            "rgba(0, 0, 0, 0.25)",
            "bogus",
            "#123",
            "#456",
            "#789",
            "#abc"
        ]);
        fallback(value, "box3d-two")["generator"]["faceFills"] = json!([]);
        fallback(value, "box3d-one")["strokeDash"] = json!("dashed");
        fallback(value, "box3d-two")["strokeDash"] = json!("dashed");
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    // The drawing stroked the faces without a dash (`thermal-svg.ts:51-55`);
    // a box without face fills is one path, stroked with its dash.
    assert_eq!(
        element(&document, "box3d-one")["stroke"]["dash"],
        json!("solid")
    );
    assert_eq!(
        element(&document, "box3d-two")["stroke"]["dash"],
        json!("dashed")
    );
    // The box has fewer than seven faces: the seventh fill never printed.
    assert_eq!(
        element(&document, "box3d-one")["generator"]["faceFills"],
        json!([
            "#00000000",
            "#00000040",
            "#000000",
            "#112233",
            "#445566",
            "#778899"
        ])
    );
    assert!(
        element(&document, "box3d-two")["generator"]
            .get("faceFills")
            .is_none()
    );
    assert_eq!(
        notices(&conversion, NoticeCode::ColourUnparsed),
        [(
            Some(0),
            Some(13),
            "The fill of face 2 \"bogus\" is not a colour resvg reads; it is black, as \
             the printed drawing filled it."
        )]
    );
}

// M20: barcode and QR colours.

#[test]
fn barcode_and_qr_colours_are_the_files_hex() {
    let (conversion, document) = corpus_document("elements");
    assert_eq!(element(&document, "code128")["color"], json!("#202020"));
    assert_eq!(element(&document, "qr-m")["color"], json!("#1a1a1a"));
    // A fitted code too, which the editor drew itself.
    assert_eq!(element(&document, "qr-h-fitted")["color"], json!("#303030"));
    for id in ["ean13", "qr-l"] {
        assert!(element(&document, id).get("color").is_none(), "{id}");
    }
    assert!(notices(&conversion, NoticeCode::ColourUnparsed).is_empty());
    // An upper-case colour, which v5 accepts, in lower case.
    let input = edited("elements", |value| {
        v5_element(value, "code128")["color"] = json!("#ABCDEF");
    });
    let document = output(&converted(&input));
    assert_eq!(element(&document, "code128")["color"], json!("#abcdef"));
}

// M16: images.

#[test]
fn crops_are_permille_of_the_source_and_reported_where_they_print_otherwise() {
    let (conversion, document) = corpus_document("images");
    let crop = json!({"x": 200, "y": 0, "width": 500, "height": 1000});
    for id in ["crop-1000", "crop-1200"] {
        assert_eq!(element(&document, id)["crop"], crop, "{id}");
    }
    assert_eq!(
        element(&document, "crop-whole-1200")["crop"],
        json!({"x": 0, "y": 0, "width": 1000, "height": 1000})
    );
    assert!(element(&document, "contain").get("crop").is_none());
    // An image 1000 pixels wide shows the same part; one 1200 wide another,
    // as does a whole crop of it, of which v5 showed the first 1000 pixels.
    assert_eq!(
        notices(&conversion, NoticeCode::ImageCropOutputChanges),
        [
            (
                Some(0),
                Some(4),
                "The crop is x 200, y 0, width 500, height 1000, which v6 reads as permille of \
                 the image, as the editor shows it, and v5 printed as pixels; the image is 1200 \
                 by 4 pixels, so it now prints another part of it (question 4)."
            ),
            (
                Some(0),
                Some(5),
                "The crop is x 0, y 0, width 1000, height 1000, which v6 reads as permille of the \
                 image, as the editor shows it, and v5 printed as pixels; the image is 1200 by 4 \
                 pixels, so it now prints another part of it (question 4)."
            ),
        ]
    );
    // A crop past the image's pixels, which v5 refused to print.
    let (conversion, document) = corpus_document("image-crop-small");
    assert_eq!(
        element(&document, "crop-small")["crop"],
        json!({"x": 250, "y": 250, "width": 500, "height": 500})
    );
    assert_eq!(
        notices(&conversion, NoticeCode::ImageCropOutputChanges),
        [(
            Some(0),
            Some(0),
            "The crop is x 250, y 250, width 500, height 500, which v6 reads as permille of the \
             image, as the editor shows it, and v5 printed as pixels; the image is 40 by 30 \
             pixels, so it now prints another part of it (question 4)."
        )]
    );

    // A whole crop of an image up to 1000 pixels shows all of it in both;
    // numbers outside v6's range, which other programs may write, are
    // clamped and reported.
    let input = edited("image-crop-small", |value| {
        v5_element(value, "crop-small")["crop"] =
            json!({"x": 0, "y": 0, "width": 1000, "height": 1000});
    });
    let conversion = converted(&input);
    assert!(notices(&conversion, NoticeCode::ImageCropOutputChanges).is_empty());
    let input = edited("image-crop-small", |value| {
        v5_element(value, "crop-small")["crop"] =
            json!({"x": -5, "y": 0, "width": 4000, "height": 1500});
    });
    let conversion = converted(&input);
    assert_eq!(
        element(&output(&conversion), "crop-small")["crop"],
        json!({"x": 0, "y": 0, "width": 1000, "height": 1000})
    );
    // v5 clamped those pixels to the whole image too.
    assert!(notices(&conversion, NoticeCode::ImageCropOutputChanges).is_empty());
    // A crop past the right edge of an image wider than 1000 pixels.
    let input = edited("images", |value| {
        v5_element(value, "crop-1200")["crop"] =
            json!({"x": 1100, "y": 0, "width": 100, "height": 4});
    });
    let conversion = converted(&input);
    assert_eq!(
        element(&output(&conversion), "crop-1200")["crop"],
        json!({"x": 1000, "y": 0, "width": 100, "height": 4})
    );
    assert!(
        notices(&conversion, NoticeCode::ImageCropOutputChanges)
            .iter()
            .any(|(_, element, message)| *element == Some(4)
                && message.starts_with("The crop is x 1100, y 0, width 100, height 4,"))
    );
}

#[test]
fn inversion_is_a_raster_hint() {
    let (_, document) = corpus_document("images");
    assert_eq!(
        element(&document, "inverted")["rasterHint"]["invert"],
        json!(true)
    );
    assert_eq!(
        element(&document, "contain")["rasterHint"]["invert"],
        json!(false)
    );
}

// O7: image dithers.

#[test]
fn an_image_dither_is_kept_only_where_it_printed() {
    // The label printed with Floyd-Steinberg 128, the first such image's.
    let (conversion, document) = corpus_document("images");
    for id in ["contain", "cover", "inverted"] {
        let hint = &element(&document, id)["rasterHint"];
        assert_eq!(
            (&hint["dither"], &hint["threshold"]),
            (&json!("floyd-steinberg"), &json!(128)),
            "{id}"
        );
    }
    for id in ["stretch", "crop-1000", "crop-1200", "crop-whole-1200"] {
        assert!(element(&document, id).get("rasterHint").is_none(), "{id}");
    }
    assert_eq!(
        notices(&conversion, NoticeCode::ImageDitherUnused),
        [
            (
                Some(0),
                Some(2),
                "The image's dither, atkinson with threshold 100, never printed: v5 prints the \
                 whole label with one dither, floyd-steinberg with threshold 128 here, which the \
                 output profile keeps. It is dropped."
            ),
            (
                Some(0),
                Some(3),
                "The image's dither, bayer with threshold 128, never printed: v5 prints the whole \
                 label with one dither, floyd-steinberg with threshold 128 here, which the output \
                 profile keeps. It is dropped."
            ),
            (
                Some(0),
                Some(4),
                "The image's dither, threshold with threshold 90, never printed: v5 prints the \
                 whole label with one dither, floyd-steinberg with threshold 128 here, which the \
                 output profile keeps. It is dropped."
            ),
            (
                Some(0),
                Some(5),
                "The image's dither, auto with threshold 128, never printed: v5 prints the whole \
                 label with one dither, floyd-steinberg with threshold 128 here, which the output \
                 profile keeps. It is dropped."
            ),
        ]
    );
    // The same algorithm with another threshold is another dither.
    let (_, document) = corpus_document("elements");
    assert_eq!(
        element(&document, "image")["rasterHint"],
        json!({"dither": "threshold", "threshold": 160, "invert": false})
    );
    // A second image with Atkinson, which the editor prefers to the
    // threshold of the first and prints the label with.
    let input = edited("elements", |value| {
        let mut second = v5_element(value, "image").clone();
        second["id"] = json!("image-2");
        value["elements"].as_array_mut().unwrap().push(second);
        let mut entry = state(value)["elements"]["image"].clone();
        entry["dither"] = json!({"algorithm": "atkinson", "threshold": 100});
        state(value)["elements"]["image-2"] = entry;
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    assert!(element(&document, "image").get("rasterHint").is_none());
    assert_eq!(
        element(&document, "image-2")["rasterHint"],
        json!({"dither": "atkinson", "threshold": 100, "invert": false})
    );
    assert_eq!(notices(&conversion, NoticeCode::ImageDitherUnused).len(), 1);
    // A file whose images inherit the document's dither prints with it.
    let (conversion, document) = corpus_document("common");
    assert_eq!(
        element(&document, "image-zone")["rasterHint"],
        json!({"dither": "auto", "threshold": 128, "invert": false})
    );
    assert!(notices(&conversion, NoticeCode::ImageDitherUnused).is_empty());
}

// M17: resources.

#[test]
fn resources_are_keyed_by_hash_with_names_and_origins() {
    let (conversion, document) = corpus_document("resources");
    let resources = document["resources"].as_array().unwrap();
    let summary: Vec<(&str, &str, Value)> = resources
        .iter()
        .map(|resource| {
            (
                resource["name"].as_str().unwrap(),
                resource["mediaType"].as_str().unwrap(),
                resource.get("origin").cloned().unwrap_or(Value::Null),
            )
        })
        .collect();
    // The twin is merged into the first with its bytes; the unknown source
    // is dropped; the font is a resource too.
    assert_eq!(
        summary,
        [
            (
                "browser.png",
                "image/png",
                json!({"key": "browser::item-1", "source": "browser"})
            ),
            (
                "drive.png",
                "image/png",
                json!({"key": "drive::item-2", "source": "drive"})
            ),
            (
                "library.png",
                "image/png",
                json!({"key": "library::item-3", "source": "library"})
            ),
            (
                "external.png",
                "image/png",
                json!({"key": "external::item-4", "source": "external"})
            ),
            (
                "team.png",
                "image/png",
                json!({"key": "team::item-5", "source": "team"})
            ),
            ("mystery.png", "image/png", Value::Null),
            (
                "Corpus Demo 400 normal.ttf",
                "font/ttf",
                json!({"key": "library::corpus-demo", "source": "library"})
            ),
        ]
    );
    // Each holds the file's bytes, its hash and its length.
    for resource in resources {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(resource["dataBase64"].as_str().unwrap())
            .unwrap();
        assert_eq!(resource["sha256"], json!(sha256(&bytes)));
        assert_eq!(resource["byteLength"], json!(bytes.len()));
    }
    let twin = hash_of("resources", "res-browser-twin");
    assert_eq!(twin, hash_of("resources", "res-browser"));
    assert_eq!(
        element(&document, "image-res-browser-twin")["resource"],
        json!(twin)
    );
    assert_eq!(
        notices(&conversion, NoticeCode::ResourceMerged),
        [(
            None,
            None,
            format!(
                "The resources \"res-browser\" and \"res-browser-twin\" hold the same bytes; they \
                 are one resource, {twin}, with the name and origin of \"res-browser\"."
            )
            .as_str()
        )]
    );
    assert_eq!(
        notices(&conversion, NoticeCode::ResourceOriginDropped),
        [(
            None,
            None,
            "The origin of the resource \"res-mystery\" is dropped: its source \"mystery\" is not \
             one v6 knows (browser, drive, library, external or team)."
        )]
    );

    // Two font faces with the same bytes (text).
    let (conversion, document) = corpus_document("text");
    assert_eq!(document["resources"].as_array().unwrap().len(), 1);
    assert_eq!(
        notices(&conversion, NoticeCode::ResourceMerged),
        [(
            None,
            None,
            format!(
                "The resources \"font-demo\" and \"font-demo-italic\" hold the same bytes; they \
                 are one resource, {}, with the name and origin of \"font-demo\".",
                hash_of("text", "font-demo")
            )
            .as_str()
        )]
    );
    // Two images with the same bytes (images).
    let (conversion, document) = corpus_document("images");
    assert_eq!(
        element(&document, "cover")["resource"],
        element(&document, "contain")["resource"]
    );
    assert_eq!(notices(&conversion, NoticeCode::ResourceMerged).len(), 1);
}

#[test]
fn only_the_resources_the_editor_holds_are_written() {
    // The drawings the editor printed shapes with are not: the shapes are
    // native again. The font is.
    let (_, document) = corpus_document("shapes-drawn");
    assert_eq!(
        document["resources"],
        json!([{
            "sha256": hash_of("shapes-drawn", "font-demo"),
            "mediaType": "font/ttf",
            "byteLength": 400,
            "name": "Corpus Demo 400 normal.ttf",
            "dataBase64": base64::engine::general_purpose::STANDARD
                .encode(&v5_resources("shapes-drawn")[0].3)
        }])
    );
    // A file without editor state: the id is the name.
    let (_, document) = corpus_document("product-label");
    let resources = document["resources"].as_array().unwrap();
    assert_eq!(resources.len(), 1);
    assert_eq!(resources[0]["name"], json!("res-0da451048a8d5ee1"));
    // No resources, no field.
    let (_, document) = corpus_document("template");
    assert!(document.get("resources").is_none());
}

#[test]
fn a_font_only_the_editor_state_holds_is_written_from_its_bytes() {
    // Another program took the font out of the file's resources; the editor
    // still prints with the bytes its state holds.
    let input = edited("shapes-drawn", |value| {
        value["resources"]
            .as_array_mut()
            .unwrap()
            .retain(|resource| resource["id"] != json!("font-demo"));
    });
    let document = output(&converted(&input));
    let resources = document["resources"].as_array().unwrap();
    assert_eq!(resources.len(), 1);
    assert_eq!(
        resources[0]["sha256"],
        json!(hash_of("shapes-drawn", "font-demo"))
    );
    assert_eq!(resources[0]["mediaType"], json!("font/ttf"));
}

#[test]
fn a_font_of_the_editor_state_is_the_bytes_the_state_holds() {
    // Another program changed the file's bytes of a font; the editor printed
    // and saved the bytes its state holds.
    let mut state_bytes = v5_resources("text")[0].3.clone();
    state_bytes.push(0);
    let state_hash = sha256(&state_bytes);
    let file_hash = hash_of("text", "font-demo");
    let input = edited("text", |value| {
        let fonts = state(value)["fonts"].as_array_mut().unwrap();
        fonts[0]["data"] = json!(base64::engine::general_purpose::STANDARD.encode(&state_bytes));
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    let hashes: Vec<&Value> = document["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|resource| &resource["sha256"])
        .collect();
    // The state's bytes for font-demo; the italic face's state bytes are
    // still the file's.
    assert_eq!(hashes, [&json!(state_hash), &json!(file_hash)]);
    let font = document["fonts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|font| font["id"] == json!("font-demo"))
        .unwrap();
    assert_eq!(font["source"]["resource"], json!(state_hash));
    // The two faces no longer hold the same bytes.
    assert!(notices(&conversion, NoticeCode::ResourceMerged).is_empty());

    // State bytes that do not decode: the file's bytes, which the SDK
    // printed instead.
    let input = edited("text", |value| {
        for font in state(value)["fonts"].as_array_mut().unwrap() {
            font["data"] = json!("not base64!");
        }
    });
    let document = output(&converted(&input));
    assert_eq!(
        document["resources"]
            .as_array()
            .unwrap()
            .iter()
            .map(|resource| &resource["sha256"])
            .collect::<Vec<_>>(),
        [&json!(file_hash)]
    );
}

#[test]
fn a_state_font_media_type_v6_refuses_falls_back_to_the_files() {
    let input = edited("text", |value| {
        for font in state(value)["fonts"].as_array_mut().unwrap() {
            font["mimeType"] = json!("font ttf");
        }
    });
    let document = output(&converted(&input));
    assert_eq!(document["resources"][0]["mediaType"], json!("font/ttf"));
    // Neither: refused.
    let input = edited("text", |value| {
        for font in state(value)["fonts"].as_array_mut().unwrap() {
            font["mimeType"] = json!("font ttf");
        }
        for resource in value["resources"].as_array_mut().unwrap() {
            if resource["id"] == json!("font-demo") {
                // v5 reads any font/ type.
                resource["mediaType"] = json!("font/ttf bad");
            }
        }
    });
    assert_eq!(
        convert(&input, &options()).unwrap_err(),
        Refusal::NotRepresentable(
            "the resource \"font-demo\" has the media type \"font ttf\", which v6 cannot hold"
                .into()
        )
    );
}

#[test]
fn a_long_resource_name_is_cut_with_a_notice() {
    let long = "é".repeat(300);
    let input = edited("images", |value| {
        state(value)["resourceNames"]["res-1000"] = json!(long);
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    let names: Vec<usize> = document["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|resource| resource["name"].as_str().unwrap().chars().count())
        .collect();
    assert!(names.contains(&256));
    assert_eq!(
        notices(&conversion, NoticeCode::ResourceNameCut),
        [(
            None,
            None,
            "The name of the resource \"res-1000\" has 300 characters; the first 256 are kept."
        )]
    );
    // 256 characters are kept whole.
    let input = edited("images", |value| {
        state(value)["resourceNames"]["res-1000"] = json!("é".repeat(256));
    });
    assert!(notices(&converted(&input), NoticeCode::ResourceNameCut).is_empty());
}

#[test]
fn resource_data_is_standard_base64_and_long_origin_keys_are_dropped() {
    let input = edited("resources", |value| {
        let resource = &mut value["resources"][0];
        let data = resource["dataBase64"].as_str().unwrap().to_owned();
        resource["dataBase64"] = json!(format!("data:image/png;base64,{data}"));
        state(value)["resourceOrigins"]["res-drive"]["key"] = json!("k".repeat(513));
        // The editor saves a key without its account part (`portableOrigin`):
        // 516 characters, 509 without it.
        state(value)["resourceOrigins"]["res-library"]["key"] =
            json!(format!("library:account:{}", "k".repeat(500)));
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    let first = &document["resources"][0];
    let bytes = &v5_resources("resources")[0].3;
    assert_eq!(
        first["dataBase64"],
        json!(base64::engine::general_purpose::STANDARD.encode(bytes))
    );
    assert!(document["resources"][1].get("origin").is_none());
    assert_eq!(
        document["resources"][2]["origin"],
        json!({"key": format!("library::{}", "k".repeat(500)), "source": "library"})
    );
    assert_eq!(
        notices(&conversion, NoticeCode::ResourceOriginDropped)[0],
        (
            None,
            None,
            "The origin of the resource \"res-drive\" is dropped: its key has 513 characters, \
             more than the 512 v6 holds."
        )
    );
}

// M18: ids and extensions.

#[test]
fn resource_ids_v6_refuses_need_no_replacing() {
    // A resource has no id in v6, only its hash: nothing refers to the id.
    let input = edited("images", |value| {
        for resource in value["resources"].as_array_mut().unwrap() {
            if resource["id"] == json!("res-1000") {
                resource["id"] = json!("ramp 1000 é");
            }
        }
        v5_element(value, "crop-1000")["resource"] = json!("ramp 1000 é");
        let names = state(value)["resourceNames"].as_object_mut().unwrap();
        let name = names.remove("res-1000").unwrap();
        names.insert("ramp 1000 é".into(), name);
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    assert_eq!(
        element(&document, "crop-1000")["resource"],
        json!(hash_of("images", "res-1000"))
    );
    assert!(
        document["resources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|resource| resource["name"] == json!("ramp-1000.png"))
    );
    assert!(notices(&conversion, NoticeCode::IdReplaced).is_empty());
}

#[test]
fn other_programs_extensions_are_kept_and_makersbrain_ones_dropped() {
    let (conversion, document) = corpus_document("common");
    assert_eq!(
        document["extensions"],
        json!({"acme.labeller:origin": {"tool": "Acme Labeller", "version": 3}})
    );
    // The editor's three keys are mapped, not reported.
    assert!(notices(&conversion, NoticeCode::ExtensionDropped).is_empty());
    let (_, document) = corpus_document("sdk-v5-text");
    assert!(document["extensions"].get("fixture:source").is_some());
    let (_, document) = corpus_document("images");
    assert!(document.get("extensions").is_none());

    let input = edited("common", |value| {
        let extensions = value["extensions"].as_object_mut().unwrap();
        extensions.insert("makersbrain.other:thing".into(), json!({"a": 1}));
        extensions.insert("makersbrain:legacy-v3".into(), json!(true));
        extensions.insert("makersbrainy:kept".into(), json!(0.1));
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    assert_eq!(
        document["extensions"],
        json!({
            "acme.labeller:origin": {"tool": "Acme Labeller", "version": 3},
            "makersbrainy:kept": 0.1
        })
    );
    assert_eq!(
        notices(&conversion, NoticeCode::ExtensionDropped),
        [
            (
                None,
                None,
                "The extension \"makersbrain.other:thing\" is in the makersbrain namespace, which \
                 v6 reserves for Studio's own fields; Studio has no field for it, so it is \
                 dropped."
            ),
            (
                None,
                None,
                "The extension \"makersbrain:legacy-v3\" is in the makersbrain namespace, which \
                 v6 reserves for Studio's own fields; Studio has no field for it, so it is \
                 dropped."
            ),
        ]
    );
    // The render extensions of a file without editor state are mapped too.
    let input = edited("product-label", |value| {
        value["extensions"] = json!({
            "makersbrain.render:dither": {"algorithm": "atkinson", "threshold": 128},
            "makersbrain.render:images": {}
        });
    });
    let conversion = converted(&input);
    assert!(output(&conversion).get("extensions").is_none());
    assert!(notices(&conversion, NoticeCode::ExtensionDropped).is_empty());
}
