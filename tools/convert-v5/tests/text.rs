// SPDX-License-Identifier: AGPL-3.0-or-later
//! Story E1-16: rows T1 to T9 of Appendix C, stories, fonts and the bitmap
//! face, and the font of outlined text.
//!
//! `every_story_prints_what_the_editor_sends_to_print` checks every text
//! element of the corpus against `<name>.thermal-input.json`, the document
//! the editor sends to the SDK to print (the `editor` thermal record): the
//! same text, runs, faces, sizes, colours, styles, spacing and alignment.
//! Each row then has its own assertion, on the corpus where it has the case
//! and on an edited corpus file where it does not, and each lossy row (T4,
//! T8) asserts its notice code. Every output also passes
//! `support::assert_valid`.

mod support;

use convert_v5::{BITMAP_FONT, Conversion, NoticeCode, Options, Refusal, convert};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::{assert_valid, corpus, corpus_file, fixtures};

const CONVERTED_AT: &str = "2026-12-21T12:00:00Z";

/// The four known v5 files (Appendix A).
const KNOWN: [&str; 4] = [
    "atelier-products",
    "example-label",
    "product-label",
    "sdk-v5-text",
];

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

/// The converted document, as the canonical writer wrote it.
fn output(conversion: &Conversion) -> Value {
    serde_json::from_slice(&conversion.document_json()).unwrap()
}

fn corpus_document(name: &str) -> (Conversion, Value) {
    let conversion = converted(&corpus_file(name));
    let value = output(&conversion);
    (conversion, value)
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

fn list<'a>(document: &'a Value, key: &str) -> &'a [Value] {
    document[key].as_array().map_or(&[], Vec::as_slice)
}

fn element<'a>(document: &'a Value, id: &str) -> &'a Value {
    list(&document["pages"][0], "elements")
        .iter()
        .find(|element| element["id"] == json!(id))
        .unwrap_or_else(|| panic!("no element {id}"))
}

fn story<'a>(document: &'a Value, id: &str) -> &'a Value {
    list(document, "stories")
        .iter()
        .find(|story| story["id"] == json!(id))
        .unwrap_or_else(|| panic!("no story {id}"))
}

fn font<'a>(document: &'a Value, id: &Value) -> &'a Value {
    list(document, "fonts")
        .iter()
        .find(|font| font["id"] == *id)
        .unwrap_or_else(|| panic!("no font {id}"))
}

/// The notices with this code, as (element, message).
fn notices(conversion: &Conversion, code: NoticeCode) -> Vec<(Option<usize>, &str)> {
    conversion
        .report
        .notices
        .iter()
        .filter(|notice| notice.code == code)
        .map(|notice| (notice.element, notice.message.as_str()))
        .collect()
}

/// The v6 id of a v5 element id, as `pages` gives it (row M18).
fn v6_id(id: &str) -> String {
    let mut bytes = id.bytes();
    let valid = id.len() <= 128
        && bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte));
    if valid {
        id.to_owned()
    } else {
        format!(
            "v5-{}",
            &format!("{:x}", Sha256::digest(id.as_bytes()))[..32]
        )
    }
}

/// What a face prints with: `None` for the bitmap face, else the SHA-256 of
/// the font's bytes.
fn printed_face(document: &Value, font_id: &Value) -> Option<String> {
    let source = &font(document, font_id)["source"];
    match source.get("builtin") {
        Some(builtin) => {
            assert_eq!(builtin, &json!("bitmap-8x8"));
            None
        }
        None => Some(source["resource"].as_str().unwrap().to_owned()),
    }
}

/// The SHA-256 of the print document's resource `id`; `None` for `null`.
fn sent_face(sent: &Value, id: &Value) -> Option<String> {
    let id = id.as_str()?;
    let resource = list(sent, "resources")
        .iter()
        .find(|resource| resource["id"] == json!(id))
        .unwrap_or_else(|| panic!("no resource {id}"));
    Some(resource["sha256"].as_str().unwrap().to_owned())
}

// The print path: every story against what the editor sends to print.

#[test]
fn every_story_prints_what_the_editor_sends_to_print() {
    let mut frames = 0;
    let mut runs = 0;
    for name in corpus() {
        let path = fixtures("v5").join(format!("{name}.thermal-input.json"));
        let sent: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let (_, document) = corpus_document(&name);
        for text in list(&sent, "elements") {
            if text["type"] != json!("text") {
                continue;
            }
            frames += 1;
            let id = text["id"].as_str().unwrap();
            let at = format!("{name} {id}");
            let frame = element(&document, &v6_id(id));
            assert_eq!(frame["type"], json!("text"), "{at}");
            let story = story(&document, frame["story"].as_str().unwrap());
            let defaults = &story["defaults"];
            assert_eq!(story["text"], text["text"], "{at}");
            assert_eq!(
                printed_face(&document, &defaults["font"]),
                sent_face(&sent, &text["fontResource"]),
                "{at}"
            );
            assert_eq!(defaults["size"], text["fontSize"], "{at}");
            assert_eq!(defaults["align"], text["horizontalAlign"], "{at}");
            assert_eq!(
                defaults.get("color"),
                text.get("color").filter(|c| !c.is_null()),
                "{at}"
            );
            assert_eq!(
                defaults.get("italic") == Some(&json!(true)),
                text.get("fontStyle") == Some(&json!("italic")),
                "{at}"
            );
            assert_eq!(defaults.get("underline"), text.get("underline"), "{at}");
            assert_eq!(
                defaults.get("letterSpacing"),
                text.get("letterSpacing"),
                "{at}"
            );
            // T6: the line height the editor sends, always, also for the
            // frames whose file has no lineHeightPermille.
            assert_eq!(defaults["lineHeight"], text["lineHeightPermille"], "{at}");
            // T7: the frame's own fields.
            assert_eq!(frame["overflow"], text["overflow"], "{at}");
            assert_eq!(frame["verticalAlign"], text["verticalAlign"], "{at}");
            // T2, T5, T9: one run for each run the editor sends.
            let sent_runs = list(text, "runs");
            let story_runs = list(story, "runs");
            assert_eq!(story_runs.len(), sent_runs.len(), "{at}");
            assert_eq!(
                story.get("runs").is_some(),
                text.get("runs").is_some(),
                "{at}"
            );
            for (run, sent_run) in story_runs.iter().zip(sent_runs) {
                runs += 1;
                assert_eq!(run["text"], sent_run["text"], "{at}");
                let face = run.get("font").unwrap_or(&defaults["font"]);
                let sent_face = sent_face(
                    &sent,
                    sent_run
                        .get("fontResource")
                        .unwrap_or(&text["fontResource"]),
                );
                assert_eq!(printed_face(&document, face), sent_face, "{at}");
                // A run names a font only when it is not the story's.
                if let Some(own) = run.get("font") {
                    assert_ne!(own, &defaults["font"], "{at}");
                }
                for (key, sent_key) in [
                    ("size", "fontSize"),
                    ("color", "color"),
                    ("underline", "underline"),
                    ("letterSpacing", "letterSpacing"),
                ] {
                    assert_eq!(run.get(key), sent_run.get(sent_key), "{at} {key}");
                }
                assert_eq!(
                    run.get("italic").cloned(),
                    sent_run
                        .get("fontStyle")
                        .map(|style| json!(style == &json!("italic"))),
                    "{at}"
                );
            }
        }
    }
    assert_eq!((frames, runs), (40, 16));
}

// T1: a frame and a story with one frame.

#[test]
fn every_text_element_is_a_frame_showing_its_own_story() {
    for name in corpus() {
        let (_, document) = corpus_document(&name);
        let frames: Vec<&Value> = list(&document["pages"][0], "elements")
            .iter()
            .filter(|element| element["type"] == json!("text"))
            .collect();
        let stories = list(&document, "stories");
        assert_eq!(stories.len(), frames.len(), "{name}");
        // In the frames' paint order, each with the frame's id, and no
        // `frames` (one frame shows it).
        for (frame, story) in frames.iter().zip(stories) {
            assert_eq!(frame["story"], frame["id"], "{name}");
            assert_eq!(story["id"], frame["id"], "{name}");
            assert!(story.get("frames").is_none(), "{name}");
            assert!(story.get("paragraphs").is_none(), "{name}");
        }
        // A document without text has neither stories nor fonts.
        if frames.is_empty() && name != "shapes-drawn" {
            assert!(document.get("stories").is_none(), "{name}");
            assert!(document.get("fonts").is_none(), "{name}");
        }
    }
}

// T2: the text and its runs, normalised as normalizeRuns does.

#[test]
fn runs_are_the_editors_normalised_runs() {
    let (_, document) = corpus_document("text");
    // Each run sets only what differs from the element: the italic story's
    // upright run, the underlined story's run without underline.
    assert_eq!(
        story(&document, "italic-normal-run"),
        &json!({"id": "italic-normal-run", "text": "Italic upright",
                "defaults": {"font": BITMAP_FONT, "size": 3000, "align": "left",
                             "lineHeight": 1200, "italic": true},
                "runs": [{"text": "Italic "}, {"text": "upright", "italic": false}]})
    );
    assert_eq!(
        story(&document, "shrink")["runs"],
        json!([{"text": "Shrink to fit "}, {"text": "a long line of text", "underline": false}])
    );
    // A text without runs has none.
    assert!(story(&document, "top-left").get("runs").is_none());

    // Runs written by another program: neighbours of one style merged.
    let input = edited("text", |value| {
        v5_element(value, "top-left")["runs"] = json!([
            {"text": "Top ", "underline": true},
            {"text": "left", "underline": true},
            {"text": ", no wrap"}
        ]);
    });
    let document = output(&converted(&input));
    assert_eq!(
        story(&document, "top-left")["runs"],
        json!([{"text": "Top left", "underline": true}, {"text": ", no wrap"}])
    );
    // Runs the editor saved, which print as the file's: their empty pieces
    // dropped and neighbours merged too.
    let input = edited("text", |value| {
        v5_element(value, "top-left")["runs"] =
            json!([{"text": "Top left", "underline": true}, {"text": ", no wrap"}]);
        state(value)["elements"]["top-left"]["runs"] = json!([
            {"text": "Top ", "underline": true},
            {"text": "", "fontSize": 9},
            {"text": "left", "underline": true},
            {"text": ", no wrap"}
        ]);
    });
    let document = output(&converted(&input));
    assert_eq!(
        story(&document, "top-left")["runs"],
        json!([{"text": "Top left", "underline": true}, {"text": ", no wrap"}])
    );
    // Runs that set nothing are no runs at all.
    let input = edited("text", |value| {
        v5_element(value, "top-left")["runs"] =
            json!([{"text": "Top left, "}, {"text": "no wrap", "fontSize": 3000}]);
    });
    let document = output(&converted(&input));
    assert!(story(&document, "top-left").get("runs").is_none());
}

// T3, T4, T9: the faces.

#[test]
fn the_known_files_print_in_the_bitmap_face_without_dejavu_sans() {
    for name in KNOWN {
        let (conversion, document) = corpus_document(name);
        assert_eq!(
            list(&document, "fonts"),
            [
                json!({"id": "bitmap-8x8", "family": "Built-in 8x8", "weight": 400,
                    "style": "normal", "source": {"builtin": "bitmap-8x8"}})
            ],
            "{name}"
        );
        let stories = list(&document, "stories");
        assert!(!stories.is_empty(), "{name}");
        for story in stories {
            assert_eq!(story["defaults"]["font"], json!(BITMAP_FONT), "{name}");
            for run in list(story, "runs") {
                assert!(run.get("font").is_none(), "{name}");
            }
        }
        // No font names a resource, so no resource E1-15 writes is a font
        // that text uses, and no font family is DejaVu Sans.
        for font in list(&document, "fonts") {
            assert!(font["source"].get("resource").is_none(), "{name}");
            assert!(
                !font["family"].as_str().unwrap().contains("DejaVu"),
                "{name}"
            );
        }
        // Nor does the v5 file hold one for E1-15 to write: no font resource,
        // no editor state font, no resource named DejaVu. The editor showed
        // two of the files in DejaVu Sans all the same.
        let v5: Value = serde_json::from_slice(&corpus_file(name)).unwrap();
        for resource in list(&v5, "resources") {
            assert!(
                !resource["mediaType"].as_str().unwrap().starts_with("font/"),
                "{name}"
            );
        }
        let editor = &v5["extensions"]["makersbrain.editor:state"];
        assert!(list(editor, "fonts").is_empty(), "{name}");
        let names = editor["resourceNames"].to_string();
        assert!(!names.contains("DejaVu"), "{name}");
        assert_eq!(
            editor
                .to_string()
                .contains("\"fontFamily\":\"DejaVu Sans\""),
            matches!(name, "atelier-products" | "example-label"),
            "{name}"
        );
        // No DejaVu Sans, and no font file: the converter writes none.
        let text = String::from_utf8(conversion.document_json()).unwrap();
        assert!(!text.contains("DejaVu"), "{name}");
        assert!(
            !list(&document, "resources")
                .iter()
                .any(|resource| resource["mediaType"].as_str().unwrap().starts_with("font/")),
            "{name}"
        );
    }
}

#[test]
fn bitmap_text_the_editor_showed_in_another_family_is_reported() {
    // The two Sheets templates show their text in DejaVu Sans, which they
    // do not embed: it printed in the bitmap face.
    for (name, elements) in [
        ("atelier-products", vec![1, 2, 3]),
        ("example-label", vec![1, 2, 3, 4]),
    ] {
        let (conversion, _) = corpus_document(name);
        let found = notices(&conversion, NoticeCode::FontBitmap);
        assert_eq!(
            found
                .iter()
                .map(|(element, _)| element.unwrap())
                .collect::<Vec<_>>(),
            elements,
            "{name}"
        );
        assert_eq!(
            found[0].1,
            "Text of this frame has no font resource, so it prints in the SDK's built-in 8x8 \
             bitmap face, but the editor showed it in \"DejaVu Sans\"; it gets the font \
             bitmap-8x8, the face it prints in, which the editor will show too."
        );
    }
    // sans-serif is the editor's own name for the built-in face: nothing to
    // report for the two files without editor state, nor for the corpus.
    for name in corpus() {
        if !matches!(name.as_str(), "atelier-products" | "example-label") {
            let (conversion, _) = corpus_document(&name);
            assert!(
                notices(&conversion, NoticeCode::FontBitmap).is_empty(),
                "{name}"
            );
        }
    }
    // A run the editor showed in a family it has no font for, which printed
    // in the bitmap face (its fontResource is null): reported on its frame,
    // and the run's font is the bitmap face.
    // Edited in place, so that the saved runs still print as the file's.
    let text = String::from_utf8(corpus_file("text")).unwrap();
    let saved = "\"text\": \" plain \",\n              \"fontFamily\": \"sans-serif\"";
    assert_eq!(text.matches(saved).count(), 1);
    let input = text.replace(saved, &saved.replace("sans-serif", "Inter"));
    let conversion = converted(input.as_bytes());
    let document = output(&conversion);
    assert_eq!(
        story(&document, "runs")["runs"][1],
        json!({"text": " plain ", "font": BITMAP_FONT})
    );
    let found = notices(&conversion, NoticeCode::FontBitmap);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, Some(6));
    assert!(
        found[0].1.contains("showed it in \"Inter\";"),
        "{}",
        found[0].1
    );
}

#[test]
fn embedded_faces_are_fonts_of_their_resource_with_the_editors_family() {
    let (_, document) = corpus_document("text");
    let hash = "cb40a3b0aed56dbd2465355ff5ac53ea5e6b567877132844d8f780fd600bdade";
    assert_eq!(
        list(&document, "fonts"),
        [
            json!({"id": "bitmap-8x8", "family": "Built-in 8x8", "weight": 400,
                   "style": "normal", "source": {"builtin": "bitmap-8x8"}}),
            json!({"id": "font-demo", "family": "Corpus Demo", "weight": 400,
                   "style": "normal", "source": {"resource": hash}}),
            json!({"id": "font-demo-italic", "family": "Corpus Demo", "weight": 400,
                   "style": "italic", "source": {"resource": hash}}),
        ]
    );
    assert_eq!(
        story(&document, "embedded")["defaults"]["font"],
        json!("font-demo")
    );
    // The same bytes, family, weight and style are one font.
    let input = edited("text", |value| {
        state(value)["fonts"][1]["style"] = json!("normal");
    });
    let document = output(&converted(&input));
    let fonts: Vec<&Value> = list(&document, "fonts")
        .iter()
        .map(|font| &font["id"])
        .collect();
    assert_eq!(fonts, [&json!("bitmap-8x8"), &json!("font-demo")]);
}

#[test]
fn a_face_the_editor_state_does_not_describe_is_read_from_its_name_table() {
    // A font file with a name table: Windows family and typographic family,
    // weight 600, italic.
    let face = font_file(&[
        (
            b"name",
            name_table(&[
                (3, 1, 0x0409, 1, "Family"),
                (3, 1, 0x0409, 16, "Labels Sans"),
            ]),
        ),
        (b"OS/2", os2_table(600, 1)),
    ]);
    // The edits keep the file's key order, so that the runs the editor
    // saved still print as the file's (`JSON.stringify` compares them).
    let text = String::from_utf8(corpus_file("text")).unwrap();
    let without_fonts = without_member(&text, "fonts");
    let v5: Value = serde_json::from_str(&text).unwrap();
    let resource = &v5["resources"][0];
    // Both font resources hold the corpus face; both get the new one.
    let input = without_fonts
        .replace(resource["dataBase64"].as_str().unwrap(), &base64(&face))
        .replace(
            resource["sha256"].as_str().unwrap(),
            &format!("{:x}", Sha256::digest(&face)),
        );
    let document = output(&converted(input.as_bytes()));
    let embedded = &story(&document, "embedded")["defaults"]["font"];
    assert_eq!(
        font(&document, embedded),
        &json!({"id": "font-demo", "family": "Labels Sans", "weight": 600, "style": "italic",
                "source": {"resource": format!("{:x}", Sha256::digest(&face))}})
    );
    // The same bytes and description: one font for both resources.
    assert_eq!(list(&document, "fonts").len(), 2);
    assert_eq!(
        story(&document, "runs-shared-face")["runs"][0]["font"],
        *embedded
    );
    // The corpus font has no name table: the family is the resource's name
    // without its extension, as the editor names a font file it imports,
    // and its head table says regular.
    let document = output(&converted(without_fonts.as_bytes()));
    let fonts: Vec<(&Value, &Value, &Value, &Value)> = list(&document, "fonts")
        .iter()
        .map(|font| {
            (
                &font["id"],
                &font["family"],
                &font["weight"],
                &font["style"],
            )
        })
        .collect();
    assert_eq!(
        fonts,
        [
            (
                &json!("bitmap-8x8"),
                &json!("Built-in 8x8"),
                &json!(400),
                &json!("normal")
            ),
            (
                &json!("font-demo"),
                &json!("Corpus Demo 400 normal"),
                &json!(400),
                &json!("normal")
            ),
            (
                &json!("font-demo-italic"),
                &json!("Corpus Demo 400 italic"),
                &json!(400),
                &json!("normal")
            ),
        ]
    );
    // Without a name either, the family is the resource's id.
    let input = without_member(&without_fonts, "resourceNames");
    let document = output(&converted(input.as_bytes()));
    assert_eq!(list(&document, "fonts")[1]["family"], json!("font-demo"));
    assert_eq!(
        list(&document, "fonts")[2]["family"],
        json!("font-demo-italic")
    );
}

/// `text` without the one member named `key`, its value an array or an
/// object, and the comma after it; the rest keeps its bytes.
fn without_member(text: &str, key: &str) -> String {
    let name = format!("\"{key}\": ");
    assert_eq!(text.matches(&name).count(), 1, "{key}");
    let start = text.find(&name).unwrap();
    let mut depth = 0;
    let mut in_string = false;
    let mut escaped = false;
    let mut end = start + name.len();
    for (offset, byte) in text[end..].bytes().enumerate() {
        match (in_string, escaped, byte) {
            (true, true, _) => escaped = false,
            (true, false, b'\\') => escaped = true,
            (true, false, b'"') => in_string = false,
            (false, _, b'"') => in_string = true,
            (false, _, b'[' | b'{') => depth += 1,
            (false, _, b']' | b'}') => {
                depth -= 1;
                if depth == 0 {
                    end += offset + 1;
                    break;
                }
            }
            _ => {}
        }
    }
    let rest = text[end..].trim_start();
    let rest = rest.strip_prefix(',').expect("a member follows");
    format!("{}{}", &text[..start], rest.trim_start())
}

#[test]
fn a_run_in_another_face_names_its_font() {
    let (_, document) = corpus_document("text");
    // The element embeds font-demo; its second run is in the bitmap face and
    // its third in the italic face.
    assert_eq!(
        story(&document, "runs"),
        &json!({"id": "runs", "text": "AA plain AA",
        "defaults": {"font": "font-demo", "size": 4000, "align": "left",
                     "lineHeight": 1200},
        "runs": [
            {"text": "AA", "size": 6000, "color": "#333333"},
            {"text": " plain ", "font": BITMAP_FONT},
            {"text": "AA", "font": "font-demo-italic", "italic": true,
             "underline": true, "letterSpacing": 300}
        ]})
    );
    // One font used by two runs of a bitmap story.
    let (_, document) = corpus_document("resources");
    assert_eq!(
        story(&document, "shared-face")["runs"],
        json!([
            {"text": "AA", "font": "font-library", "size": 5000},
            {"text": ", "},
            {"text": "AA", "font": "font-library", "size": 6000}
        ])
    );
    assert_eq!(list(&document, "fonts").len(), 2);
}

// T5, T6: character and paragraph settings.

#[test]
fn settings_are_story_defaults_in_micrometres_and_hex() {
    let (_, document) = corpus_document("text");
    assert_eq!(
        story(&document, "bottom-right")["defaults"],
        json!({"font": BITMAP_FONT, "size": 3000, "align": "right", "lineHeight": 1200,
               "color": "#404040"})
    );
    assert_eq!(
        story(&document, "auto-height")["defaults"],
        json!({"font": BITMAP_FONT, "size": 3000, "align": "left", "lineHeight": 1200,
               "letterSpacing": 250})
    );
    assert_eq!(
        story(&document, "middle-center")["defaults"],
        json!({"font": BITMAP_FONT, "size": 3000, "align": "center", "lineHeight": 1500})
    );
    // Run colours as sdkColour writes them for the SDK: a name, rgba() with
    // its alpha dropped as it printed, and short hex.
    let (_, document) = corpus_document("colours");
    assert_eq!(
        story(&document, "run-colours")["runs"],
        json!([
            {"text": "navy", "color": "#000080"},
            {"text": " rgba ", "color": "#000000"},
            {"text": "short", "color": "#333333"}
        ])
    );
}

#[test]
fn every_story_has_the_line_height_the_editor_prints_with() {
    // The four known files: two with lineHeightPermille 1200, two without,
    // which the editor shows and prints at its default, 1.2.
    for name in KNOWN {
        let v5: Value = serde_json::from_slice(&corpus_file(name)).unwrap();
        let without = v5["elements"].as_array().unwrap().iter().any(|element| {
            element["type"] == json!("text") && element.get("lineHeightPermille").is_none()
        });
        assert_eq!(
            without,
            matches!(name, "product-label" | "sdk-v5-text"),
            "{name}"
        );
        let (_, document) = corpus_document(name);
        for story in list(&document, "stories") {
            assert_eq!(story["defaults"]["lineHeight"], json!(1200), "{name}");
        }
    }
    // Without lineHeightPermille in the file, the editor state's lineHeight.
    let input = edited("text", |value| {
        v5_element(value, "top-left")
            .as_object_mut()
            .unwrap()
            .remove("lineHeightPermille");
        state(value)["elements"]["top-left"]["lineHeight"] = json!(1.5);
    });
    let document = output(&converted(&input));
    assert_eq!(
        story(&document, "top-left")["defaults"]["lineHeight"],
        json!(1500)
    );
    // Rounded as Math.round rounds it, half up: 1.0625 is 1062.5 permille.
    let input = edited("text", |value| {
        v5_element(value, "top-left")
            .as_object_mut()
            .unwrap()
            .remove("lineHeightPermille");
        state(value)["elements"]["top-left"]["lineHeight"] = json!(1.0625);
    });
    let document = output(&converted(&input));
    assert_eq!(
        story(&document, "top-left")["defaults"]["lineHeight"],
        json!(1063)
    );
    // A line height the editor would print outside v6's range is refused.
    let input = edited("text", |value| {
        v5_element(value, "top-left")
            .as_object_mut()
            .unwrap()
            .remove("lineHeightPermille");
        state(value)["elements"]["top-left"]["lineHeight"] = json!(0.05);
    });
    assert_eq!(
        convert(&input, &options()),
        Err(Refusal::NotRepresentable(
            "the line height of the text \"top-left\" is 50 permille, outside the v6 range 100 \
             to 10000"
                .to_owned()
        ))
    );
}

#[test]
fn text_v6_cannot_hold_is_refused() {
    let input = edited("sdk-v5-text", |value| {
        value["elements"][0]["fontSize"] = json!(100_000_001);
    });
    assert!(matches!(
        convert(&input, &options()),
        Err(Refusal::NotRepresentable(message))
            if message == "the size of the text \"text-1\" is 100000001 micrometres, outside \
                           the v6 range 1 to 100000000"
    ));
    let input = edited("sdk-v5-text", |value| {
        value["elements"][0]["text"] = json!("x".repeat(1_000_001));
    });
    assert!(matches!(
        convert(&input, &options()),
        Err(Refusal::NotRepresentable(message))
            if message == "the text \"text-1\" has 1000001 characters, more than the 1000000 a \
                           v6 story holds"
    ));
}

// T7: the frame's fields (the rest of the frame is E1-14's).

#[test]
fn overflow_and_vertical_alignment_stay_on_the_frame() {
    let (_, document) = corpus_document("text");
    for (id, overflow, align) in [
        ("top-left", "no-wrap", "top"),
        ("middle-center", "word-wrap", "middle"),
        ("bottom-right", "clip", "bottom"),
        ("shrink", "shrink-to-fit", "top"),
        ("auto-height", "auto-height", "top"),
    ] {
        let frame = element(&document, id);
        assert_eq!(
            (&frame["overflow"], &frame["verticalAlign"]),
            (&json!(overflow), &json!(align)),
            "{id}"
        );
    }
}

// T8: text paths.

#[test]
fn a_text_path_on_a_path_is_the_frames_path_in_permille() {
    let (conversion, document) = corpus_document("text");
    assert_eq!(
        element(&document, "on-path")["path"],
        json!({"element": "baseline", "offset": 250})
    );
    assert_eq!(element(&document, "baseline")["type"], json!("path"));
    // The rectangle is no path: dropped and reported.
    assert!(element(&document, "on-rectangle").get("path").is_none());
    assert_eq!(
        notices(&conversion, NoticeCode::TextPathDropped),
        [(
            Some(11),
            "The text path names \"frame\", which is a rectangle, not a path of the page; it is \
             dropped. The editor showed and exported this text straight, as it shows text \
             without a path, and thermal printing never set text on a path."
        )]
    );
    // Offsets half away from zero, 0 to 1000; none is 0.
    for (offset, permille) in [
        (json!(12.25), 123),
        (json!(99.96), 1000),
        (json!(100), 1000),
    ] {
        let input = edited("text", |value| {
            state(value)["elements"]["on-path"]["textPathOffset"] = offset.clone();
        });
        let document = output(&converted(&input));
        assert_eq!(
            element(&document, "on-path")["path"]["offset"],
            json!(permille)
        );
    }
    let input = edited("text", |value| {
        state(value)["elements"]["on-path"]
            .as_object_mut()
            .unwrap()
            .remove("textPathOffset");
    });
    let document = output(&converted(&input));
    assert_eq!(element(&document, "on-path")["path"]["offset"], json!(0));
}

#[test]
fn a_text_path_naming_nothing_is_dropped() {
    let input = edited("text", |value| {
        state(value)["elements"]["on-path"]["textPathId"] = json!("gone");
    });
    let conversion = converted(&input);
    assert!(
        element(&output(&conversion), "on-path")
            .get("path")
            .is_none()
    );
    let found = notices(&conversion, NoticeCode::TextPathDropped);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].0, Some(9));
    assert!(
        found[0]
            .1
            .starts_with("The text path names \"gone\", which is no element of the file,"),
        "{}",
        found[0].1
    );
    // An empty id names nothing, for the editor too: nothing to report.
    let input = edited("text", |value| {
        state(value)["elements"]["on-path"]["textPathId"] = json!("");
    });
    let conversion = converted(&input);
    assert!(
        element(&output(&conversion), "on-path")
            .get("path")
            .is_none()
    );
    assert_eq!(notices(&conversion, NoticeCode::TextPathDropped).len(), 1);
}

#[test]
fn a_text_path_follows_the_paths_replaced_id() {
    let input = edited("text", |value| {
        v5_element(value, "baseline")["id"] = json!("base line");
        let state = state(value);
        let entry = state["elements"]["baseline"].take();
        state["elements"]["base line"] = entry;
        state["elements"]["on-path"]["textPathId"] = json!("base line");
    });
    let document = output(&converted(&input));
    assert_eq!(
        element(&document, "on-path")["path"]["element"],
        json!(v6_id("base line"))
    );
}

// The font of outlined text.

#[test]
fn outlined_text_names_the_font_it_was_outlined_in() {
    let (_, document) = corpus_document("shapes-drawn");
    assert_eq!(
        element(&document, "outlined-text")["outlinedText"],
        json!({"text": "A", "font": "font-demo"})
    );
    assert_eq!(
        list(&document, "fonts"),
        [
            json!({"id": "font-demo", "family": "Corpus Demo", "weight": 400, "style": "normal",
                "source": {"resource":
                    "cb40a3b0aed56dbd2465355ff5ac53ea5e6b567877132844d8f780fd600bdade"}})
        ]
    );
    // A resource neither the file nor the editor state has: no font.
    let input = edited("shapes-drawn", |value| {
        state(value)["elements"]["outlined-text"]["fallback"]["sourceFontResourceId"] =
            json!("gone");
    });
    let document = output(&converted(&input));
    assert_eq!(
        element(&document, "outlined-text")["outlinedText"],
        json!({"text": "A"})
    );
    assert!(document.get("fonts").is_none());
}

#[test]
fn a_face_only_the_editor_state_holds_is_named_by_the_sha256_of_its_bytes() {
    // The editor prints `top-left` in a face the state's `fonts` holds and
    // the file's resources do not: it matches the family the element shows
    // (`textFontId`) and `sdkDocument` adds it to the print resources.
    let face = font_file(&[(b"name", name_table(&[(3, 1, 0x0409, 1, "State Face")]))]);
    let hash = format!("{:x}", Sha256::digest(&face));
    for (stated, what) in [
        (hash.clone(), "the right SHA-256"),
        ("0".repeat(64), "a wrong SHA-256"),
        ("not a hash".to_owned(), "no SHA-256 at all"),
    ] {
        let input = edited("text", |value| {
            let state = state(value);
            state["fonts"].as_array_mut().unwrap().push(json!({
                "id": "state-only",
                "name": "State Face.ttf",
                "mimeType": "font/ttf",
                "sha256": stated,
                "data": base64(&face),
                "family": "State Face",
                "weight": 400,
                "style": "normal"
            }));
            state["elements"]["top-left"]["fontFamily"] = json!("State Face");
        });
        let conversion = converted(&input);
        let document = output(&conversion);
        let own = &story(&document, "top-left")["defaults"]["font"];
        assert_eq!(
            font(&document, own),
            &json!({"id": "state-only", "family": "State Face", "weight": 400,
                    "style": "normal", "source": {"resource": hash}}),
            "{what}"
        );
        // Nothing to report but the two corpus faces with the same bytes
        // (E1-15): the editor printed it in that face.
        assert_eq!(
            conversion
                .report
                .notices
                .iter()
                .map(|notice| notice.code)
                .collect::<Vec<_>>(),
            [NoticeCode::ResourceMerged, NoticeCode::TextPathDropped],
            "{what}"
        );
    }
}

// Font files for the name table test, enough to describe a face.

fn font_file(tables: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut bytes = vec![0, 1, 0, 0];
    bytes.extend(u16::try_from(tables.len()).unwrap().to_be_bytes());
    bytes.extend([0; 6]);
    let mut offset = 12 + 16 * tables.len();
    let mut data: Vec<u8> = Vec::new();
    for (tag, table) in tables {
        bytes.extend(*tag);
        bytes.extend([0; 4]);
        bytes.extend(u32::try_from(offset).unwrap().to_be_bytes());
        bytes.extend(u32::try_from(table.len()).unwrap().to_be_bytes());
        data.extend(table);
        offset += table.len();
    }
    bytes.extend(data);
    bytes
}

fn name_table(records: &[(u16, u16, u16, u16, &str)]) -> Vec<u8> {
    let mut strings = Vec::new();
    let mut table = Vec::new();
    table.extend(0u16.to_be_bytes());
    table.extend(u16::try_from(records.len()).unwrap().to_be_bytes());
    table.extend(u16::try_from(6 + 12 * records.len()).unwrap().to_be_bytes());
    for (platform, encoding, language, id, text) in records {
        let encoded: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for value in [
            *platform,
            *encoding,
            *language,
            *id,
            u16::try_from(encoded.len()).unwrap(),
            u16::try_from(strings.len()).unwrap(),
        ] {
            table.extend(value.to_be_bytes());
        }
        strings.extend(encoded);
    }
    table.extend(strings);
    table
}

fn os2_table(weight: u16, selection: u16) -> Vec<u8> {
    let mut table = vec![0; 64];
    table[4..6].copy_from_slice(&weight.to_be_bytes());
    table[62..64].copy_from_slice(&selection.to_be_bytes());
    table
}

/// Standard base64 with padding.
fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let value = chunk.iter().enumerate().fold(0u32, |value, (index, byte)| {
            value | u32::from(*byte) << (16 - 8 * index)
        });
        for index in 0..4 {
            if index <= chunk.len() {
                text.push(char::from(
                    DIGITS[(value >> (18 - 6 * index) & 63) as usize],
                ));
            } else {
                text.push('=');
            }
        }
    }
    text
}
