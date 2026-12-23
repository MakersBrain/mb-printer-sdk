// SPDX-License-Identifier: AGPL-3.0-or-later
//! Story E1-17: rows O1 to O6 and D1 to D4 of Appendix C, the thermal output
//! profile and the data.
//!
//! Each row has an assertion on a corpus file, and on an edited corpus file
//! where the corpus does not have the case (a DPI v6 cannot hold, continuous
//! media without settings, values v6 refuses, a preview record out of
//! range). Every output also passes `support::assert_valid`:
//! the profile and the data pass the schema and the rules.

mod support;

#[path = "../../../crates/mb-studio-render/tests/support/catalogue.rs"]
mod catalogue;

use convert_v5::editor_view::{Dither, DitherAlgorithm};
use convert_v5::{Conversion, NoticeCode, Options, Refusal, convert};
use serde_json::{Value, json};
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

/// The converted document as its canonical bytes read back.
fn output(input: &[u8]) -> Value {
    serde_json::from_slice(&converted(input).document_json()).unwrap()
}

/// The notices of the data rows (D1), as (page, element, code, message).
fn data_notices(conversion: &Conversion) -> Vec<(Option<usize>, Option<usize>, NoticeCode, &str)> {
    conversion
        .report
        .notices
        .iter()
        .filter(|notice| {
            matches!(
                notice.code,
                NoticeCode::DataLabelCut | NoticeCode::DataLabelDropped
            )
        })
        .map(|notice| {
            (
                notice.page,
                notice.element,
                notice.code,
                notice.message.as_str(),
            )
        })
        .collect()
}

/// The one profile of a converted document.
fn profile(document: &Value) -> &Value {
    let outputs = document["outputs"].as_array().unwrap();
    assert_eq!(outputs.len(), 1);
    &outputs[0]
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

/// The refusal's message, for a file `convert` must refuse.
fn refused(input: &[u8]) -> String {
    match convert(input, &options()) {
        Err(Refusal::NotRepresentable(message)) => message,
        other => panic!("expected NotRepresentable, got {other:?}"),
    }
}

// O1, O2 and O6: one thermal profile, mono, with the file's DPI and no
// printer; no defaultOutput.

#[test]
fn every_file_has_one_thermal_mono_profile_with_its_dpi_and_no_printer() {
    for name in corpus() {
        let input = corpus_file(&name);
        let v5: Value = serde_json::from_slice(&input).unwrap();
        let conversion = converted(&input);
        let document: Value = serde_json::from_slice(&conversion.document_json()).unwrap();
        let profile = profile(&document);
        assert_eq!(profile["id"], json!("thermal"), "{name}");
        assert_eq!(profile["kind"], json!("thermal"), "{name}");
        assert_eq!(profile["colour"]["space"], json!("mono"), "{name}");
        assert_eq!(profile["dpi"], v5["media"]["dpi"], "{name}");
        // O6: the file holds no printer model or density.
        assert_eq!(profile.get("printer"), None, "{name}");
        assert_eq!(profile.get("pages"), None, "{name}");
        assert_eq!(document.get("defaultOutput"), None, "{name}");
        // And so the catalogue has nothing to check (E1-08).
        assert_eq!(
            catalogue::unknown_catalogue_ids(&conversion.document),
            Vec::<String>::new(),
            "{name}"
        );
    }
}

// O6 and S11: v5 has no density, neither in the file (the v5 schema has no
// such field and a closed root) nor in the editor state, which the editor
// decodes field by field. A density another program left in the editor
// state, even one above the 8 that v6 allows, changes nothing.
#[test]
fn a_density_in_the_editor_state_is_not_read() {
    let plain = converted(&corpus_file("template"));
    let input = edited("template", |value| {
        state(value)["density"] = json!(12);
        state(value)["printer"] = json!({"model": "m110", "density": 15});
    });
    let conversion = converted(&input);
    assert_eq!(profile(&output(&input)).get("printer"), None);
    assert_eq!(conversion.document_json(), plain.document_json());
    assert_eq!(conversion.report, plain.report);
}

#[test]
fn the_dpi_is_the_files_own_and_one_v6_cannot_hold_is_refused() {
    let input = edited("text", |value| value["media"]["dpi"] = json!(300));
    let document = output(&input);
    assert_eq!(profile(&document)["dpi"], json!(300));
    assert_eq!(
        profile(&document)["name"],
        json!("Thermal 80 × 50 mm, 300 dpi")
    );
    for dpi in [71, 2401] {
        let input = edited("text", |value| value["media"]["dpi"] = json!(dpi));
        assert_eq!(
            refused(&input),
            format!("the DPI is {dpi}, outside the v6 range 72 to 2400")
        );
    }
    for dpi in [72, 2400] {
        let input = edited("text", |value| value["media"]["dpi"] = json!(dpi));
        assert_eq!(profile(&output(&input))["dpi"], json!(dpi));
    }
}

// The name.

#[test]
fn the_name_gives_the_size_in_millimetres_and_the_dpi() {
    let names: Vec<(String, Value)> = corpus()
        .into_iter()
        .map(|name| {
            let document = output(&corpus_file(&name));
            let profile_name = profile(&document)["name"].clone();
            (name, profile_name)
        })
        .collect();
    let name = |file: &str| &names.iter().find(|(name, _)| name == file).unwrap().1;
    assert_eq!(name("product-label"), &json!("Thermal 30 × 20 mm, 203 dpi"));
    assert_eq!(name("media-round"), &json!("Thermal 40 × 40 mm, 203 dpi"));
    // A size that is not whole millimetres is written as JavaScript's
    // String(number) writes it.
    assert_eq!(
        name("sdk-v5-text"),
        &json!("Thermal 63.5 × 33.9 mm, 203 dpi")
    );
    let input = edited("text", |value| {
        value["media"]["width"] = json!(63_250);
        value["media"]["height"] = json!(1);
        value["media"]["printableBounds"] = json!({"x": 0, "y": 0, "width": 63_250, "height": 1});
        value["elements"] = json!([]);
    });
    assert_eq!(
        profile(&output(&input))["name"],
        json!("Thermal 63.25 × 0.001 mm, 203 dpi")
    );
}

// O2: printable bounds when they differ from the page.

#[test]
fn printable_bounds_are_written_only_when_they_differ_from_the_page() {
    for name in corpus() {
        let document = output(&corpus_file(&name));
        let printable = &profile(&document)["media"]["printableBounds"];
        if name == "media-rectangle" {
            assert_eq!(
                printable,
                &json!({"x": 2000, "y": 1000, "width": 56_000, "height": 38_000})
            );
        } else {
            assert_eq!(printable, &Value::Null, "{name}");
        }
    }
    // Any one difference is enough.
    for (key, value) in [("x", 1), ("y", 1), ("width", 79_999), ("height", 49_999)] {
        let input = edited("text", |file| {
            file["media"]["printableBounds"] =
                json!({"x": 0, "y": 0, "width": 80_000, "height": 50_000});
            file["media"]["printableBounds"][key] = json!(value);
            if key == "x" {
                file["media"]["printableBounds"]["width"] = json!(79_999);
            }
            if key == "y" {
                file["media"]["printableBounds"]["height"] = json!(49_999);
            }
        });
        let document = output(&input);
        assert_eq!(
            profile(&document)["media"]["printableBounds"][key],
            json!(value),
            "{key}"
        );
    }
}

// O3: continuous media.

#[test]
fn continuous_media_get_their_settings_in_micrometres() {
    let document = output(&corpus_file("media-continuous-fit"));
    assert_eq!(
        profile(&document)["media"],
        json!({"continuous": {
            "lengthMode": "fit-content",
            "fixedLength": 60_000,
            "leadingMargin": 1000,
            "trailingMargin": 2000,
            "batchLength": "uniform-longest"
        }})
    );
    let document = output(&corpus_file("media-continuous-fixed"));
    assert_eq!(
        profile(&document)["media"],
        json!({"continuous": {
            "lengthMode": "fixed",
            "fixedLength": 40_000,
            "leadingMargin": 2000,
            "trailingMargin": 3000,
            "minLength": 20_000,
            "maxLength": 100_000,
            "batchLength": "per-record"
        }})
    );
    // M2: the page itself is a rectangle.
    assert_eq!(document["pages"][0].get("trim"), None);
    for name in corpus() {
        if !name.starts_with("media-continuous") {
            let document = output(&corpus_file(&name));
            assert_eq!(
                profile(&document)["media"]["continuous"],
                Value::Null,
                "{name}"
            );
        }
    }
}

#[test]
fn continuous_media_without_settings_get_the_editors_defaults() {
    let input = edited("media-continuous-fixed", |value| {
        state(value)
            .as_object_mut()
            .unwrap()
            .remove("continuousSettings");
    });
    let document = output(&input);
    assert_eq!(
        profile(&document)["media"]["continuous"],
        json!({
            "lengthMode": "fixed",
            "fixedLength": 40_000,
            "leadingMargin": 2000,
            "trailingMargin": 2000,
            "batchLength": "per-record"
        })
    );
}

#[test]
fn continuous_settings_of_media_that_are_not_continuous_are_not_written() {
    let input = edited("media-continuous-fixed", |value| {
        value["media"]["continuous"] = json!(false);
    });
    let document = output(&input);
    assert_eq!(profile(&document).get("media"), None);
}

#[test]
fn continuous_lengths_are_rounded_half_away_from_zero() {
    let input = edited("media-continuous-fixed", |value| {
        let settings = &mut state(value)["continuousSettings"];
        settings["fixedLengthMm"] = json!(40.0005);
        settings["leadingMarginMm"] = json!(0.0004);
        settings["trailingMarginMm"] = json!(0);
        settings["preferredMinimumLengthMm"] = json!(0.0001);
        settings["preferredMaximumLengthMm"] = json!(99.9995);
    });
    let document = output(&input);
    assert_eq!(
        profile(&document)["media"]["continuous"],
        json!({
            "lengthMode": "fixed",
            "fixedLength": 40_001,
            "leadingMargin": 0,
            "trailingMargin": 0,
            // A positive length under half a micrometre is 1, as a page size.
            "minLength": 1,
            "maxLength": 100_000,
            "batchLength": "per-record"
        })
    );
}

#[test]
fn a_zero_fixed_length_is_left_out_in_fit_content_and_refused_in_fixed_mode() {
    let input = edited("media-continuous-fit", |value| {
        state(value)["continuousSettings"]["fixedLengthMm"] = json!(0);
    });
    let document = output(&input);
    assert_eq!(
        profile(&document)["media"]["continuous"].get("fixedLength"),
        None
    );
    let input = edited("media-continuous-fixed", |value| {
        state(value)["continuousSettings"]["fixedLengthMm"] = json!(0);
    });
    assert_eq!(
        refused(&input),
        "the continuous fixed length is 0 in fixed mode, which v6 cannot hold and the editor \
         refuses to print"
    );
}

#[test]
fn continuous_settings_v6_cannot_hold_are_refused() {
    let input = edited("media-continuous-fixed", |value| {
        state(value)["continuousSettings"]["preferredMinimumLengthMm"] = json!(101);
    });
    assert_eq!(
        refused(&input),
        "the continuous preferred minimum length (101000 micrometres) is above the maximum \
         (100000), which v6 cannot hold and the editor refuses to print"
    );
    let input = edited("media-continuous-fixed", |value| {
        state(value)["continuousSettings"]["leadingMarginMm"] = json!(100_001);
    });
    assert_eq!(
        refused(&input),
        "the continuous leading margin is 100001000 micrometres, outside the v6 range 0 to \
         100000000"
    );
}

// O4: the raster is the editor's print dither.

/// The dither as the thermal records name it.
fn record_name(raster: &Value) -> String {
    match raster["dither"].as_str().unwrap() {
        "auto" => "Auto".to_owned(),
        "threshold" => format!("Threshold({})", raster["threshold"]),
        "bayer" => "Bayer4".to_owned(),
        "floyd-steinberg" => "FloydSteinberg".to_owned(),
        "atkinson" => "Atkinson".to_owned(),
        other => panic!("{other}"),
    }
}

#[test]
fn the_raster_is_the_dither_the_editor_prints_with() {
    for name in corpus() {
        let input = corpus_file(&name);
        let document = output(&input);
        let raster = &profile(&document)["raster"];
        let (view, _) = convert_v5::editor_view(&input).unwrap();
        assert_eq!(
            raster,
            &json!({
                "dither": view.print_dither.algorithm,
                "threshold": view.print_dither.threshold
            }),
            "{name}"
        );
        let record: Value = serde_json::from_slice(
            &std::fs::read(fixtures("expected").join(format!("{name}.thermal.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(
            json!(record_name(raster)),
            record["editor"]["dither"],
            "{name}"
        );
    }
    // A threshold of the file's own.
    let document = output(&corpus_file("elements"));
    assert_eq!(
        profile(&document)["raster"],
        json!({"dither": "threshold", "threshold": 160})
    );
}

#[test]
fn product_label_gets_auto_and_128_as_the_editor_prints_it() {
    // An image, and neither a render dither nor an image dither.
    let input = corpus_file("product-label");
    let v5: Value = serde_json::from_slice(&input).unwrap();
    assert!(
        v5["elements"]
            .as_array()
            .unwrap()
            .iter()
            .any(|element| element["type"] == json!("image"))
    );
    // No extension at all: no render dither, and no editor state for an
    // image dither.
    assert_eq!(v5["extensions"], json!({}));
    let (view, _) = convert_v5::editor_view(&input).unwrap();
    assert_eq!(
        view.print_dither,
        Dither {
            algorithm: DitherAlgorithm::Auto,
            threshold: 128
        }
    );
    let document = output(&input);
    assert_eq!(
        profile(&document)["raster"],
        json!({"dither": "auto", "threshold": 128})
    );
    // Its editor thermal record (E1-11) prints with Auto; the saved file
    // alone would print with Threshold(128).
    let record: Value = serde_json::from_slice(
        &std::fs::read(fixtures("expected").join("product-label.thermal.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(record["editor"]["dither"], json!("Auto"));
    assert_eq!(record["saved"]["dither"], json!("Threshold(128)"));
}

// O5: registration marks.

#[test]
fn registration_marks_shown_are_generic_marks_on_the_profile() {
    for name in corpus() {
        let document = output(&corpus_file(&name));
        let marks = &profile(&document)["marks"];
        if name == "media-rectangle" {
            assert_eq!(marks["registration"], json!("generic"));
            assert_eq!(marks["crop"], json!(false));
            assert_eq!(marks["bleed"], json!(false));
        } else {
            // media-round has registrationMarks: false, the others none.
            assert_eq!(marks, &Value::Null, "{name}");
        }
    }
}

// D1 to D4: the data.

#[test]
fn files_without_a_template_have_no_data() {
    for name in corpus() {
        let v5: Value = serde_json::from_slice(&corpus_file(&name)).unwrap();
        let has_template = v5["fields"]
            .as_array()
            .is_some_and(|fields| !fields.is_empty())
            || v5["extensions"]["makersbrain.editor:state"]
                .get("template")
                .is_some();
        let document = output(&corpus_file(&name));
        assert_eq!(document.get("data").is_some(), has_template, "{name}");
    }
}

#[test]
fn the_template_becomes_fields_derived_columns_quantity_records_and_preview() {
    let conversion = converted(&corpus_file("template"));
    let document: Value = serde_json::from_slice(&conversion.document_json()).unwrap();
    assert_eq!(
        document["data"],
        json!({
            // D1: the fields with their labels; caption, a derived column v5
            // flattened into the fields, is taken out again, and its label
            // with it.
            "fields": [
                {"key": "name", "label": "Product"},
                {"key": "price", "label": "Price"},
                {"key": "qty", "label": "Copies"}
            ],
            // D2.
            "derived": [{"name": "caption", "expression": "{{name}} at {{price}}"}],
            // D3: the records without the derived values v5 flattened in.
            "quantityField": "qty",
            "records": [
                {"name": "Alpha", "price": "1.00", "qty": "2"},
                {"name": "Beta", "price": "2.50", "qty": "1"}
            ],
            // D4.
            "previewRecord": 1
        })
    );
    // The label "Caption" of the derived column caption differs from its
    // name, so its loss is reported.
    assert_eq!(
        data_notices(&conversion),
        [(
            None,
            None,
            NoticeCode::DataLabelDropped,
            "Derived column 0 has a label of its own, which is dropped: v6 derived columns \
             have no label."
        )]
    );
}

#[test]
fn a_derived_label_equal_to_the_name_is_dropped_without_a_notice() {
    // v5 writes a column without a label with its name as the label.
    let input = edited("template", |value| {
        value["fields"][3]["label"] = json!("caption");
    });
    let conversion = converted(&input);
    assert_eq!(data_notices(&conversion), []);
    // No other corpus file reports a data notice.
    for name in corpus() {
        if name != "template" {
            assert_eq!(data_notices(&converted(&corpus_file(&name))), [], "{name}");
        }
    }
}

#[test]
fn a_label_longer_than_256_characters_is_cut_and_reported() {
    for (label, cut) in [
        ("é".repeat(256), false),
        ("é".repeat(257), true),
        ("𝄞".repeat(300), true),
    ] {
        let input = edited("template", |value| {
            value["fields"][1]["label"] = json!(label);
        });
        let conversion = converted(&input);
        let document: Value = serde_json::from_slice(&conversion.document_json()).unwrap();
        let written = document["data"]["fields"][1]["label"].as_str().unwrap();
        // Code points, as the schema's maxLength counts them.
        assert_eq!(written.chars().count(), 256.min(label.chars().count()));
        assert!(label.starts_with(written));
        let notices: Vec<_> = data_notices(&conversion)
            .into_iter()
            .filter(|notice| notice.2 == NoticeCode::DataLabelCut)
            .collect();
        if cut {
            let count = label.chars().count();
            assert_eq!(
                notices,
                [(
                    None,
                    None,
                    NoticeCode::DataLabelCut,
                    format!(
                        "The label of data field 1 has {count} characters; the first 256 are \
                         kept."
                    )
                    .as_str()
                )]
            );
        } else {
            assert_eq!(notices, []);
        }
    }
}

#[test]
fn the_files_fields_and_labels_give_the_data_fields() {
    let document = output(&corpus_file("product-label"));
    assert_eq!(
        document["data"],
        json!({
            "fields": [
                {"key": "name", "label": "Nom du produit"},
                {"key": "price", "label": "Prix"},
                {"key": "ref", "label": "Référence"},
                {"key": "qr", "label": "QR de la pièce"},
                {"key": "batch", "label": "Lot"}
            ],
            "previewRecord": 0
        })
    );
    // The file's labels win over the saved ones, as the editor reads them.
    let input = edited("template", |value| {
        value["fields"][0]["label"] = json!("Name");
    });
    assert_eq!(
        output(&input)["data"]["fields"][0],
        json!({"key": "name", "label": "Name"})
    );
}

#[test]
fn without_the_files_fields_the_saved_template_gives_them() {
    let input = edited("template", |value| {
        value["fields"] = json!([]);
        let labels = state(value)["template"]["fieldLabels"]
            .as_object_mut()
            .unwrap();
        labels.remove("price");
    });
    let document = output(&input);
    assert_eq!(
        document["data"]["fields"],
        json!([
            {"key": "name", "label": "Product"},
            // A field without a label has none.
            {"key": "price"},
            {"key": "qty", "label": "Copies"}
        ])
    );
    assert_eq!(document["data"]["derived"][0]["name"], json!("caption"));
}

#[test]
fn a_key_listed_twice_is_one_field() {
    let input = edited("template", |value| {
        let fields = value["fields"].as_array_mut().unwrap();
        fields.push(json!({"key": "name", "label": "Again"}));
    });
    let document = output(&input);
    // The editor keeps one label per key, the file's last.
    assert_eq!(
        document["data"]["fields"],
        json!([
            {"key": "name", "label": "Again"},
            {"key": "price", "label": "Price"},
            {"key": "qty", "label": "Copies"}
        ])
    );
}

#[test]
fn the_preview_record_is_the_one_the_editor_prints() {
    for (current, preview) in [(0, 0), (1, 1), (5, 1), (-3, 0)] {
        let input = edited("template", |value| {
            state(value)["template"]["currentRecord"] = json!(current);
        });
        assert_eq!(
            output(&input)["data"]["previewRecord"],
            json!(preview),
            "{current}"
        );
    }
    let input = edited("template", |value| {
        state(value)["template"]["records"] = json!([]);
        state(value)["template"]["currentRecord"] = json!(4);
    });
    let document = output(&input);
    assert_eq!(document["data"]["previewRecord"], json!(0));
    assert_eq!(document["data"].get("records"), None);
}

#[test]
fn template_values_v6_cannot_hold_are_refused() {
    let cases: Vec<(Vec<u8>, &str)> = vec![
        (
            edited("template", |value| {
                value["fields"][2]["key"] = json!("k".repeat(1025));
            }),
            "the template's field 2 has a key of 1025 characters, outside the 1 to 1024 v6 \
             allows",
        ),
        (
            edited("template", |value| {
                value["fields"][0]["key"] = json!("");
            }),
            "the template's field 0 has a key of 0 characters, outside the 1 to 1024 v6 allows",
        ),
        (
            edited("template", |value| {
                let fields: Vec<Value> = (0..513)
                    .map(|index| json!({"key": format!("f{index}"), "label": ""}))
                    .collect();
                value["fields"] = json!(fields);
                state(value)["template"]
                    .as_object_mut()
                    .unwrap()
                    .remove("quantityField");
            }),
            "the template's 513 fields are more than the 512 v6 allows",
        ),
        (
            edited("template", |value| {
                state(value)["template"]["derived"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"name": "caption", "expression": "{{price}}"}));
            }),
            "the template's derived column 1 repeats the name of an earlier one, which v6 does \
             not allow",
        ),
        (
            edited("template", |value| {
                state(value)["template"]["derived"][0]["expression"] = json!("");
            }),
            "the template's derived column 0 has an expression of 0 characters, outside the 1 \
             to 4096 v6 allows",
        ),
        (
            edited("template", |value| {
                // Another program removed the quantity field from the file's
                // fields; the editor state still names it.
                value["fields"].as_array_mut().unwrap().remove(2);
            }),
            "the template's quantity field names no field and no derived column, which v6 does \
             not allow",
        ),
        (
            edited("template", |value| {
                state(value)["template"]["records"][1]["name"] = json!("v".repeat(65_537));
            }),
            "the template's record 1 has a value of 65537 characters, more than the 65536 v6 \
             allows",
        ),
    ];
    for (input, message) in cases {
        assert_eq!(refused(&input), message);
    }
    // At the limit, the file converts.
    let input = edited("template", |value| {
        state(value)["template"]["records"][1]["name"] = json!("𝄞".repeat(65_536));
    });
    let document = output(&input);
    assert_eq!(
        document["data"]["records"][1]["name"]
            .as_str()
            .unwrap()
            .chars()
            .count(),
        65_536
    );
}

/// Renames the data column `from` to `to` wherever the template names it:
/// the file's fields, and the editor state's fields, labels, quantity field,
/// derived columns and records.
fn rename_column(value: &mut Value, from: &str, to: &str) {
    let rename = |name: &mut Value| {
        if name == from {
            *name = json!(to);
        }
    };
    let rekey = |object: &mut Value| {
        let object = object.as_object_mut().unwrap();
        if let Some(entry) = object.remove(from) {
            object.insert(to.to_owned(), entry);
        }
    };
    for field in value["fields"].as_array_mut().unwrap() {
        rename(&mut field["key"]);
    }
    let template = &mut state(value)["template"];
    template["fields"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .for_each(rename);
    rekey(&mut template["fieldLabels"]);
    rename(&mut template["quantityField"]);
    for derived in template["derived"].as_array_mut().unwrap() {
        rename(&mut derived["name"]);
    }
    template["records"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .for_each(rekey);
}

// S13: field keys, derived names and the quantity field may be as long as
// the editor's table headers, 1,024 characters (`data/table.ts:17-18`).
#[test]
fn keys_and_names_of_1024_characters_convert() {
    let key = "𝄞".repeat(1024);
    let name = "n".repeat(1024);
    let input = edited("template", |value| {
        rename_column(value, "qty", &key);
        rename_column(value, "caption", &name);
    });
    let data = &output(&input)["data"];
    assert_eq!(data["fields"][2]["key"], json!(key));
    assert_eq!(data["quantityField"], json!(key));
    assert_eq!(data["derived"][0]["name"], json!(name));
    assert_eq!(data["records"][0][&key], json!("2"));
    assert_eq!(
        refused(&edited("template", |value| {
            rename_column(value, "caption", &"n".repeat(1025));
        })),
        "the template's derived column 0 has a name of 1025 characters, outside the 1 to 1024 \
         v6 allows"
    );
}

#[test]
fn a_quantity_field_may_name_a_derived_column() {
    let input = edited("template", |value| {
        state(value)["template"]["quantityField"] = json!("caption");
    });
    assert_eq!(output(&input)["data"]["quantityField"], json!("caption"));
}

// E1-18: an output that `model::validate` refuses is not written. The v5
// files reach it through template expressions that v6 rule 8 refuses, or a
// document larger than a flat file may be. v5 printed such an expression as
// typed only when the design had no records; with records it could not
// print any (an unclosed `{{` throws "unclosed expression" in
// `core/template/evaluate.ts`, an unknown transform "unknown transform", and
// `resolveRecord` throws when it prints), while its previews showed the
// error in place of a bad derived column. A v6 text that prints the braces
// with a record (`{{|default:{{}}`) prints itself unsubstituted without one,
// so no v6 text prints as v5 did both with and without records.

/// The refusal for a file whose output fails `model::validate`.
fn invalid(input: &[u8]) -> (Vec<convert_v5::InvalidV6>, String) {
    match convert(input, &options()) {
        Err(refusal @ Refusal::InvalidV6(_)) => {
            let message = refusal.to_string();
            let Refusal::InvalidV6(errors) = refusal else {
                unreachable!()
            };
            (errors, message)
        }
        other => panic!("expected InvalidV6, got {other:?}"),
    }
}

#[test]
fn an_unparseable_derived_expression_is_refused_naming_its_path() {
    let input = edited("template", |value| {
        state(value)["template"]["derived"][0]["expression"] =
            json!("{{name | secret-transform}} at {{price}}");
    });
    let (errors, message) = invalid(&input);
    assert_eq!(errors.len(), 1);
    assert_eq!(
        errors[0].error.code,
        mb_studio_render::model::ErrorCode::DataExpression
    );
    assert_eq!(errors[0].element, None);
    assert_eq!(
        message,
        "the converted document is not a valid v6 document, so it is not written: \
         document.data_expression at /data/derived/0/expression: A {{...}} expression does \
         not parse."
    );
    assert!(!message.contains("secret"), "{message}");
}

#[test]
fn an_unclosed_expression_in_a_text_is_refused_naming_the_v5_element() {
    let input = edited("template", |value| {
        value["elements"][1]["text"] = json!("{{price}} EUR {{secret");
    });
    let (errors, message) = invalid(&input);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].element, Some(1));
    assert_eq!(
        message,
        "the converted document is not a valid v6 document, so it is not written: \
         document.data_expression at /stories/1/text (v5 element 1): A {{...}} expression does \
         not parse."
    );
    assert!(!message.contains("secret"), "{message}");
}

#[test]
fn an_unclosed_expression_in_code_data_is_refused_naming_the_v5_element() {
    let input = edited("template", |value| {
        value["elements"][3]["data"] = json!("{{name}} {{secret");
    });
    let (errors, message) = invalid(&input);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].element, Some(3));
    assert_eq!(
        message,
        "the converted document is not a valid v6 document, so it is not written: \
         document.data_expression at /pages/0/elements/3/data (v5 element 3): A {{...}} \
         expression does not parse."
    );
    assert!(!message.contains("secret"), "{message}");
}

#[test]
fn an_unclosed_expression_in_barcode_data_is_refused_naming_the_v5_element() {
    let input = edited("elements", |value| {
        assert_eq!(value["elements"][10]["type"], "barcode");
        value["elements"][10]["data"] = json!("MB-{{secret");
    });
    let (errors, message) = invalid(&input);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].element, Some(10));
    let field = errors[0].error.details.field.as_deref().unwrap();
    assert!(
        field.starts_with("/pages/0/elements/") && field.ends_with("/data"),
        "{field}"
    );
    assert!(!message.contains("secret"), "{message}");
}

/// A v5 file whose resources make its v6 output larger than the 16 MiB a
/// flat file may be: `product-label` with three more PNG resources of 4.5
/// MiB each (6 MiB of base64, under v5's 8 MiB per resource), whose bytes
/// differ so they are not merged, and an unclosed `{{` in its text 2.
fn too_large() -> Vec<u8> {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    edited("product-label", |value| {
        let mut state: u64 = 0x2545_f491_4f6c_dd1d;
        for index in 0..3 {
            let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
            while bytes.len() < 4_500_000 {
                // A xorshift sequence: bytes that differ in every resource.
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                bytes.extend_from_slice(&state.to_le_bytes());
            }
            value["resources"].as_array_mut().unwrap().push(json!({
                "id": format!("large-{index}"),
                "mediaType": "image/png",
                "sha256": format!("{:x}", Sha256::digest(&bytes)),
                "dataBase64": base64::engine::general_purpose::STANDARD.encode(&bytes),
            }));
        }
        value["elements"][2]["text"] = json!("{{ref");
    })
}

#[test]
fn a_document_too_large_for_a_flat_file_is_refused_with_its_other_errors() {
    let input = too_large();
    let (errors, message) = invalid(&input);
    let codes: Vec<&str> = errors
        .iter()
        .map(|error| error.error.code.as_str())
        .collect();
    assert_eq!(codes, ["document.too_large", "document.data_expression"]);
    assert_eq!(errors[1].element, Some(2));
    assert_eq!(
        message,
        "the converted document is not a valid v6 document, so it is not written: \
         document.too_large: the document is larger than the 16 MiB a flat .mbs.json may be; \
         the converter writes flat files only; E3 writes it as a .mbs package; \
         document.data_expression at /stories/1/text (v5 element 2): A {{...}} expression \
         does not parse."
    );
}

#[test]
fn every_failing_path_is_named() {
    let input = edited("template", |value| {
        value["elements"][1]["text"] = json!("{{price | nope}}");
        value["elements"][3]["data"] = json!("{{");
        state(value)["template"]["derived"][0]["expression"] = json!("{{name");
    });
    let (errors, _) = invalid(&input);
    let places: Vec<(&str, Option<usize>)> = errors
        .iter()
        .map(|error| (error.error.details.field.as_deref().unwrap(), error.element))
        .collect();
    assert_eq!(
        places,
        [
            ("/stories/1/text", Some(1)),
            ("/pages/0/elements/3/data", Some(3)),
            ("/data/derived/0/expression", None),
        ]
    );
}
