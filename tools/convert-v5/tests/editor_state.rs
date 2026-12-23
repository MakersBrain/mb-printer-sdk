// SPDX-License-Identifier: AGPL-3.0-or-later
//! Story E1-13: an editor state the editor cannot use is read as the editor
//! reads it, with a notice.
//!
//! What the editor does (`decodeEditorMetadata`, mb-studio
//! `packages/studio-editor/src/engine/editor-metadata.ts:267-480`): a state
//! that is not an object is no state at all (`editor_state.ignored`); in an
//! object, each field its decoder refuses is dropped on its own, so the file
//! reads exactly as if the field were not there, and a value out of range is
//! clamped (`editor_state.field_invalid`, naming the field). Each case here
//! was also run through the editor's own `fromSdkDocument`, which gave the
//! same document except where the module documentation of `editor_state`
//! says the port keeps less.

mod support;

use convert_v5::editor_view::{
    Dither, DitherAlgorithm, EditorView, Element, ElementKind, ImageFit, TextRun,
};
use convert_v5::json::Json;
use convert_v5::{NoticeCode, Report};
use serde_json::{Value, json};
use support::corpus_file;

/// A change to a file's JSON.
type Edit = Box<dyn Fn(&mut Value)>;

/// A corpus file with its JSON changed by `edit`, read as the editor reads
/// it.
fn read(name: &str, edit: impl FnOnce(&mut Value)) -> (EditorView, Report) {
    let mut value: Value = serde_json::from_slice(&corpus_file(name)).unwrap();
    edit(&mut value);
    convert_v5::editor_view(&serde_json::to_vec(&value).unwrap()).unwrap()
}

/// A corpus file with its text changed by `edit`, read as the editor reads
/// it. Unlike [`read`], which goes through `serde_json::Value` and so sorts
/// every object's keys, this keeps the file's key order, which the
/// comparison of runs depends on.
fn read_text(name: &str, edit: &[(&str, &str)]) -> EditorView {
    let mut text = String::from_utf8(corpus_file(name)).unwrap();
    for (old, new) in edit {
        assert_eq!(text.matches(old).count(), 1, "{old}");
        text = text.replace(old, new);
    }
    convert_v5::editor_view(text.as_bytes()).unwrap().0
}

fn state(value: &mut Value) -> &mut Value {
    &mut value["extensions"]["makersbrain.editor:state"]
}

fn entry<'a>(value: &'a mut Value, id: &str) -> &'a mut Value {
    &mut state(value)["elements"][id]
}

fn canonical<'a>(value: &'a mut Value, id: &str) -> &'a mut Value {
    value["elements"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|element| element["id"] == id)
        .unwrap()
}

fn element<'a>(view: &'a EditorView, id: &str) -> &'a Element {
    view.elements
        .iter()
        .find(|element| element.id == id)
        .unwrap()
}

/// The notices as (code, element, field path).
fn notices(report: &Report) -> Vec<(NoticeCode, Option<usize>, String)> {
    report
        .notices
        .iter()
        .map(|notice| {
            let path = notice
                .message
                .strip_prefix("The editor state's ")
                .and_then(|rest| rest.split(' ').next())
                .unwrap_or(&notice.message)
                .to_owned();
            (notice.code, notice.element, path)
        })
        .collect()
}

fn invalid(element: Option<usize>, path: &str) -> (NoticeCode, Option<usize>, String) {
    (
        NoticeCode::EditorStateFieldInvalid,
        element,
        path.to_owned(),
    )
}

/// The field set by `bad` is ignored: the file reads exactly as with the
/// field removed by `absent`, and one notice names it.
fn assert_ignored(
    name: &str,
    bad: impl FnOnce(&mut Value),
    absent: impl FnOnce(&mut Value),
    element: Option<usize>,
    path: &str,
) {
    let (view, report) = read(name, bad);
    let (expected, clean) = read(name, absent);
    assert!(clean.is_empty(), "{name} {path}: {:?}", clean.notices);
    assert_eq!(view, expected, "{name} {path}");
    assert_eq!(notices(&report), [invalid(element, path)], "{name}");
    assert!(
        report.notices[0]
            .message
            .ends_with("is not valid; it is ignored, as the editor ignores it."),
        "{}",
        report.notices[0].message
    );
}

#[test]
fn a_state_that_is_not_an_object_reads_as_no_state() {
    let (without, report) = read("images", |value| {
        value["extensions"]
            .as_object_mut()
            .unwrap()
            .remove("makersbrain.editor:state");
    });
    assert!(report.is_empty());
    for bad in [json!("x"), json!(7), json!(null), json!(true), json!([1])] {
        let (view, report) = read("images", |value| *state(value) = bad.clone());
        assert_eq!(view, without, "{bad}");
        assert_eq!(notices(&report).len(), 1);
        assert_eq!(report.notices[0].code, NoticeCode::EditorStateIgnored);
    }
}

#[test]
fn an_empty_state_is_valid_and_leaves_the_render_extensions_in_place() {
    let (view, report) = read("images", |value| *state(value) = json!({}));
    assert!(report.is_empty());
    // Without an id the editor does not take the render extensions as its
    // own (sdk-document.ts:549-552): they stay, and printing merges them.
    let extensions = view.extensions.as_ref().unwrap();
    assert!(extensions.contains_key("makersbrain.render:dither"));
    assert!(extensions.contains_key("makersbrain.render:images"));
    assert!(element(&view, "contain").name == "image");
}

#[test]
fn header_fields_of_the_wrong_type_are_ignored() {
    for key in ["id", "createdAt", "modifiedAt"] {
        assert_ignored(
            "text",
            |value| state(value)[key] = json!(42),
            |value| {
                state(value).as_object_mut().unwrap().remove(key);
            },
            None,
            key,
        );
    }
    // An empty id is a string, so the editor takes it, and then refuses to
    // open the file (assertV4Document); the converter reads it, and E1-12
    // derives an id from the bytes.
    let (view, report) = read("text", |value| state(value)["id"] = json!(""));
    assert_eq!(view.id.as_deref(), Some(""));
    assert!(report.is_empty());
    // An empty id is falsy, so the editor does not take the render
    // extensions as its own (`metadata.id && metadata.elements`,
    // sdk-document.ts:549-552): they stay among the extensions.
    let render = ["makersbrain.render:dither", "makersbrain.render:images"];
    let has = |view: &EditorView, key: &str| {
        view.extensions
            .as_ref()
            .is_some_and(|extensions| extensions.contains_key(key))
    };
    let (view, _) = read("images", |value| state(value)["id"] = json!(""));
    assert!(render.iter().all(|key| has(&view, key)));
    let (view, _) = read("images", |_| {});
    assert!(!render.iter().any(|key| has(&view, key)));
}

#[test]
fn an_invalid_template_is_ignored_whole() {
    let edits: Vec<(&str, Value)> = vec![
        ("fields", json!("name")),
        ("fields", json!(["name", 3])),
        ("quantityField", json!("nope")),
        ("quantityField", json!(null)),
        ("records", json!({})),
        ("records", json!([{"name": 5}])),
        ("records", json!(["row"])),
        ("currentRecord", json!(1.5)),
        ("currentRecord", json!(9_007_199_254_740_992_u64)),
        ("currentRecord", json!("0")),
        ("derived", json!([{"name": "x"}])),
        ("derived", json!({})),
        ("fieldLabels", json!({"name": 3})),
        ("fieldLabels", json!([])),
    ];
    for (key, bad) in edits {
        assert_ignored(
            "template",
            |value| state(value)["template"][key] = bad.clone(),
            |value| {
                state(value).as_object_mut().unwrap().remove("template");
            },
            None,
            "template",
        );
    }
    // Without the editor's template, the file's fields make one.
    let (view, _) = read("template", |value| state(value)["template"] = json!(null));
    let template = view.template.unwrap();
    assert!(template.records.is_empty());
    assert_eq!(template.current_record, 0);
}

#[test]
fn invalid_continuous_settings_are_ignored_whole() {
    let edits: Vec<(&str, Value)> = vec![
        ("version", json!(2)),
        ("lengthMode", json!("bogus")),
        ("batchLengthMode", json!(1)),
        ("fixedLengthMm", json!(-1)),
        ("leadingMarginMm", json!("4")),
        ("preferredMinimumLengthMm", json!(0)),
        ("preferredMaximumLengthMm", json!(null)),
    ];
    for (key, bad) in edits {
        assert_ignored(
            "media-continuous-fixed",
            |value| state(value)["continuousSettings"][key] = bad.clone(),
            |value| {
                state(value)
                    .as_object_mut()
                    .unwrap()
                    .remove("continuousSettings");
            },
            None,
            "continuousSettings",
        );
    }
}

#[test]
fn media_layout_fields_are_read_one_by_one() {
    let edits: Vec<(&str, Value)> = vec![
        ("bleedMm", json!("3")),
        ("safeArea", json!({"x": 0, "y": 0, "width": 0, "height": 5})),
        ("safeArea", json!({"x": 0, "y": 0, "width": 5})),
        ("showCutLine", json!("yes")),
        ("registrationMarks", json!(1)),
        ("paperColor", json!("r".repeat(65))),
        ("paperColor", json!("")),
        // 33 characters outside the BMP are 66 UTF-16 code units.
        ("paperColor", json!("\u{1F600}".repeat(33))),
    ];
    for (key, bad) in edits {
        assert_ignored(
            "media-rectangle",
            |value| state(value)["mediaLayout"][key] = bad.clone(),
            |value| {
                state(value)["mediaLayout"]
                    .as_object_mut()
                    .unwrap()
                    .remove(key);
            },
            None,
            &format!("mediaLayout.{key}"),
        );
    }
    // 32 of them are 64 code units, which the editor accepts.
    let (view, report) = read("media-rectangle", |value| {
        state(value)["mediaLayout"]["paperColor"] = json!("\u{1F600}".repeat(32));
    });
    assert!(report.is_empty());
    assert_eq!(view.media.paper_color, Some("\u{1F600}".repeat(32)));
    // A negative bleed is clamped to 0.
    let (view, report) = read("media-rectangle", |value| {
        state(value)["mediaLayout"]["bleedMm"] = json!(-2)
    });
    assert_eq!(view.media.bleed_mm, Some(0.0));
    assert_eq!(notices(&report), [invalid(None, "mediaLayout.bleedMm")]);
    assert!(
        report.notices[0]
            .message
            .contains("out of range (0 or more)")
    );
    // A layout that is not an object, or has no valid field, is none.
    assert_ignored(
        "media-rectangle",
        |value| state(value)["mediaLayout"] = json!("x"),
        |value| {
            state(value).as_object_mut().unwrap().remove("mediaLayout");
        },
        None,
        "mediaLayout",
    );
    let (view, report) = read("media-rectangle", |value| {
        state(value)["mediaLayout"] = json!({})
    });
    assert!(report.is_empty());
    assert_eq!(view.media.safe_area, None);
}

#[test]
fn fonts_names_and_origins_drop_their_invalid_entries() {
    // A font the decoder refuses is no font: its resource is then an
    // ordinary resource, as the editor lists it.
    let (view, report) = read("text", |value| {
        state(value)["fonts"][0]["weight"] = json!("bold")
    });
    assert_eq!(notices(&report), [invalid(None, "fonts[0]")]);
    let (clean, _) = read("text", |value| {
        state(value)["fonts"].as_array_mut().unwrap().remove(0);
    });
    assert_eq!(view, clean);
    assert_ignored(
        "text",
        |value| state(value)["fonts"] = json!("x"),
        |value| {
            state(value).as_object_mut().unwrap().remove("fonts");
        },
        None,
        "fonts",
    );
    assert_ignored(
        "resources",
        |value| state(value)["fonts"][0]["origin"] = json!({"key": "k", "source": "Drive"}),
        |value| {
            state(value)["fonts"][0]
                .as_object_mut()
                .unwrap()
                .remove("origin");
        },
        None,
        "fonts[0].origin",
    );
    assert_ignored(
        "resources",
        |value| state(value)["resourceNames"]["res-browser"] = json!(5),
        |value| {
            state(value)["resourceNames"]
                .as_object_mut()
                .unwrap()
                .remove("res-browser");
        },
        None,
        "resourceNames[\"res-browser\"]",
    );
    assert_ignored(
        "resources",
        |value| {
            state(value)["resourceOrigins"]["res-browser"] = json!({"key": "", "source": "drive"})
        },
        |value| {
            state(value)["resourceOrigins"]
                .as_object_mut()
                .unwrap()
                .remove("res-browser");
        },
        None,
        "resourceOrigins[\"res-browser\"]",
    );
    // The editor reads an entry only for a resource of the file: one for
    // another id is decoded and never used, and not reported.
    let (_, report) = read("resources", |value| {
        state(value)["resourceNames"]["no-such-resource"] = json!(5);
        state(value)["resourceOrigins"]["no-such-resource"] = json!({"key": "", "source": "drive"});
    });
    assert!(report.is_empty(), "{:?}", report.notices);
    for (key, bad) in [
        ("resourceNames", json!([1])),
        ("resourceOrigins", json!("x")),
    ] {
        assert_ignored(
            "resources",
            |value| state(value)[key] = bad.clone(),
            |value| {
                state(value).as_object_mut().unwrap().remove(key);
            },
            None,
            key,
        );
    }
}

#[test]
fn element_entries_that_are_not_objects_are_ignored() {
    assert_ignored(
        "images",
        |value| state(value)["elements"] = json!("x"),
        |value| {
            state(value).as_object_mut().unwrap().remove("elements");
        },
        None,
        "elements",
    );
    assert_ignored(
        "images",
        |value| *entry(value, "cover") = json!(3),
        |value| {
            state(value)["elements"]
                .as_object_mut()
                .unwrap()
                .remove("cover");
        },
        Some(1),
        "elements[\"cover\"]",
    );
    // An entry no element has is never read, by the editor or here.
    let (_, report) = read("images", |value| {
        *entry(value, "nobody") = json!({"opacity": "x"})
    });
    assert!(report.is_empty());
}

#[test]
fn element_fields_of_the_wrong_type_are_ignored_one_by_one() {
    let edits: Vec<(&str, Value)> = vec![
        ("name", json!(5)),
        ("visible", json!("no")),
        ("locked", json!(1)),
        ("fontFamily", json!(5)),
        ("fontWeight", json!("700")),
        ("letterSpacing", json!(null)),
        ("lineHeight", json!(0)),
        ("lineHeight", json!(-1)),
        ("textPathId", json!(5)),
        ("textPathOffset", json!("5")),
        ("runs", json!("x")),
        ("opacity", json!("0.5")),
        ("constraints", json!("x")),
    ];
    for (key, bad) in edits {
        assert_ignored(
            "text",
            |value| entry(value, "on-path")[key] = bad.clone(),
            |value| {
                entry(value, "on-path").as_object_mut().unwrap().remove(key);
            },
            Some(9),
            &format!("elements[\"on-path\"].{key}"),
        );
    }
    let image: Vec<(&str, Value)> = vec![
        ("fit", json!("zoom")),
        ("fit", json!(null)),
        ("fitToBox", json!("yes")),
        ("dither", json!({"algorithm": "auto", "threshold": 300})),
        ("dither", json!({"algorithm": "foo", "threshold": 1})),
        ("dither", json!({"algorithm": "bayer", "threshold": 128.5})),
        ("invert", json!("yes")),
    ];
    for (key, bad) in image {
        assert_ignored(
            "images",
            |value| entry(value, "cover")[key] = bad.clone(),
            |value| {
                entry(value, "cover").as_object_mut().unwrap().remove(key);
            },
            Some(1),
            &format!("elements[\"cover\"].{key}"),
        );
    }
    // A missing name is the id, as the editor reads it.
    let (view, _) = read("text", |value| entry(value, "on-path")["name"] = json!(5));
    assert_eq!(element(&view, "on-path").name, "on-path");
}

#[test]
fn values_out_of_range_are_clamped() {
    let cases: Vec<(&str, Value, f64, &str)> = vec![
        ("opacity", json!(2), 1.0, "0 to 1"),
        ("opacity", json!(-1), 0.0, "0 to 1"),
        ("textPathOffset", json!(150), 100.0, "0 to 100"),
        ("textPathOffset", json!(-3), 0.0, "0 to 100"),
    ];
    for (key, bad, read_as, range) in cases {
        let (view, report) = read("text", |value| entry(value, "on-path")[key] = bad.clone());
        let on_path = element(&view, "on-path");
        let ElementKind::Text(text) = &on_path.kind else {
            panic!()
        };
        let value = if key == "opacity" {
            on_path.opacity
        } else {
            text.text_path_offset
        };
        assert_eq!(value, Some(read_as), "{key} {bad}");
        assert_eq!(
            notices(&report),
            [invalid(Some(9), &format!("elements[\"on-path\"].{key}"))]
        );
        assert!(
            report.notices[0]
                .message
                .contains(&format!("out of range ({range})"))
        );
    }
}

#[test]
fn an_image_fit_is_read_through_string_as_the_editor_does() {
    // String(["cover"]) is "cover", and the editor keeps String(fit).
    let (view, report) = read("images", |value| {
        entry(value, "stretch")["fit"] = json!(["cover"])
    });
    assert!(report.is_empty());
    let ElementKind::Image(image) = &element(&view, "stretch").kind else {
        panic!()
    };
    assert_eq!(image.fit, ImageFit::Cover);
}

#[test]
fn constraints_drop_their_invalid_entries() {
    let (view, report) = read("text", |value| {
        entry(value, "on-path")["constraints"] = json!([
            {"kind": "bogus"},
            {"kind": "zone", "value": {}},
            {"kind": "min-size", "value": 3},
            7
        ]);
    });
    assert_eq!(
        notices(&report),
        [
            invalid(Some(9), "elements[\"on-path\"].constraints[0]"),
            invalid(Some(9), "elements[\"on-path\"].constraints[1].value"),
            invalid(Some(9), "elements[\"on-path\"].constraints[3]"),
        ]
    );
    let constraints = serde_json::to_value(&element(&view, "on-path").constraints).unwrap();
    assert_eq!(
        constraints,
        json!([{"kind": "zone"}, {"kind": "min-size", "value": 3}])
    );
}

#[test]
fn one_invalid_run_drops_the_saved_runs_and_the_files_runs_are_read() {
    let (view, report) = read("text", |value| {
        entry(value, "runs")["runs"][0] = json!({"fontSize": 3})
    });
    assert_eq!(
        notices(&report),
        [invalid(Some(6), "elements[\"runs\"].runs[0]")]
    );
    let (clean, _) = read("text", |value| {
        entry(value, "runs").as_object_mut().unwrap().remove("runs");
    });
    assert_eq!(view, clean);

    // Saved runs win only while they print as the file's runs, compared as
    // JSON.stringify compares them, key order included.
    let first_colour = |view: &EditorView| {
        let ElementKind::Text(text) = &element(view, "runs").kind else {
            panic!()
        };
        text.runs.as_ref().unwrap()[0].color.clone()
    };
    let saved = (
        "\"fontSize\": 6,\n              \"color\": \"#333333\"",
        "\"fontSize\": 6,\n              \"color\": \"rgb(51, 51, 51)\"",
    );
    let view = read_text("text", &[saved]);
    assert_eq!(first_colour(&view).as_deref(), Some("rgb(51, 51, 51)"));
    // The editor writes text, fontSize, color; the same run with its keys
    // in another order no longer prints as saved.
    let reordered = (
        "\"text\": \"AA\",\n          \"fontSize\": 6000,\n          \"color\": \"#333333\"",
        "\"color\": \"#333333\",\n          \"text\": \"AA\",\n          \"fontSize\": 6000",
    );
    let view = read_text("text", &[saved, reordered]);
    assert_eq!(first_colour(&view).as_deref(), Some("#333333"));

    // A bad field drops that field only.
    let (view, report) = read("text", |value| {
        entry(value, "runs")["runs"][0]["fontSize"] = json!(-1)
    });
    assert_eq!(
        notices(&report),
        [invalid(Some(6), "elements[\"runs\"].runs[0].fontSize")]
    );
    let (clean, _) = read("text", |value| {
        entry(value, "runs")["runs"][0]
            .as_object_mut()
            .unwrap()
            .remove("fontSize");
    });
    assert_eq!(view, clean);
    // An empty array is no runs, and not reported.
    let (_, report) = read("text", |value| entry(value, "on-path")["runs"] = json!([]));
    assert!(report.is_empty());
}

/// A valid gradient and pattern on `fill-1` of `colours`, a rectangle the
/// file draws natively, so the editor reads them from the editor state.
/// (A shape restored from its `fallback` takes the fallback's own.)
fn painted(value: &mut Value) {
    entry(value, "fill-1")["fillGradient"] = json!({
        "type": "linear",
        "angle": 45,
        "stops": [{"offset": 0, "color": "#000000"}, {"offset": 1, "color": "#ffffff", "opacity": 0.5}]
    });
    entry(value, "fill-1")["fillPattern"] =
        json!({"type": "dots", "foreground": "#000", "background": "#fff", "scale": 2});
}

#[test]
fn gradients_patterns_and_paint_are_checked_as_the_editor_checks_them() {
    let (_, report) = read("colours", painted);
    assert!(report.is_empty());
    // A stop the decoder refuses is dropped; a gradient left with one stop
    // goes.
    let (view, report) = read("colours", |value| {
        painted(value);
        entry(value, "fill-1")["fillGradient"]["stops"][0] = json!({"offset": "x", "color": "red"});
    });
    assert_eq!(
        notices(&report),
        [
            invalid(Some(0), "elements[\"fill-1\"].fillGradient.stops[0]"),
            invalid(Some(0), "elements[\"fill-1\"].fillGradient"),
        ]
    );
    assert!(
        report.notices[1]
            .message
            .contains("fewer than two valid stops")
    );
    let (clean, _) = read("colours", |value| {
        painted(value);
        entry(value, "fill-1")
            .as_object_mut()
            .unwrap()
            .remove("fillGradient");
    });
    assert_eq!(view, clean);
    for (key, bad) in [("type", json!("conic")), ("stops", json!({}))] {
        assert_ignored(
            "colours",
            |value| {
                painted(value);
                entry(value, "fill-1")["fillGradient"][key] = bad.clone();
            },
            |value| {
                painted(value);
                entry(value, "fill-1")
                    .as_object_mut()
                    .unwrap()
                    .remove("fillGradient");
            },
            Some(0),
            "elements[\"fill-1\"].fillGradient",
        );
    }
    let (view, report) = read("colours", |value| {
        painted(value);
        entry(value, "fill-1")["fillGradient"]["stops"][0]["offset"] = json!(1.5);
        entry(value, "fill-1")["fillGradient"]["stops"][1]["opacity"] = json!("x");
        entry(value, "fill-1")["fillGradient"]["angle"] = json!("x");
    });
    assert_eq!(
        notices(&report),
        [
            invalid(Some(0), "elements[\"fill-1\"].fillGradient.stops[0].offset"),
            invalid(
                Some(0),
                "elements[\"fill-1\"].fillGradient.stops[1].opacity"
            ),
            invalid(Some(0), "elements[\"fill-1\"].fillGradient.angle"),
        ]
    );
    let ElementKind::Rectangle(shape) = &element(&view, "fill-1").kind else {
        panic!()
    };
    let gradient = shape.fill_gradient.as_ref().unwrap();
    assert_eq!(
        (
            gradient.stops[0].offset,
            gradient.stops[1].opacity,
            gradient.angle
        ),
        (1.0, None, 0.0)
    );

    let (view, report) = read("colours", |value| {
        painted(value);
        entry(value, "fill-1")["fillPattern"]["scale"] = json!(50);
    });
    assert_eq!(
        notices(&report),
        [invalid(Some(0), "elements[\"fill-1\"].fillPattern.scale")]
    );
    let ElementKind::Rectangle(shape) = &element(&view, "fill-1").kind else {
        panic!()
    };
    assert_eq!(shape.fill_pattern.as_ref().unwrap().scale, 20.0);
    assert_ignored(
        "colours",
        |value| {
            painted(value);
            entry(value, "fill-1")["fillPattern"]["type"] = json!("waves");
        },
        |value| {
            painted(value);
            entry(value, "fill-1")
                .as_object_mut()
                .unwrap()
                .remove("fillPattern");
        },
        Some(0),
        "elements[\"fill-1\"].fillPattern",
    );

    for (key, bad) in [
        ("strokeDash", json!("wavy")),
        ("cornerRadius", json!(-1)),
        ("fillColor", json!("r".repeat(65))),
    ] {
        assert_ignored(
            "colours",
            |value| entry(value, "fill-1")["paint"][key] = bad.clone(),
            |value| {
                entry(value, "fill-1")["paint"]
                    .as_object_mut()
                    .unwrap()
                    .remove(key);
            },
            Some(0),
            &format!("elements[\"fill-1\"].paint.{key}"),
        );
    }
    assert_ignored(
        "colours",
        |value| entry(value, "fill-1")["paint"] = json!("x"),
        |value| {
            entry(value, "fill-1")
                .as_object_mut()
                .unwrap()
                .remove("paint");
        },
        Some(0),
        "elements[\"fill-1\"].paint",
    );
}

#[test]
fn an_invalid_fallback_leaves_the_svg_drawing() {
    let edits: Vec<Edit> = vec![
        Box::new(|value| entry(value, "star")["fallback"] = json!("x")),
        Box::new(|value| entry(value, "star")["fallback"]["type"] = json!("hexagon")),
        Box::new(|value| {
            entry(value, "star")["fallback"]
                .as_object_mut()
                .unwrap()
                .remove("name");
        }),
        Box::new(|value| entry(value, "star")["fallback"]["transform"] = json!(null)),
    ];
    for edit in edits {
        let (view, report) = read("shapes-drawn", edit);
        assert_eq!(
            notices(&report),
            [invalid(Some(11), "elements[\"star\"].fallback")]
        );
        assert!(
            report.notices[0]
                .message
                .ends_with("so the element stays the SVG drawing the file prints.")
        );
        let ElementKind::Svg(svg) = &element(&view, "star").kind else {
            panic!()
        };
        // The drawing's resource stays, as the element uses it.
        assert!(
            view.resources
                .iter()
                .any(|resource| resource.id == svg.resource_id)
        );
    }
    // The editor's own check reads the type with String(); only the port
    // asks for a string, and says so on an SVG element.
    let (view, report) = read("shapes-drawn", |value| {
        entry(value, "star")["fallback"]["type"] = json!(["star"]);
    });
    assert_eq!(
        notices(&report),
        [invalid(Some(11), "elements[\"star\"].fallback")]
    );
    assert!(matches!(element(&view, "star").kind, ElementKind::Svg(_)));

    // On an element that is not an SVG drawing the editor decodes the
    // fallback and never uses it: one it refuses is reported as ignored,
    // and nothing only the port's stricter check refuses is reported.
    let shape = || json!({"type": "polygon", "id": "fill-1", "name": "p", "transform": {}, "strokeWidth": 1, "filled": true});
    let (_, report) = read("colours", |value| {
        entry(value, "fill-1")["fallback"] = shape();
        entry(value, "fill-1")["fallback"]["type"] = json!("hexagon");
    });
    assert_eq!(
        notices(&report),
        [invalid(Some(0), "elements[\"fill-1\"].fallback")]
    );
    assert!(
        report.notices[0]
            .message
            .ends_with("is not valid; it is ignored, as the editor ignores it."),
        "{}",
        report.notices[0].message
    );
    let edits: [fn(&mut Value); 3] = [
        |fallback| {
            fallback.as_object_mut().unwrap().remove("strokeWidth");
        },
        |fallback| fallback["sides"] = json!("five"),
        |fallback| fallback["type"] = json!(["polygon"]),
    ];
    for edit in edits {
        let (_, report) = read("colours", |value| {
            entry(value, "fill-1")["fallback"] = shape();
            edit(&mut entry(value, "fill-1")["fallback"]);
        });
        assert!(report.is_empty(), "{:?}", report.notices);
    }

    // A fallback on an element the file draws natively is not used.
    let (view, report) = read("colours", |value| {
        entry(value, "fill-1")["fallback"] = json!({"type": "polygon", "id": "fill-1", "name": "p", "transform": {}, "strokeWidth": 1, "filled": true});
    });
    assert!(report.is_empty());
    assert!(matches!(
        element(&view, "fill-1").kind,
        ElementKind::Rectangle(_)
    ));
    // The fallback's opacity and group survive where the file has none
    // ({ ...fallback, ...base }).
    let (view, _) = read("shapes-drawn", |value| {
        entry(value, "star")["fallback"]["opacity"] = json!(0.25);
        entry(value, "star")["fallback"]["groupId"] = json!("g");
    });
    let star = element(&view, "star");
    assert_eq!(
        (star.opacity, star.group_id.as_deref()),
        (Some(0.25), Some("g"))
    );
}

#[test]
fn the_files_value_wins_when_another_program_changed_it() {
    // lossless (sdk-document.ts:392-397).
    let (view, _) = read("shapes-drawn", |value| {
        canonical(value, "grid")["opacityPermille"] = json!(300)
    });
    assert_eq!(element(&view, "grid").opacity, Some(0.3));
    let (view, _) = read("text", |value| {
        canonical(value, "middle-center")["lineHeightPermille"] = json!(1000)
    });
    let ElementKind::Text(text) = &element(&view, "middle-center").kind else {
        panic!()
    };
    assert_eq!(text.line_height, Some(1.0));
    let (view, _) = read("text", |value| {
        canonical(value, "auto-height")["letterSpacing"] = json!(900)
    });
    let ElementKind::Text(text) = &element(&view, "auto-height").kind else {
        panic!()
    };
    assert_eq!(text.letter_spacing, Some(0.9));
    let (view, _) = read("colours", |value| {
        canonical(value, "fill-1")["fillColor"] = json!("#00FF00")
    });
    let ElementKind::Rectangle(shape) = &element(&view, "fill-1").kind else {
        panic!()
    };
    assert_eq!(shape.fill_color.as_deref(), Some("#00ff00"));
    let (view, _) = read("colours", |value| {
        canonical(value, "stroke-line")["strokeColor"] = json!("#00ff00")
    });
    let ElementKind::Line(shape) = &element(&view, "stroke-line").kind else {
        panic!()
    };
    assert_eq!(shape.stroke_color.as_deref(), Some("#00ff00"));
    // A field of null, which mb-printer-core reads as no value, is still a
    // field the file has: the editor decodes it to nothing, so the saved
    // value goes (lossless: null is not undefined).
    let (view, _) = read("common", |_| {});
    assert_eq!(element(&view, "text-zone").opacity, Some(0.7));
    let (view, _) = read("common", |value| {
        canonical(value, "text-zone")["opacityPermille"] = json!(null);
    });
    assert_eq!(element(&view, "text-zone").opacity, None);
    // On an SVG element restored from its fallback, the fallback's own
    // opacity then shows through ({ ...fallback, ...base }).
    let (view, _) = read("shapes-drawn", |value| {
        canonical(value, "grid")["opacityPermille"] = json!(null);
    });
    assert_eq!(element(&view, "grid").opacity, Some(0.7));
    let text_of = |view: &EditorView, id: &str| {
        let ElementKind::Text(text) = &element(view, id).kind else {
            panic!()
        };
        (text.letter_spacing, text.line_height)
    };
    let (view, _) = read("text", |_| {});
    assert!(text_of(&view, "auto-height").0.is_some());
    assert!(text_of(&view, "middle-center").1.is_some());
    let (view, _) = read("text", |value| {
        canonical(value, "auto-height")["letterSpacing"] = json!(null);
        canonical(value, "middle-center")["lineHeightPermille"] = json!(null);
    });
    assert_eq!(text_of(&view, "auto-height").0, None);
    assert_eq!(text_of(&view, "middle-center").1, None);
    // A colour of null is decoded to nothing too, and then the saved paint,
    // spread first, keeps its colour.
    let fill = |view: &EditorView| {
        let ElementKind::Rectangle(shape) = &element(view, "fill-1").kind else {
            panic!()
        };
        shape.fill_color.clone()
    };
    let (saved, _) = read("colours", |_| {});
    let (view, _) = read("colours", |value| {
        canonical(value, "fill-1")["fillColor"] = json!(null);
    });
    assert!(fill(&saved).is_some());
    assert_eq!(fill(&view), fill(&saved));

    // Runs that no longer print as saved are the file's; while they do,
    // the saved runs win.
    let runs_of = |view: &EditorView| {
        let ElementKind::Text(text) = &element(view, "runs").kind else {
            panic!()
        };
        text.runs.clone().unwrap()
    };
    let saved: Vec<TextRun> = runs_of(&read_text("text", &[]));
    assert_eq!(saved[0].font_size, Some(6.0));
    let changed = runs_of(&read_text(
        "text",
        &[("\"fontSize\": 6000,", "\"fontSize\": 9999,")],
    ));
    assert_eq!(changed[0].font_size, Some(9.999));
    // And the saved values win while they still print the same.
    let (view, _) = read("colours", |_| {});
    let ElementKind::Rectangle(shape) = &element(&view, "fill-1").kind else {
        panic!()
    };
    assert!(shape.fill_color.is_some());
}

#[test]
fn the_render_extensions_feed_images_and_the_print_dither() {
    // An image without its own invert takes makersbrain.render:images'.
    let (view, _) = read("images", |value| {
        entry(value, "cover")
            .as_object_mut()
            .unwrap()
            .remove("invert");
        value["extensions"]["makersbrain.render:images"] = json!({"cover": {"invert": true}});
    });
    let ElementKind::Image(image) = &element(&view, "cover").kind else {
        panic!()
    };
    assert!(image.invert);

    // Without an id the render dither stays an extension, and printing
    // merges the preferred image dither into it.
    let (view, report) = read("elements", |value| {
        state(value).as_object_mut().unwrap().remove("id");
    });
    assert!(report.is_empty());
    assert!(
        view.extensions
            .as_ref()
            .unwrap()
            .contains_key("makersbrain.render:dither")
    );
    assert_eq!(
        view.print_dither,
        Dither {
            algorithm: DitherAlgorithm::Threshold,
            threshold: 160
        }
    );

    // mergeDither keeps whatever the file holds when no image has a
    // dither; the SDK then reads an unknown algorithm or a threshold
    // outside 0 to 255 as 128.
    let cases = [
        (
            json!({"algorithm": "threshold", "threshold": 999, "extra": 1}),
            DitherAlgorithm::Threshold,
            128,
        ),
        (
            json!({"algorithm": "bayer", "threshold": 12}),
            DitherAlgorithm::Bayer,
            12,
        ),
        (
            json!({"algorithm": "nope"}),
            DitherAlgorithm::Threshold,
            128,
        ),
        (json!("x"), DitherAlgorithm::Threshold, 128),
        // null is nullish: the editor's default.
        (json!(null), DitherAlgorithm::Auto, 128),
    ];
    for (extension, algorithm, threshold) in cases {
        let (view, _) = read("sdk-v5-text", |value| {
            value["extensions"]["makersbrain.render:dither"] = extension.clone();
        });
        assert_eq!(
            view.print_dither,
            Dither {
                algorithm,
                threshold
            },
            "{extension}"
        );
        let expected = if extension.is_null() {
            json!({"algorithm": "auto", "threshold": 128})
        } else {
            extension.clone()
        };
        assert_eq!(view.print_dither_extension.to_value(), expected);
        assert!(matches!(
            view.print_dither_extension,
            Json::Object(_) | Json::String(_)
        ));
    }
}

#[test]
fn where_the_port_keeps_less_than_the_editor() {
    // A key no editor type has is not kept (the editor carries it unread).
    let (view, report) = read("template", |value| {
        state(value)["template"]["colour"] = json!("red")
    });
    let (clean, _) = read("template", |_| {});
    assert_eq!(view, clean);
    assert!(report.is_empty());
    // A fallback field of the wrong type is dropped with a notice.
    let (view, report) = read("shapes-drawn", |value| {
        entry(value, "star")["fallback"]["sides"] = json!("five")
    });
    assert_eq!(
        notices(&report),
        [invalid(Some(11), "elements[\"star\"].fallback.sides")]
    );
    let ElementKind::Star(star) = &element(&view, "star").kind else {
        panic!()
    };
    assert_eq!(star.sides, None);
    // A fallback without a stroke width is not used.
    let (view, report) = read("shapes-drawn", |value| {
        entry(value, "star")["fallback"]
            .as_object_mut()
            .unwrap()
            .remove("strokeWidth");
    });
    assert_eq!(
        notices(&report),
        [invalid(Some(11), "elements[\"star\"].fallback")]
    );
    assert!(matches!(element(&view, "star").kind, ElementKind::Svg(_)));
    // A length mode that only String() makes valid is refused.
    let (view, report) = read("media-continuous-fixed", |value| {
        state(value)["continuousSettings"]["lengthMode"] = json!(["fixed"]);
    });
    assert_eq!(notices(&report), [invalid(None, "continuousSettings")]);
    assert_eq!(view.media.continuous_settings, None);
}
