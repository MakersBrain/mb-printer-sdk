// SPDX-License-Identifier: AGPL-3.0-or-later
//! Story E1-12: the canonical read, rows H1 to H5, the report, and the
//! corpus run.
//!
//! Every converted document passes the whole `model::validate`, which
//! `support::assert_valid` checks with no placeholder.

mod support;

use convert_v5::{Conversion, ConvertedAt, NoticeCode, Options, Refusal, VersionFound, convert};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::{
    assert_canonical_text, assert_keys_sorted, assert_valid, corpus, corpus_file, repository,
};

const CONVERTED_AT: &str = "2026-12-21T12:00:00Z";

fn at(time: &str) -> Options {
    Options {
        converted_at: Some(time.parse().unwrap()),
    }
}

fn converted(input: &[u8], options: &Options) -> Conversion {
    convert(input, options).unwrap_or_else(|refusal| panic!("refused: {refusal}"))
}

fn codes(conversion: &Conversion) -> Vec<NoticeCode> {
    conversion.report.notices.iter().map(|n| n.code).collect()
}

/// A corpus file with its JSON changed by `edit`.
fn edited(name: &str, edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut value: Value = serde_json::from_slice(&corpus_file(name)).unwrap();
    edit(&mut value);
    serde_json::to_vec(&value).unwrap()
}

fn editor_state(value: &mut Value) -> &mut Value {
    &mut value["extensions"]["makersbrain.editor:state"]
}

// The canonical read: anything but a v5 file is refused, naming what it is.

#[test]
fn a_version_4_file_is_refused_naming_version_4() {
    let input = std::fs::read(repository().join("fixtures/v4/valid/all-elements.json")).unwrap();
    let refusal = convert(&input, &at(CONVERTED_AT)).unwrap_err();
    assert_eq!(
        refusal,
        Refusal::Version {
            found: VersionFound::Number("4".into()),
            studio: false
        }
    );
    assert_eq!(
        refusal.to_string(),
        "convert-v5 reads version 5 files only, and this file has version 4"
    );
}

#[test]
fn a_version_6_file_is_refused_naming_version_6() {
    let input = std::fs::read(repository().join("fixtures/v6/valid/label-thermal.json")).unwrap();
    let refusal = convert(&input, &at(CONVERTED_AT)).unwrap_err();
    assert_eq!(
        refusal.to_string(),
        "convert-v5 reads version 5 files only, and this file has version 6 (its format is \
         makersbrain.studio)"
    );
}

#[test]
fn a_file_without_a_version_is_refused_saying_so() {
    let input = edited("text", |value| {
        value.as_object_mut().unwrap().remove("version");
    });
    let refusal = convert(&input, &at(CONVERTED_AT)).unwrap_err();
    assert_eq!(
        refusal.to_string(),
        "convert-v5 reads version 5 files only, and this file has no version"
    );
}

#[test]
fn other_versions_are_named_as_found() {
    for (version, message) in [
        (json!("5"), "version \"5\", which is not a number"),
        (json!(5.5), "version 5.5"),
        (json!(3), "version 3"),
        (json!(null), "version null, which is not a number"),
    ] {
        let input = edited("text", |value| value["version"] = version);
        let refusal = convert(&input, &at(CONVERTED_AT)).unwrap_err();
        assert_eq!(
            refusal.to_string(),
            format!("convert-v5 reads version 5 files only, and this file has {message}")
        );
    }
}

#[test]
fn what_the_sdk_does_not_read_is_refused() {
    assert!(matches!(
        convert(b"\xff", &Options::default()),
        Err(Refusal::NotJson(_))
    ));
    assert!(matches!(
        convert(b"{", &Options::default()),
        Err(Refusal::NotJson(_))
    ));
    assert_eq!(
        convert(b"[5]", &Options::default()),
        Err(Refusal::NotAnObject)
    );
    // Version 5 by its number, but not a document mb-printer-core reads.
    let unknown_field = edited("text", |value| value["pages"] = json!([]));
    assert!(matches!(
        convert(&unknown_field, &at(CONVERTED_AT)),
        Err(Refusal::NotV5Document(reason)) if reason.contains("unknown field `pages`")
    ));
    // Read, but refused by `Document::validate`.
    let empty_name = edited("text", |value| value["name"] = json!(""));
    assert_eq!(
        convert(&empty_name, &at(CONVERTED_AT)),
        Err(Refusal::InvalidV5(vec![
            "document name must not be empty".into()
        ]))
    );
}

// H1 and H3 for a file without editor state.

#[test]
fn a_file_without_editor_state_needs_converted_at() {
    let input = corpus_file("product-label");
    let refusal = convert(&input, &Options::default()).unwrap_err();
    assert_eq!(
        refusal,
        Refusal::NeedsConvertedAt(vec!["createdAt", "modifiedAt"])
    );
    assert_eq!(
        refusal.to_string(),
        "the file has no RFC 3339 createdAt and modifiedAt in its editor state, so the time \
         must come from --converted-at, which was not given"
    );
}

#[test]
fn a_file_without_editor_state_gets_a_derived_id_and_the_converted_at_times() {
    let input = corpus_file("product-label");
    let conversion = converted(&input, &at(CONVERTED_AT));
    let digest = format!("{:x}", Sha256::digest(&input));
    let id = format!("v5-{}", &digest[..32]);
    let document = serde_json::to_value(&conversion.document).unwrap();
    assert_eq!(document["id"], json!(id));
    assert_eq!(document["createdAt"], json!(CONVERTED_AT));
    assert_eq!(document["modifiedAt"], json!(CONVERTED_AT));
    assert_eq!(
        codes(&conversion),
        [
            NoticeCode::DocumentIdDerived,
            NoticeCode::DocumentTimeAssumed,
            NoticeCode::DocumentTimeAssumed
        ]
    );
    let notices = &conversion.report.notices;
    assert!(
        notices
            .iter()
            .all(|n| n.page.is_none() && n.element.is_none())
    );
    assert_eq!(
        notices[0].message,
        format!(
            "The file has no editor id; the id is {id}, from the SHA-256 of the file's bytes, \
             and a Sheets template that refers to the id the editor invented for it must be \
             picked again."
        )
    );
    assert_eq!(
        notices[1].message,
        "The file has no editor createdAt; createdAt is the --converted-at time, \
         2026-12-21T12:00:00Z."
    );
    assert_eq!(
        notices[2].message,
        "The file has no editor modifiedAt; modifiedAt is the --converted-at time, \
         2026-12-21T12:00:00Z."
    );
    assert_valid(&conversion.document_json());
}

#[test]
fn a_state_that_is_not_an_object_is_ignored_with_a_notice() {
    for (state, kind) in [
        (json!("id"), "a string"),
        (json!([1]), "an array"),
        (json!(null), "null"),
        (json!(7), "a number"),
        (json!(true), "a boolean"),
    ] {
        let input = edited("text", |value| *editor_state(value) = state);
        assert_eq!(
            convert(&input, &Options::default()),
            Err(Refusal::NeedsConvertedAt(vec!["createdAt", "modifiedAt"]))
        );
        let conversion = converted(&input, &at(CONVERTED_AT));
        assert_eq!(
            codes(&conversion),
            [
                NoticeCode::EditorStateIgnored,
                NoticeCode::DocumentIdDerived,
                NoticeCode::DocumentTimeAssumed,
                NoticeCode::DocumentTimeAssumed,
                // The two font faces with the same bytes (tests/paints.rs).
                NoticeCode::ResourceMerged
            ]
        );
        let notice = &conversion.report.notices[0];
        assert_eq!((notice.page, notice.element), (None, None));
        assert_eq!(
            notice.message,
            format!(
                "The editor state (extension makersbrain.editor:state) is {kind}, not an \
                 object; it is ignored, as the editor ignores it."
            )
        );
        assert_eq!(
            serde_json::to_value(&conversion.report).unwrap()["notices"][0]["code"],
            json!("editor_state.ignored")
        );
    }
    // No state at all is not reported: the file simply has none.
    let conversion = converted(&corpus_file("product-label"), &at(CONVERTED_AT));
    assert!(!codes(&conversion).contains(&NoticeCode::EditorStateIgnored));
}

#[test]
fn an_editor_state_with_id_and_times_keeps_them() {
    let conversion = converted(&corpus_file("text"), &Options::default());
    let document = serde_json::to_value(&conversion.document).unwrap();
    assert_eq!(
        document["id"],
        json!("9b0c2f0e-1111-4c6e-9a51-000000000004")
    );
    assert_eq!(document["createdAt"], json!("2026-12-21T09:00:00.000Z"));
    assert_eq!(document["modifiedAt"], json!("2026-12-21T10:30:00.000Z"));
    // Nothing about the header; the font faces with the same bytes are
    // E1-15's (tests/paints.rs), the text path the file names on a rectangle
    // E1-16's (tests/text.rs).
    assert_eq!(
        codes(&conversion),
        [NoticeCode::ResourceMerged, NoticeCode::TextPathDropped]
    );
    // --converted-at changes nothing when the file has its times.
    let with = converted(&corpus_file("text"), &at(CONVERTED_AT));
    assert_eq!(with.document_json(), conversion.document_json());
}

#[test]
fn an_editor_id_outside_the_v6_pattern_is_derived() {
    for bad in [json!("has space"), json!(""), json!("-leading"), json!(42)] {
        let input = edited("text", |value| editor_state(value)["id"] = bad.clone());
        let conversion = converted(&input, &Options::default());
        let digest = format!("{:x}", Sha256::digest(&input));
        let document = serde_json::to_value(&conversion.document).unwrap();
        assert_eq!(document["id"], json!(format!("v5-{}", &digest[..32])));
        // A number is no id at all, as the editor reads it, and E1-13
        // reports the field it ignores.
        // The font faces with the same bytes are E1-15's (tests/paints.rs),
        // the text path on a rectangle E1-16's (tests/text.rs).
        let expected: &[NoticeCode] = if bad.is_string() {
            &[
                NoticeCode::DocumentIdDerived,
                NoticeCode::ResourceMerged,
                NoticeCode::TextPathDropped,
            ]
        } else {
            &[
                NoticeCode::EditorStateFieldInvalid,
                NoticeCode::DocumentIdDerived,
                NoticeCode::ResourceMerged,
                NoticeCode::TextPathDropped,
            ]
        };
        assert_eq!(codes(&conversion), expected);
        let message = &conversion
            .report
            .notices
            .iter()
            .find(|notice| notice.code == NoticeCode::DocumentIdDerived)
            .unwrap()
            .message;
        match bad.as_str() {
            Some(id) => assert!(
                message.starts_with(&format!("The editor id {} does not match", json!(id))),
                "{message}"
            ),
            // A number is no id at all, as the editor reads it.
            None => assert!(
                message.starts_with("The file has no editor id"),
                "{message}"
            ),
        }
    }
}

#[test]
fn only_the_times_that_are_not_rfc_3339_are_assumed() {
    let input = edited("text", |value| {
        editor_state(value)["modifiedAt"] = json!("2026-12-21 10:30");
    });
    assert_eq!(
        convert(&input, &Options::default()),
        Err(Refusal::NeedsConvertedAt(vec!["modifiedAt"]))
    );
    let conversion = converted(&input, &at("2026-12-22T08:00:00+01:00"));
    let document = serde_json::to_value(&conversion.document).unwrap();
    assert_eq!(document["createdAt"], json!("2026-12-21T09:00:00.000Z"));
    assert_eq!(document["modifiedAt"], json!("2026-12-22T08:00:00+01:00"));
    assert_eq!(
        codes(&conversion),
        [
            NoticeCode::DocumentTimeAssumed,
            NoticeCode::ResourceMerged,
            NoticeCode::TextPathDropped
        ]
    );
    assert_eq!(
        conversion.report.notices[0].message,
        "The editor modifiedAt \"2026-12-21 10:30\" is not an RFC 3339 date-time; modifiedAt \
         is the --converted-at time, 2026-12-22T08:00:00+01:00."
    );
}

#[test]
fn converted_at_must_be_rfc_3339() {
    for bad in ["2026-12-21", "2026-12-21 10:00:00Z", "yesterday", ""] {
        let error = bad.parse::<ConvertedAt>().unwrap_err();
        assert_eq!(
            error.to_string(),
            "--converted-at must be an RFC 3339 date-time, such as 2026-12-21T10:00:00Z"
        );
    }
    assert_eq!(
        "2026-12-21T10:00:00.5-03:30"
            .parse::<ConvertedAt>()
            .unwrap()
            .as_str(),
        "2026-12-21T10:00:00.5-03:30"
    );
}

// H2, H4 and H5.

#[test]
fn a_long_name_is_cut_to_256_characters() {
    let conversion = converted(&corpus_file("common"), &Options::default());
    let name: Value =
        serde_json::from_slice::<Value>(&corpus_file("common")).unwrap()["name"].clone();
    let name = name.as_str().unwrap();
    assert!(name.chars().count() > 256);
    let document = serde_json::to_value(&conversion.document).unwrap();
    let title = document["title"].as_str().unwrap();
    assert_eq!(title, name.chars().take(256).collect::<String>());
    // The document's own notices; its elements' are E1-14's (tests/pages.rs).
    let header: Vec<NoticeCode> = conversion
        .report
        .notices
        .iter()
        .filter(|notice| notice.page.is_none())
        .map(|notice| notice.code)
        .collect();
    assert_eq!(header, [NoticeCode::DocumentTitleCut]);
    assert_eq!(
        conversion.report.notices[0].message,
        format!(
            "The name has {} characters; the title keeps the first 256.",
            name.chars().count()
        )
    );
    // Characters are code points, as the schema's maxLength counts them.
    for (name, cut) in [
        ("é".repeat(256), false),
        ("é".repeat(257), true),
        ("𝄞".repeat(300), true),
    ] {
        let input = edited("text", |value| value["name"] = json!(name));
        let conversion = converted(&input, &Options::default());
        let document = serde_json::to_value(&conversion.document).unwrap();
        assert_eq!(
            document["title"].as_str().unwrap().chars().count(),
            256.min(name.chars().count())
        );
        assert_eq!(
            codes(&conversion).contains(&NoticeCode::DocumentTitleCut),
            cut
        );
        assert_valid(&conversion.document_json());
    }
}

#[test]
fn the_header_is_format_version_6_without_display() {
    let conversion = converted(&corpus_file("product-label"), &at(CONVERTED_AT));
    let bytes = conversion.document_json();
    let mut value: Value = serde_json::from_slice(&bytes).unwrap();
    // The page is E1-14's (tests/pages.rs), the resources E1-15's
    // (tests/paints.rs), the stories and fonts E1-16's (tests/text.rs), the
    // profile and the data E1-17's (tests/output.rs).
    assert_eq!(value["pages"].as_array().unwrap().len(), 1);
    assert_eq!(value["resources"].as_array().unwrap().len(), 1);
    assert_eq!(value["outputs"].as_array().unwrap().len(), 1);
    assert!(value["data"].is_object());
    for key in ["pages", "resources", "stories", "fonts", "outputs", "data"] {
        value.as_object_mut().unwrap().remove(key);
    }
    let text = String::from_utf8(convert_v5::canonical::write(&value)).unwrap();
    // Exactly the header, in the canonical form; the title stays UTF-8.
    let id = serde_json::to_value(&conversion.document).unwrap()["id"].clone();
    assert_eq!(
        text,
        format!(
            "{{\n  \"createdAt\": \"2026-12-21T12:00:00Z\",\n  \"format\": \"makersbrain.studio\",\n  \
             \"id\": {id},\n  \"modifiedAt\": \"2026-12-21T12:00:00Z\",\n  \
             \"title\": \"étiquette-30-x-20 (1)\",\n  \"version\": 6\n}}\n"
        )
    );
    assert!(
        String::from_utf8(bytes)
            .unwrap()
            .contains("\n  \"pages\": [\n    {\n")
    );
}

// The report.

#[test]
fn the_report_is_written_in_the_canonical_form() {
    let conversion = converted(&corpus_file("product-label"), &at(CONVERTED_AT));
    let bytes = conversion.report_json();
    assert_canonical_text(&bytes);
    assert_keys_sorted(&bytes);
    let report: convert_v5::Report = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(report, conversion.report);
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        value["notices"][1],
        json!({
            "code": "document.time_assumed",
            "message": "The file has no editor createdAt; createdAt is the --converted-at time, \
                        2026-12-21T12:00:00Z."
        })
    );
    let empty = converted(&corpus_file("elements"), &Options::default());
    assert_eq!(empty.report_json(), b"{\n  \"notices\": []\n}\n");
}

// The corpus.

/// What converting each corpus file gives: refused without
/// `--converted-at`, and the notices with it.
fn expected_corpus(name: &str) -> (bool, Vec<NoticeCode>) {
    use NoticeCode::{
        ColourUnparsed, ConstraintDropped, DataLabelDropped, DocumentIdDerived,
        DocumentTimeAssumed, DocumentTitleCut, ElementNameCut, FontBitmap, GroupEmptyDropped,
        IdReplaced, ImageCropOutputChanges, ImageDitherUnused, ResourceMerged,
        ResourceOriginDropped, TextPathDropped, ViewDropped,
    };
    match name {
        // The two files without editor state.
        "product-label" | "sdk-v5-text" => (
            true,
            vec![DocumentIdDerived, DocumentTimeAssumed, DocumentTimeAssumed],
        ),
        // Elements 0 to 21 but 18 and 20 (the two groups' children, which
        // have no constraints) each drop min-size or inside-media; element 23
        // has an id v6 refuses and a long name, and 24 drops both kinds.
        "common" => {
            let mut codes = vec![DocumentTitleCut];
            codes.extend(std::iter::repeat_n(ConstraintDropped, 20));
            codes.extend([IdReplaced, ElementNameCut, ConstraintDropped]);
            (false, codes)
        }
        "groups" => (false, vec![GroupEmptyDropped]),
        // The two Sheets templates: text the editor showed in DejaVu Sans
        // prints in the bitmap face (T4), on three and four elements.
        "atelier-products" => (false, vec![FontBitmap; 3]),
        "example-label" => (false, vec![FontBitmap; 4]),
        "media-rectangle" => (false, vec![ViewDropped]),
        // E1-15's, which tests/paints.rs checks one by one.
        "colours" => (false, vec![ColourUnparsed; 5]),
        "image-crop-small" => (false, vec![ImageCropOutputChanges]),
        "images" => (
            false,
            vec![
                ResourceMerged,
                ImageDitherUnused,
                ImageDitherUnused,
                ImageCropOutputChanges,
                ImageDitherUnused,
                ImageCropOutputChanges,
                ImageDitherUnused,
            ],
        ),
        "resources" => (false, vec![ResourceOriginDropped, ResourceMerged]),
        // The two font faces with the same bytes (E1-15) and the text path
        // on a rectangle (T8, E1-16).
        "text" => (false, vec![ResourceMerged, TextPathDropped]),
        // The derived column caption's own label, "Caption" (E1-17).
        "template" => (false, vec![DataLabelDropped]),
        _ => (false, vec![]),
    }
}

#[test]
fn every_corpus_file_converts_the_same_way_twice() {
    for name in corpus() {
        let input = corpus_file(&name);
        let (needs_time, notices) = expected_corpus(&name);
        match convert(&input, &Options::default()) {
            Err(Refusal::NeedsConvertedAt(fields)) => {
                assert!(needs_time, "{name}");
                assert_eq!(fields, ["createdAt", "modifiedAt"], "{name}");
            }
            Err(refusal) => panic!("{name}: {refusal}"),
            Ok(_) => assert!(!needs_time, "{name}"),
        }
        let first = converted(&input, &at(CONVERTED_AT));
        let second = converted(&input, &at(CONVERTED_AT));
        let all: Vec<NoticeCode> = first.report.notices.iter().map(|n| n.code).collect();
        assert_eq!(all, notices, "{name}");
        let document = first.document_json();
        let report = first.report_json();
        assert_eq!(document, second.document_json(), "{name}");
        assert_eq!(report, second.report_json(), "{name}");
        for bytes in [&document, &report] {
            assert_canonical_text(bytes);
            assert_keys_sorted(bytes);
        }
        assert_valid(&document);
    }
}
