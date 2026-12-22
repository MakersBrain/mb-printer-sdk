// SPDX-License-Identifier: AGPL-3.0-or-later
//! Story E1-14: rows M1 to M10, M13 to M15 and M19 of Appendix C, the page,
//! the elements in paint order, groups, geometry and the shape, path,
//! barcode and QR code fields, and the element and zone ids of row M18.
//!
//! Each row has an assertion on a corpus file, and each lossy row asserts
//! its notice code. Where no corpus file has the case (values out of range,
//! a group holding only an empty group, ids v6 refuses in references), the
//! test edits a corpus file. Every output also passes
//! `support::assert_valid_but_unmapped`.

mod support;

use convert_v5::{Conversion, NoticeCode, Options, Refusal, convert};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::{assert_valid_but_unmapped, corpus, corpus_file};

const CONVERTED_AT: &str = "2026-12-21T12:00:00Z";

fn options() -> Options {
    Options {
        converted_at: Some(CONVERTED_AT.parse().unwrap()),
    }
}

fn converted(input: &[u8]) -> Conversion {
    let conversion = convert(input, &options()).unwrap_or_else(|refusal| panic!("{refusal}"));
    assert_valid_but_unmapped(&conversion.document_json(), input);
    conversion
}

/// The converted document, read exactly, as the canonical writer wrote it.
fn output(conversion: &Conversion) -> Value {
    let bytes = conversion.document_json();
    convert_v5::json::parse(std::str::from_utf8(&bytes).unwrap())
        .unwrap()
        .to_value()
}

/// A corpus file converted, with its document.
fn corpus_document(name: &str) -> (Conversion, Value) {
    let conversion = converted(&corpus_file(name));
    let value = output(&conversion);
    (conversion, value)
}

fn page(document: &Value) -> &Value {
    &document["pages"][0]
}

fn elements(document: &Value) -> &Vec<Value> {
    page(document)["elements"].as_array().unwrap()
}

/// The element with this v6 id.
fn element<'a>(document: &'a Value, id: &str) -> &'a Value {
    elements(document)
        .iter()
        .find(|element| element["id"] == json!(id))
        .unwrap_or_else(|| panic!("no element {id}"))
}

fn ids(document: &Value) -> Vec<&str> {
    elements(document)
        .iter()
        .map(|element| element["id"].as_str().unwrap())
        .collect()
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

/// The id a v5 id outside the v6 pattern gets.
fn replaced(id: &str) -> String {
    format!(
        "v5-{}",
        &format!("{:x}", Sha256::digest(id.as_bytes()))[..32]
    )
}

// M1: the page and its size.

#[test]
fn every_file_is_one_page_of_the_media_size() {
    for name in corpus() {
        let input = corpus_file(&name);
        let v5: Value = serde_json::from_slice(&input).unwrap();
        let conversion = converted(&input);
        let document = output(&conversion);
        assert_eq!(document["pages"].as_array().unwrap().len(), 1, "{name}");
        assert_eq!(page(&document)["id"], json!("page-1"), "{name}");
        assert_eq!(
            page(&document)["size"],
            json!({"width": v5["media"]["width"], "height": v5["media"]["height"]}),
            "{name}"
        );
    }
}

// M2: the trim shape.

#[test]
fn a_round_label_has_a_round_trim_and_others_none() {
    let (_, round) = corpus_document("media-round");
    assert_eq!(
        page(&round)["trim"],
        json!({"cornerRadius": 0, "shape": "round"})
    );
    // Continuous media is a rectangle on the page; its settings are the
    // profile's (O3, E1-17).
    for name in [
        "media-rectangle",
        "media-continuous-fixed",
        "media-continuous-fit",
    ] {
        let (_, document) = corpus_document(name);
        assert!(page(&document).get("trim").is_none(), "{name}");
    }
}

// M3: bleed, safe area, background and paper colour.

#[test]
fn bleed_safe_area_background_and_paper_colour_are_on_the_page() {
    let (conversion, document) = corpus_document("media-rectangle");
    let media = page(&document);
    assert_eq!(media["bleed"], json!(2000));
    assert_eq!(
        media["safeArea"],
        json!({"x": 3000, "y": 3000, "width": 54000, "height": 34000})
    );
    assert_eq!(
        media["background"],
        json!({"type": "solid", "color": "#eeeeee"})
    );
    assert_eq!(media["paperColor"], json!("#f5f0e6"));
    assert!(notices(&conversion, NoticeCode::ColourUnparsed).is_empty());

    // Any CSS colour sdkColour reads becomes opaque hex.
    let (_, colours) = corpus_document("colours");
    assert_eq!(page(&colours)["paperColor"], json!("#faf8f0"));
    assert_eq!(
        page(&colours)["background"],
        json!({"type": "solid", "color": "#ffffff"})
    );

    // A file without editor state has no bleed, safe area or paper colour.
    let (_, plain) = corpus_document("product-label");
    let plain = page(&plain);
    assert_eq!(plain["bleed"], json!(0));
    for key in ["safeArea", "paperColor", "background"] {
        assert!(plain.get(key).is_none(), "{key}");
    }
}

#[test]
fn a_paper_colour_sdk_colour_cannot_read_is_left_out_and_reported() {
    let input = edited("media-rectangle", |value| {
        state(value)["mediaLayout"]["paperColor"] = json!("hsl(40, 50%, 94%)");
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    assert!(page(&document).get("paperColor").is_none());
    assert_eq!(
        notices(&conversion, NoticeCode::ColourUnparsed),
        [(
            Some(0),
            None,
            "The paper colour \"hsl(40, 50%, 94%)\" is not a colour sdkColour reads; it is left \
             out, so the page shows white paper."
        )]
    );
}

// M4: zones.

#[test]
fn zones_are_on_the_page_without_names() {
    let (_, document) = corpus_document("media-rectangle");
    assert_eq!(
        page(&document)["zones"],
        json!([
            {"id": "front", "bounds": {"x": 0, "y": 0, "width": 30000, "height": 40000}},
            {
                "id": "back",
                "bounds": {"x": 30000, "y": 0, "width": 30000, "height": 40000},
                "cloneOf": "front"
            }
        ])
    );
    let (_, none) = corpus_document("text");
    assert!(page(&none).get("zones").is_none());
}

// M5: orientation, the coordinate system and the cut line.

#[test]
fn the_cut_line_shown_is_reported_as_dropped_view_state() {
    let (conversion, document) = corpus_document("media-rectangle");
    assert_eq!(
        notices(&conversion, NoticeCode::ViewDropped),
        [(
            Some(0),
            None,
            "showCutLine, whether the editor shows the cut line, is view state, which v6 does \
             not keep; it is dropped."
        )]
    );
    let keys: Vec<&str> = page(&document)
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "background",
            "bleed",
            "elements",
            "id",
            "paperColor",
            "safeArea",
            "size",
            "zones"
        ]
    );
    // A cut line not shown is the editor's default: nothing is lost.
    let (groups, _) = corpus_document("groups");
    assert!(notices(&groups, NoticeCode::ViewDropped).is_empty());
}

// M6: paint order.

#[test]
fn elements_are_in_paint_order_with_groups_flat() {
    let (_, document) = corpus_document("groups");
    assert_eq!(
        ids(&document),
        [
            "outer-rect",
            "inner-ellipse",
            "inner-text",
            "inner",
            "outer",
            "first",
            "between",
            "last",
            "interleaved",
            "hidden-child",
            "hidden-hidden",
            "hidden-fitted-qr",
            "hidden",
            "locked-child",
            "locked-locked",
            "locked",
            "zone-inherits",
            "zone-own",
            "zoned",
        ]
    );
}

#[test]
fn paint_order_is_a_stable_sort_by_z_index() {
    let (_, original) = corpus_document("elements");
    let order: Vec<String> = ids(&original).iter().map(|id| (*id).to_owned()).collect();
    // The file's array order does not matter, only zOrder.
    let reversed = edited("elements", |value| {
        value["elements"].as_array_mut().unwrap().reverse();
    });
    let document = output(&converted(&reversed));
    assert_eq!(ids(&document), order);
    // Equal zOrders keep the file's order.
    let tied = edited("elements", |value| {
        let elements = value["elements"].as_array_mut().unwrap();
        elements.reverse();
        for element in elements {
            element["zOrder"] = json!(0);
        }
    });
    let document = output(&converted(&tied));
    let mut reversed_order = order.clone();
    reversed_order.reverse();
    assert_eq!(ids(&document), reversed_order);
}

// M7: groups.

#[test]
fn groups_keep_their_children_values_and_recomputed_boxes() {
    let (conversion, document) = corpus_document("groups");
    let group = |id: &str| element(&document, id);
    assert_eq!(
        group("inner")["children"],
        json!(["inner-ellipse", "inner-text"])
    );
    assert_eq!(group("outer")["children"], json!(["outer-rect", "inner"]));
    // The children of `interleaved` are not next to each other in paint
    // order (`between` is painted between them), and stay where they are.
    assert_eq!(group("interleaved")["children"], json!(["first", "last"]));
    // Boxes from the children, as fitGroupsToChildren computes them: v5
    // writes every group at 0, 0.
    let boxes = [
        ("inner", [2000, 4000, 14000, 11000]),
        ("outer", [2000, 2000, 14000, 13000]),
        ("interleaved", [20000, 2000, 14000, 10000]),
        ("hidden", [2000, 18000, 22000, 11000]),
        ("locked", [28000, 18000, 14000, 11000]),
        // zone-inherits sits in the group's zone `left` (0, 30) and
        // zone-own in its own zone `right` (30, 30); the box is relative to
        // the group's zone.
        ("zoned", [2000, 32000, 80000, 4000]),
    ];
    for (id, [x, y, width, height]) in boxes {
        assert_eq!(
            group(id)["transform"],
            json!({"x": x, "y": y, "width": width, "height": height, "rotation": 0}),
            "{id}"
        );
    }
    // The group's own opacity, visibility, locking and zone, not pushed down
    // (S8 says in the schema that they apply to the children).
    assert_eq!(group("outer")["opacity"], json!(800));
    assert_eq!(group("inner")["opacity"], json!(500));
    assert_eq!(group("inner-ellipse")["opacity"], json!(600));
    assert_eq!(group("hidden")["visible"], json!(false));
    assert_eq!(group("hidden-child")["visible"], json!(true));
    assert_eq!(group("locked")["locked"], json!(true));
    assert_eq!(group("locked-child")["locked"], json!(false));
    assert_eq!(group("zoned")["constraints"], json!({"zone": "left"}));
    assert!(group("zone-inherits").get("constraints").is_none());
    // The empty group is dropped and reported.
    assert!(!ids(&document).contains(&"empty"));
    assert_eq!(
        notices(&conversion, NoticeCode::GroupEmptyDropped),
        [(
            Some(0),
            Some(9),
            "The group \"empty\" has no children; it is dropped, because a v6 group has at \
             least one."
        )]
    );
}

#[test]
fn group_boxes_use_the_zone_a_child_takes_from_its_group() {
    let (_, document) = corpus_document("common");
    // The child has no zone and takes its group's, `right` at x 36 mm; the
    // group's box is relative to the same zone.
    assert_eq!(
        element(&document, "group-zone")["transform"],
        json!({"x": 58000, "y": 22000, "width": 12000, "height": 8000, "rotation": 0})
    );
    assert_eq!(
        element(&document, "group-aspect")["transform"],
        json!({"x": 58000, "y": 32000, "width": 12000, "height": 8000, "rotation": 0})
    );
}

#[test]
fn a_group_holding_only_an_empty_group_is_dropped_too() {
    let input = edited("groups", |value| {
        let mut wrapper = v5_element(value, "empty").clone();
        wrapper["id"] = json!("wrapper");
        wrapper["children"] = json!(["empty"]);
        wrapper["zOrder"] = json!(20);
        v5_element(value, "empty")["groupId"] = json!("wrapper");
        value["elements"].as_array_mut().unwrap().push(wrapper);
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    assert!(!ids(&document).contains(&"empty"));
    assert!(!ids(&document).contains(&"wrapper"));
    assert_eq!(
        notices(&conversion, NoticeCode::GroupEmptyDropped),
        [
            (
                Some(0),
                Some(9),
                "The group \"empty\" has no children; it is dropped, because a v6 group has at \
                 least one."
            ),
            (
                Some(0),
                Some(20),
                "The group \"wrapper\" holds only groups that are dropped because they are \
                 empty; it is dropped too."
            )
        ]
    );
}

// M8: micrometres and millidegrees.

#[test]
fn every_transform_is_the_files_own_in_micrometres_and_millidegrees() {
    let mut checked = 0;
    for name in corpus() {
        let input = corpus_file(&name);
        let v5: Value = serde_json::from_slice(&input).unwrap();
        let document = output(&converted(&input));
        for item in v5["elements"].as_array().unwrap() {
            let id = item["id"].as_str().unwrap();
            if item["type"] == json!("group") || id == "élément 1" {
                continue;
            }
            let t = &item["transform"];
            assert_eq!(
                element(&document, id)["transform"],
                json!({
                    "x": t["x"],
                    "y": t["y"],
                    "width": t["width"],
                    "height": t["height"],
                    "rotation": t["rotationMillidegrees"]
                }),
                "{name} {id}"
            );
            checked += 1;
        }
    }
    assert!(checked > 100, "{checked}");
    let (_, common) = corpus_document("common");
    assert_eq!(
        element(&common, "text-aspect")["transform"]["rotation"],
        json!(15000)
    );
}

#[test]
fn a_length_v6_cannot_hold_is_refused() {
    // v5 lengths have no limit; v6 positions and sizes are within 100 m.
    let input = edited("elements", |value| {
        v5_element(value, "code128")["transform"]["x"] = json!(100_000_001);
    });
    assert_eq!(
        convert(&input, &options()).unwrap_err(),
        Refusal::NotRepresentable(
            "the x of the element \"code128\" is 100000001 micrometres, outside the v6 range \
             -100000000 to 100000000"
                .into()
        )
    );
    let input = edited("text", |value| {
        value["media"]["width"] = json!(100_000_001);
        value["media"]["printableBounds"]["width"] = json!(100_000_001);
    });
    assert_eq!(
        convert(&input, &options()).unwrap_err(),
        Refusal::NotRepresentable(
            "the media width is 100000001 micrometres, outside the v6 range 1 to 100000000".into()
        )
    );
    // At the limit it converts.
    let input = edited("elements", |value| {
        v5_element(value, "code128")["transform"]["x"] = json!(-100_000_000);
    });
    let document = output(&converted(&input));
    assert_eq!(
        element(&document, "code128")["transform"]["x"],
        json!(-100_000_000)
    );
}

// M9: opacity in permille.

#[test]
fn every_opacity_is_in_permille() {
    for name in corpus() {
        let input = corpus_file(&name);
        let v5: Value = serde_json::from_slice(&input).unwrap();
        let document = output(&converted(&input));
        for item in v5["elements"].as_array().unwrap() {
            let id = item["id"].as_str().unwrap();
            if id == "élément 1" || id == "empty" {
                continue;
            }
            // A shape printed as an SVG drawing has its opacity in the
            // drawing and in its saved fallback, which the editor reads.
            let expected = match (name.as_str(), id) {
                ("shapes-drawn", "grid") => 700,
                _ => item["opacityPermille"].as_i64().unwrap_or(1000),
            };
            assert_eq!(
                element(&document, id)["opacity"],
                json!(expected),
                "{name} {id}"
            );
        }
    }
}

// M10: constraints.

#[test]
fn aspect_and_zone_are_kept_and_the_other_kinds_dropped() {
    let (conversion, document) = corpus_document("common");
    assert_eq!(
        element(&document, "text-zone")["constraints"],
        json!({"zone": "left"})
    );
    assert_eq!(
        element(&document, "text-aspect")["constraints"],
        json!({"preserveAspect": true})
    );
    assert_eq!(
        element(&document, "drawn-constrained")["constraints"],
        json!({"preserveAspect": true, "zone": "left"})
    );
    assert!(element(&document, "all").get("constraints").is_none());
    let dropped = notices(&conversion, NoticeCode::ConstraintDropped);
    assert_eq!(dropped.len(), 21);
    assert_eq!(
        dropped[0],
        (
            Some(0),
            Some(0),
            "The element's inside-media constraint is dropped: v6 keeps only aspect and zone \
             (W8)."
        )
    );
    assert_eq!(
        dropped[1].2,
        "The element's min-size constraint is dropped: v6 keeps only aspect and zone (W8)."
    );
    assert_eq!(
        dropped[20],
        (
            Some(0),
            Some(24),
            "The element's min-size and inside-media constraints are dropped: v6 keeps only \
             aspect and zone (W8)."
        )
    );
    // A group's zone stays on the group (S8).
    let (_, groups) = corpus_document("groups");
    assert_eq!(
        element(&groups, "zone-own")["constraints"],
        json!({"zone": "right"})
    );
}

#[test]
fn a_zone_the_page_does_not_have_is_dropped() {
    let input = edited("groups", |value| {
        state(value)["elements"]["zone-own"]["constraints"] =
            json!([{"kind": "zone", "value": "nowhere"}]);
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    assert!(element(&document, "zone-own").get("constraints").is_none());
    // The editor stops at the first zone named, `nowhere`, and places
    // zone-own on the page at (32, 32) mm (`effectiveElementZone`, and the
    // SDK's `effective_zone`). In v6 it takes the group's zone `left`, at
    // (0, 30) mm (S8), so its position moves into that zone to stay there.
    assert_eq!(
        element(&document, "zone-own")["transform"],
        json!({"x": 32000, "y": 2000, "width": 20000, "height": 4000, "rotation": 0})
    );
    // The group's box: zone-inherits at (2, 62) to (22, 66) mm on the page
    // and zone-own at (32, 32) to (52, 36), in the zone `left`.
    assert_eq!(
        element(&document, "zoned")["transform"],
        json!({"x": 2000, "y": 2000, "width": 50000, "height": 34000, "rotation": 0})
    );
    assert_eq!(
        notices(&conversion, NoticeCode::ConstraintDropped),
        [(
            Some(0),
            Some(18),
            "The element's zone constraint names \"nowhere\", which is not a zone of the page; \
             it is dropped, and the element now takes the zone \"left\" from its group, and \
             its position is moved into that zone so that it stays where the editor placed \
             it, relative to the page."
        )]
    );

    // Without a zone to take from a group, the element stays as it is.
    let input = edited("groups", |value| {
        state(value)["elements"]["zoned"]["constraints"] =
            json!([{"kind": "zone", "value": "nowhere"}]);
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    assert!(element(&document, "zoned").get("constraints").is_none());
    // zone-inherits now sits on the page in both, as does the group;
    // zone-own keeps its zone `right`.
    assert_eq!(
        element(&document, "zone-inherits")["transform"],
        json!({"x": 2000, "y": 32000, "width": 20000, "height": 4000, "rotation": 0})
    );
    assert_eq!(
        element(&document, "zone-own")["constraints"],
        json!({"zone": "right"})
    );
    assert_eq!(
        notices(&conversion, NoticeCode::ConstraintDropped),
        [(
            Some(0),
            Some(19),
            "The element's zone constraint names \"nowhere\", which is not a zone of the page; \
             it is dropped, and it stays where the editor placed it, relative to the page."
        )]
    );
}

// M13: shapes, paths and generators.

#[test]
fn polygon_star_and_rectangle_fields_are_in_their_units() {
    let (_, document) = corpus_document("elements");
    let polygon = element(&document, "polygon");
    assert_eq!(
        (
            &polygon["type"],
            &polygon["sides"],
            &polygon["rounded"],
            &polygon["randomAmount"],
            &polygon["randomSeed"]
        ),
        (
            &json!("polygon"),
            &json!(6),
            &json!(0),
            &json!(0),
            &json!(1)
        )
    );
    let star = element(&document, "star");
    assert_eq!(star["points"], json!(5));
    assert!(star.get("sides").is_none());
    assert_eq!(star["innerRadius"], json!(450));

    let (_, drawn) = corpus_document("shapes-drawn");
    assert_eq!(element(&drawn, "grid")["rounded"], json!(200));
    let star = element(&drawn, "star");
    assert_eq!(
        [
            &star["points"],
            &star["innerRadius"],
            &star["randomAmount"],
            &star["randomSeed"]
        ],
        [&json!(7), &json!(400), &json!(300), &json!(7)]
    );
    assert_eq!(element(&drawn, "rounded")["cornerRadius"], json!(2000));
    assert_eq!(element(&drawn, "diagonal")["cornerRadius"], json!(0));
}

#[test]
fn path_commands_are_the_editors_bit_for_bit() {
    let mut values = 0;
    for name in corpus() {
        let input = corpus_file(&name);
        let (view, _) = convert_v5::editor_view(&input).unwrap();
        let document = output(&converted(&input));
        for item in &view.elements {
            let convert_v5::editor_view::ElementKind::Path(path) = &item.kind else {
                continue;
            };
            let commands = element(&document, &item.id)["commands"].as_array().unwrap();
            assert_eq!(commands.len(), path.commands.len());
            for (command, expected) in commands.iter().zip(&path.commands) {
                assert_eq!(
                    command["kind"],
                    serde_json::to_value(expected.kind).unwrap()
                );
                let written: Vec<f64> = command
                    .get("values")
                    .and_then(Value::as_array)
                    .map(|values| values.iter().map(|v| v.as_f64().unwrap()).collect())
                    .unwrap_or_default();
                let bits = |value: f64| if value == 0.0 { 0 } else { value.to_bits() };
                assert_eq!(
                    written.iter().map(|v| bits(*v)).collect::<Vec<_>>(),
                    expected.values.iter().map(|v| bits(*v)).collect::<Vec<_>>(),
                    "{name} {}",
                    item.id
                );
                values += written.len();
            }
        }
    }
    assert_eq!(values, 740);
}

#[test]
fn paths_keep_their_fill_rule_outlined_text_and_generator() {
    let (_, document) = corpus_document("shapes-drawn");
    let outlined = element(&document, "outlined-text");
    assert_eq!(outlined["fillRule"], json!("evenodd"));
    // The font is E1-16's, from the font resource the placement records
    // (tests/text.rs).
    assert_eq!(outlined["outlinedText"]["text"], json!("A"));
    assert_eq!(element(&document, "nonzero")["fillRule"], json!("nonzero"));
    let generators = [
        (
            "spiral",
            json!({"kind": "spiral", "turns": 3000, "divergence": 1000, "innerRadius": 100,
                   "reverse": true}),
        ),
        (
            // Both vanishing points, as the editor keeps both.
            "box3d-one",
            json!({"kind": "box3d", "perspective": "one-point", "depth": 1000,
                   "vanishing": [{"x": 500, "y": 50}, {"x": 1500, "y": 500}]}),
        ),
        (
            "box3d-two",
            json!({"kind": "box3d", "perspective": "two-point", "depth": 800,
                   "vanishing": [{"x": -500, "y": 100}, {"x": 1500, "y": 100}]}),
        ),
        (
            "dip-pen",
            json!({"kind": "dipPen", "width": 4000, "thinning": 100, "angle": 30000,
                   "mass": 2000, "fixation": -90000, "pressureSensitive": true,
                   "minWidth": 500, "maxWidth": 2000}),
        ),
        (
            "dip-pen-plain",
            json!({"kind": "dipPen", "width": 2000, "thinning": 200, "angle": 45000,
                   "mass": 1000, "fixation": 0, "pressureSensitive": false,
                   "minWidth": 500, "maxWidth": 2000}),
        ),
    ];
    for (id, generator) in generators {
        assert_eq!(element(&document, id)["generator"], generator, "{id}");
    }
}

#[test]
fn generator_values_are_rounded_half_away_from_zero_and_clamped_to_the_schema() {
    // A generator's drawing is its commands (W5), which are kept: its
    // values only need to be ones v6 holds.
    let input = edited("shapes-drawn", |value| {
        let elements = &mut state(value)["elements"];
        let pen = &mut elements["dip-pen"]["fallback"]["generator"];
        pen["mass"] = json!(12);
        pen["thinning"] = json!(12.25);
        pen["angle"] = json!(-0.0005);
        pen["fixation"] = json!(-200);
        pen["widthMm"] = json!(0);
        elements["spiral"]["fallback"]["generator"]["turns"] = json!(2000);
        let box3d = &mut elements["box3d-two"]["fallback"]["generator"];
        box3d["vanishingX"] = json!(-1.5);
        box3d["depth"] = json!(0.01);
        elements["rounded"]["fallback"]["cornerRadius"] = json!(-1);
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    assert_eq!(
        element(&document, "dip-pen")["generator"],
        json!({"kind": "dipPen", "width": 1, "thinning": 123, "angle": -1, "mass": 10000,
               "fixation": -180000, "pressureSensitive": true, "minWidth": 500,
               "maxWidth": 2000})
    );
    assert_eq!(
        element(&document, "spiral")["generator"]["turns"],
        json!(1_000_000)
    );
    assert_eq!(
        element(&document, "box3d-two")["generator"]["vanishing"][0],
        json!({"x": -1000, "y": 100})
    );
    assert_eq!(
        element(&document, "box3d-two")["generator"]["depth"],
        json!(50)
    );
    assert_eq!(element(&document, "rounded")["cornerRadius"], json!(0));

    let clamped = notices(&conversion, NoticeCode::GeneratorClamped);
    let messages: Vec<&str> = clamped.iter().map(|(_, _, message)| *message).collect();
    assert_eq!(
        messages,
        [
            "The rectangle's cornerRadius, -1 in the editor, is -1000 in v6 units, outside the \
             v6 range 0 to 100000000; it is clamped to 0.",
            "The spiral generator's turns, 2000 in the editor, is 2000000 in v6 units, outside \
             the v6 range 1 to 1000000; it is clamped to 1000000.",
            "The box3d generator's vanishingX, -1.5 in the editor, is -1500 in v6 units, \
             outside the v6 range -1000 to 2000; it is clamped to -1000.",
            "The box3d generator's depth, 0.01 in the editor, is 10 in v6 units, outside the \
             v6 range 50 to 2000; it is clamped to 50.",
            "The dipPen generator's widthMm, 0 in the editor, is 0 in v6 units, outside the v6 \
             range 1 to 100000000; it is clamped to 1.",
            "The dipPen generator's mass, 12 in the editor, is 12000 in v6 units, outside the \
             v6 range 200 to 10000; it is clamped to 10000.",
            "The dipPen generator's fixation, -200 in the editor, is -200000 in v6 units, \
             outside the v6 range -180000 to 180000; it is clamped to -180000.",
        ]
    );
    assert!(
        clamped
            .iter()
            .all(|(page, element, _)| *page == Some(0) && element.is_some())
    );
}

#[test]
fn a_large_corner_radius_is_kept() {
    // The editor draws at most half the shorter side; the value stays, as
    // v6 holds it and draws it the same way.
    let input = edited("shapes-drawn", |value| {
        state(value)["elements"]["rounded"]["fallback"]["cornerRadius"] = json!(500);
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    assert_eq!(
        element(&document, "rounded")["cornerRadius"],
        json!(500_000)
    );
    assert!(notices(&conversion, NoticeCode::GeneratorClamped).is_empty());
}

#[test]
fn polygon_and_star_values_are_clamped_to_what_the_editor_draws() {
    // shapeVertices (shape-geometry.ts:7-22), which the canvas and thermal
    // printing both use, draws 3 to 24 sides, rounded and randomAmount at
    // most 0.45, a star's innerRadius from 0.1 to 0.9, and the seed
    // `(randomSeed ?? 1) >>> 0`.
    let input = edited("shapes-drawn", |value| {
        let elements = &mut state(value)["elements"];
        let grid = &mut elements["grid"]["fallback"];
        grid["sides"] = json!(30);
        grid["rounded"] = json!(0.6);
        grid["randomAmount"] = json!(0.7);
        let star = &mut elements["star"]["fallback"];
        star["innerRadius"] = json!(0.95);
        star["randomSeed"] = json!(7.6);
        star["sides"] = json!(2.4);
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    let grid = element(&document, "grid");
    assert_eq!(
        [&grid["sides"], &grid["rounded"], &grid["randomAmount"]],
        [&json!(24), &json!(450), &json!(450)]
    );
    let star = element(&document, "star");
    assert_eq!(
        [&star["points"], &star["innerRadius"], &star["randomSeed"]],
        [&json!(3), &json!(900), &json!(7)]
    );
    let messages: Vec<&str> = notices(&conversion, NoticeCode::GeneratorClamped)
        .iter()
        .map(|(_, _, message)| *message)
        .collect();
    assert_eq!(
        messages,
        [
            "The polygon's sides, 30 in the editor, is 30 in v6 units, outside the range the \
             editor draws and prints, 3 to 24; it is clamped to 24, as the editor drew it.",
            "The polygon's rounded, 0.6 in the editor, is 600 in v6 units, outside the range \
             the editor draws and prints, 0 to 450; it is clamped to 450, as the editor drew it.",
            "The polygon's randomAmount, 0.7 in the editor, is 700 in v6 units, outside the \
             range the editor draws and prints, 0 to 450; it is clamped to 450, as the editor \
             drew it.",
            "The star's points (sides), 2.4 in the editor, is 2 in v6 units, outside the range \
             the editor draws and prints, 3 to 24; it is clamped to 3, as the editor drew it.",
            "The star's innerRadius, 0.95 in the editor, is 950 in v6 units, outside the range \
             the editor draws and prints, 100 to 900; it is clamped to 900, as the editor drew \
             it.",
            "The star's randomSeed, 7.6 in the editor, is drawn with the seed 7, its ToUint32 \
             value; it is written as 7.",
        ]
    );

    // A negative seed wraps as `>>> 0` does.
    let input = edited("shapes-drawn", |value| {
        state(value)["elements"]["star"]["fallback"]["randomSeed"] = json!(-1);
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    assert_eq!(
        element(&document, "star")["randomSeed"],
        json!(4_294_967_295_u32)
    );
    assert_eq!(
        notices(&conversion, NoticeCode::GeneratorClamped)
            .iter()
            .map(|(_, _, message)| *message)
            .collect::<Vec<_>>(),
        [
            "The star's randomSeed, -1 in the editor, is drawn with the seed 4294967295, its \
          ToUint32 value; it is written as 4294967295."
        ]
    );
}

#[test]
fn missing_shape_values_are_the_ones_the_editor_draws_with() {
    let input = edited("shapes-drawn", |value| {
        let elements = &mut state(value)["elements"];
        let grid = elements["grid"]["fallback"].as_object_mut().unwrap();
        grid.remove("sides");
        grid.remove("randomSeed");
        let star = elements["star"]["fallback"].as_object_mut().unwrap();
        star.remove("sides");
        star.remove("innerRadius");
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    assert_eq!(element(&document, "grid")["sides"], json!(6));
    // v6 has no default seed: the editor's, 1, is written.
    assert_eq!(element(&document, "grid")["randomSeed"], json!(1));
    assert_eq!(element(&document, "star")["points"], json!(5));
    assert_eq!(element(&document, "star")["innerRadius"], json!(450));
    assert!(notices(&conversion, NoticeCode::GeneratorClamped).is_empty());
}

#[test]
fn a_path_without_commands_is_refused() {
    let input = edited("shapes-drawn", |value| {
        state(value)["elements"]["nonzero"]["fallback"]["commands"] = json!([]);
    });
    assert_eq!(
        convert(&input, &options()).unwrap_err(),
        Refusal::NotRepresentable(
            "the path \"nonzero\" has no commands, and a v6 path has at least one".into()
        )
    );
}

// M14 and M15: barcodes and QR codes.

#[test]
fn barcodes_have_data_upc_a_and_always_human_readable() {
    let (_, document) = corpus_document("elements");
    let barcode = |id: &str| {
        let element = element(&document, id);
        (
            element["data"].clone(),
            element["symbology"].clone(),
            element["humanReadable"].clone(),
        )
    };
    assert_eq!(
        barcode("code128"),
        (json!("MB-0042"), json!("code128"), json!(true))
    );
    assert_eq!(
        barcode("ean13"),
        (json!("5901234123457"), json!("ean13"), json!(false))
    );
    assert_eq!(
        barcode("upca"),
        (json!("036000291452"), json!("upc-a"), json!(true))
    );
    assert_eq!(
        barcode("code39"),
        (json!("MB-42"), json!("code39"), json!(true))
    );
    // Written even when it is v6's default, because v5's default differs.
    let bytes = String::from_utf8(converted(&corpus_file("elements")).document_json()).unwrap();
    assert_eq!(bytes.matches("\"humanReadable\": true").count(), 3);
}

#[test]
fn qr_codes_have_data_error_correction_quiet_zone_and_fit() {
    let (_, document) = corpus_document("elements");
    let qr = |id: &str| {
        let element = element(&document, id);
        assert_eq!(element["type"], json!("qr-code"));
        (
            element["data"].clone(),
            element["errorCorrection"].clone(),
            element["quietZone"].clone(),
            element["fitToBox"].clone(),
        )
    };
    let url = |level: &str| json!(format!("https://makersbrain.com/{level}"));
    assert_eq!(qr("qr-l"), (url("l"), json!("L"), json!(4), json!(false)));
    assert_eq!(qr("qr-m"), (url("m"), json!("M"), json!(4), json!(false)));
    assert_eq!(
        qr("qr-q-fitted"),
        (url("q"), json!("Q"), json!(4), json!(true))
    );
    assert_eq!(
        qr("qr-h-fitted"),
        (url("h"), json!("H"), json!(2), json!(true))
    );
    assert!(
        notices(
            &converted(&corpus_file("elements")),
            NoticeCode::QrQuietZoneClamped
        )
        .is_empty()
    );
    // v6 holds at most 16. The SDK prints an unfitted code's quiet zone
    // above 16 as 16 (render.rs:1985); the editor prints a fitted code
    // itself, with the whole quiet zone (thermal-qr.ts:17).
    let input = edited("elements", |value| {
        v5_element(value, "qr-l")["quietZone"] = json!(40);
        v5_element(value, "qr-q-fitted")["quietZone"] = json!(17);
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    assert_eq!(element(&document, "qr-l")["quietZone"], json!(16));
    assert_eq!(element(&document, "qr-q-fitted")["quietZone"], json!(16));
    let v5: Value = serde_json::from_slice(&input).unwrap();
    let index = |id: &str| {
        v5["elements"]
            .as_array()
            .unwrap()
            .iter()
            .position(|element| element["id"] == json!(id))
    };
    assert_eq!(
        notices(&conversion, NoticeCode::QrQuietZoneClamped),
        [
            (
                Some(0),
                index("qr-l"),
                "The QR code's quiet zone is 40 modules, more than the 16 v6 holds; it is 16, \
                 which is what the SDK printed for it."
            ),
            (
                Some(0),
                index("qr-q-fitted"),
                "The QR code's quiet zone is 17 modules, more than the 16 v6 holds; it is 16, so \
                 the fitted code prints larger in its box than the editor printed it."
            )
        ]
    );
}

#[test]
fn data_longer_than_v6_allows_is_refused() {
    let input = edited("elements", |value| {
        v5_element(value, "code128")["data"] = json!("A".repeat(4097));
    });
    let refusal = convert(&input, &options()).unwrap_err();
    assert_eq!(
        refusal,
        Refusal::NotRepresentable(
            "the barcode \"code128\" holds 4097 characters, more than the 4096 v6 allows, and \
             a shorter code would print differently"
                .into()
        )
    );
    assert_eq!(
        refusal.to_string(),
        "the file cannot be converted without changing what it prints: the barcode \
         \"code128\" holds 4097 characters, more than the 4096 v6 allows, and a shorter code \
         would print differently"
    );
    let input = edited("elements", |value| {
        v5_element(value, "qr-m")["data"] = json!("é".repeat(4096));
    });
    let document = output(&converted(&input));
    assert_eq!(
        element(&document, "qr-m")["data"]
            .as_str()
            .unwrap()
            .chars()
            .count(),
        4096
    );
}

// M19: names, visibility and locking.

#[test]
fn names_are_the_editors_cut_to_256_characters() {
    let (conversion, document) = corpus_document("common");
    let id = replaced("élément 1");
    let name = element(&document, &id)["name"].as_str().unwrap();
    assert_eq!(name.chars().count(), 256);
    assert!(name.starts_with("A name longer than 256 characters: long name"));
    assert_eq!(
        notices(&conversion, NoticeCode::ElementNameCut),
        [(
            Some(0),
            Some(23),
            "The element's name has 298 characters; the first 256 are kept."
        )]
    );
    assert_eq!(element(&document, "text-zone")["name"], json!("text-zone"));
    // Without editor state there is no name: the editor shows the type,
    // which the file does not hold.
    let (_, plain) = corpus_document("product-label");
    assert!(
        elements(&plain)
            .iter()
            .all(|element| element.get("name").is_none())
    );
}

#[test]
fn visibility_and_locking_are_the_elements_own() {
    let (_, document) = corpus_document("groups");
    // The file holds them with the group's applied; v6 keeps each element's
    // own value and the group's on the group.
    let state = |id: &str| {
        let element = element(&document, id);
        (element["visible"].clone(), element["locked"].clone())
    };
    assert_eq!(state("hidden-child"), (json!(true), json!(false)));
    assert_eq!(state("hidden-hidden"), (json!(false), json!(false)));
    assert_eq!(state("locked-child"), (json!(true), json!(false)));
    assert_eq!(state("locked-locked"), (json!(true), json!(true)));
}

// M18 (ids), for elements and zones.

#[test]
fn ids_v6_refuses_are_replaced_with_every_reference() {
    let (conversion, document) = corpus_document("common");
    let id = replaced("élément 1");
    assert!(ids(&document).contains(&id.as_str()));
    assert_eq!(
        notices(&conversion, NoticeCode::IdReplaced),
        [(
            Some(0),
            Some(23),
            format!(
                "The element id \"élément 1\" does not match the v6 id pattern; it is {id}, in \
                 every reference to it too."
            )
            .as_str()
        )]
    );

    // In a group's children and as the story a frame shows.
    let input = edited("groups", |value| {
        v5_element(value, "inner-text")["id"] = json!("inner text");
        v5_element(value, "inner")["children"] = json!(["inner-ellipse", "inner text"]);
        let entries = state(value)["elements"].as_object_mut().unwrap();
        let entry = entries.remove("inner-text").unwrap();
        entries.insert("inner text".into(), entry);
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    let id = replaced("inner text");
    assert_eq!(
        element(&document, "inner")["children"],
        json!(["inner-ellipse", id])
    );
    assert_eq!(element(&document, &id)["story"], json!(id));
    assert_eq!(
        notices(&conversion, NoticeCode::IdReplaced)
            .iter()
            .map(|(page, element, _)| (*page, *element))
            .collect::<Vec<_>>(),
        [(Some(0), Some(2))]
    );

    // A zone, in a constraint and a clone.
    let input = edited("media-rectangle", |value| {
        value["media"]["zones"][0]["id"] = json!("front zone");
        value["media"]["zones"][1]["cloneOf"] = json!("front zone");
        v5_element(value, "in-zone")["constraints"]["zone"] = json!("front zone");
        state(value)["elements"]["in-zone"]["constraints"] =
            json!([{"kind": "zone", "value": "front zone"}]);
    });
    let conversion = converted(&input);
    let document = output(&conversion);
    let zone = replaced("front zone");
    assert_eq!(page(&document)["zones"][0]["id"], json!(zone));
    assert_eq!(page(&document)["zones"][1]["cloneOf"], json!(zone));
    assert_eq!(
        element(&document, "in-zone")["constraints"],
        json!({"zone": zone})
    );
    assert_eq!(
        notices(&conversion, NoticeCode::IdReplaced),
        [(
            Some(0),
            None,
            format!(
                "The zone id \"front zone\" does not match the v6 id pattern; it is {zone}, in \
                 every reference to it too."
            )
            .as_str()
        )]
    );
}

// What E1-15 completes.

#[test]
fn fields_of_later_stories_are_left_or_marked() {
    let (_, document) = corpus_document("elements");
    // A frame shows the story with its own id (E1-16, tests/text.rs), and
    // keeps its overflow and vertical alignment (T7).
    let text = element(&document, "text");
    assert_eq!(
        (&text["story"], &text["overflow"], &text["verticalAlign"]),
        (&json!("text"), &json!("word-wrap"), &json!("top"))
    );
    // Images and SVGs name the resource by the file's SHA-256.
    let mut v5: Value = serde_json::from_slice(&corpus_file("elements")).unwrap();
    let hash = |v5: &mut Value, id: &str| {
        let resource = v5_element(v5, id)["resource"].clone();
        v5["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == resource)
            .unwrap()["sha256"]
            .clone()
    };
    let image = element(&document, "image");
    assert_eq!(image["resource"], hash(&mut v5, "image"));
    assert_eq!(image["fit"], json!("contain"));
    assert!(image.get("crop").is_none() && image.get("rasterHint").is_none());
    assert_eq!(element(&document, "svg")["resource"], hash(&mut v5, "svg"));
    // A line is stroked with its own width and the marker paint.
    assert_eq!(
        element(&document, "line")["stroke"],
        json!({"width": 500, "dash": "solid", "cap": "butt", "join": "miter",
               "paint": {"type": "solid", "color": {"swatch": "convert-v5.unmapped-paint"}}})
    );
    // No fill, stroke or colour yet on other elements.
    for element in elements(&document) {
        if element["type"] != json!("line") {
            assert!(element.get("stroke").is_none(), "{element}");
        }
        assert!(element.get("fill").is_none(), "{element}");
        assert!(element.get("color").is_none(), "{element}");
    }
    let (_, drawn) = corpus_document("shapes-drawn");
    assert!(
        element(&drawn, "box3d-one")["generator"]
            .get("faceFills")
            .is_none()
    );
}
