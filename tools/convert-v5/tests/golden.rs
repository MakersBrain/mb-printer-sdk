// SPDX-License-Identifier: AGPL-3.0-or-later
//! Story E1-18: the converted document and report of every corpus file,
//! committed as `fixtures/expected/<name>.mbs.json` and
//! `<name>.report.json`, and the four known files' copies in the
//! repository's `fixtures/v6/converted/`, which stay after the converter is
//! deleted.
//!
//! The golden files are what the command writes for the corpus folder with
//! `--converted-at 2026-12-21T12:00:00Z`. The test runs the command twice and
//! compares every byte with them and with each other. After an intended
//! change to the converter or the corpus, rewrite them, the copies in
//! `fixtures/v6/converted/` and the crate's mirror of those with
//!
//! ```sh
//! UPDATE_CONVERTED=1 cargo test -p convert-v5 --test golden
//! ```
//!
//! and review the diff: every changed byte is a change to what E3 writes.

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use convert_v5::{NoticeCode, Report};
use serde_json::Value;
use support::{
    assert_canonical_text, assert_keys_sorted, assert_valid, corpus, fixtures, repository,
};

/// The time given to the command for the goldens. Only `product-label` and
/// `sdk-v5-text`, which have no editor state, use it.
const CONVERTED_AT: &str = "2026-12-21T12:00:00Z";

/// Set to rewrite the golden files instead of comparing.
const UPDATE: &str = "UPDATE_CONVERTED";

/// The four known v5 files of Appendix A, which E3 converts.
const KNOWN: [&str; 4] = [
    "atelier-products",
    "example-label",
    "product-label",
    "sdk-v5-text",
];

/// The files of one corpus file that the command writes.
const OUTPUTS: [&str; 2] = ["mbs.json", "report.json"];

/// The copies of the four known files: the repository's, which outlives the
/// converter, and mb-studio-render's mirror of it, which CI keeps identical.
fn converted_folders() -> [PathBuf; 2] {
    [
        repository().join("fixtures/v6/converted"),
        repository().join("crates/mb-studio-render/fixtures/v6/converted"),
    ]
}

/// Runs the command over the corpus folder into a fresh folder and returns
/// that folder.
fn run(name: &str) -> PathBuf {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("convert-v5-golden")
        .join(name);
    let _ = fs::remove_dir_all(&out);
    let output = Command::new(env!("CARGO_BIN_EXE_convert-v5"))
        .arg(fixtures("v5"))
        .args(["-o".as_ref(), out.as_os_str()])
        .args(["--converted-at", CONVERTED_AT])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(
        stderr.contains("convert-v5: 18 of 18 files converted"),
        "{stderr}"
    );
    out
}

/// `path` as it is shown: its components joined again, without the empty
/// ones a padded `CARGO_MANIFEST_DIR` can hold.
fn shown(path: &Path) -> String {
    path.components().collect::<PathBuf>().display().to_string()
}

/// Where `actual` first differs from the golden file at `expected`, line by
/// line, with the command that shows the whole difference.
fn difference(expected: &Path, actual: &Path) -> String {
    let Ok(golden) = fs::read(expected) else {
        return format!("{} is missing", shown(expected));
    };
    let written = fs::read(actual).unwrap();
    let golden = String::from_utf8_lossy(&golden);
    let written = String::from_utf8_lossy(&written);
    let mut golden_lines = golden.lines();
    let mut written_lines = written.lines();
    let mut line = 1;
    let (was, now) = loop {
        match (golden_lines.next(), written_lines.next()) {
            (Some(a), Some(b)) if a == b => line += 1,
            (a, b) => break (a, b),
        }
    };
    let show = |text: Option<&str>| match text {
        // Long lines (base64) are cut, so the hint stays readable.
        Some(text) => format!("{:?}", text.chars().take(160).collect::<String>()),
        None => "(end of file)".to_owned(),
    };
    format!(
        "{} differs from what the converter writes, first at line {line}:\n  golden: {}\n  now:    {}\n  \
         diff -u {} {}",
        shown(expected),
        show(was),
        show(now),
        shown(expected),
        shown(actual),
    )
}

/// Where the output of one corpus file goes: its golden file, and for a
/// known file its two copies.
fn targets(file: &str, name: &str) -> Vec<PathBuf> {
    let mut targets = vec![fixtures("expected").join(file)];
    if KNOWN.contains(&name) {
        targets.extend(converted_folders().map(|folder| folder.join(file)));
    }
    targets
}

/// With `UPDATE_CONVERTED` set, rewrites every golden file and copy, and the
/// known files' thermal records in `fixtures/v6/converted/`, once, before
/// any test of this file reads them; every test calls it first. Without it,
/// does nothing.
fn update_once() {
    static UPDATED: OnceLock<()> = OnceLock::new();
    if std::env::var_os(UPDATE).is_none() {
        return;
    }
    UPDATED.get_or_init(|| {
        let out = run("update");
        for name in corpus() {
            for suffix in OUTPUTS {
                let file = format!("{name}.{suffix}");
                let written = fs::read(out.join(&file)).unwrap();
                for target in targets(&file, &name) {
                    fs::create_dir_all(target.parent().unwrap()).unwrap();
                    fs::write(&target, &written).unwrap();
                }
            }
        }
        for folder in converted_folders() {
            for name in KNOWN {
                let file = format!("{name}.thermal.json");
                fs::copy(fixtures("expected").join(&file), folder.join(&file)).unwrap();
            }
        }
    });
}

#[test]
fn the_goldens_are_what_the_command_writes_on_every_run() {
    update_once();
    let first = run("run-0");
    let second = run("run-1");
    let mut problems = Vec::new();
    for name in corpus() {
        for suffix in OUTPUTS {
            let file = format!("{name}.{suffix}");
            let written = fs::read(first.join(&file)).unwrap();
            assert_eq!(
                written,
                fs::read(second.join(&file)).unwrap(),
                "{file} differs between two runs"
            );
            for target in targets(&file, &name) {
                if fs::read(&target).ok().as_ref() != Some(&written) {
                    problems.push(difference(&target, &first.join(&file)));
                }
            }
        }
    }
    assert!(
        problems.is_empty(),
        "{}\n\nIf the change is intended, rewrite the goldens with\n  {UPDATE}=1 cargo test -p \
         convert-v5 --test golden\nand review the diff.",
        problems.join("\n\n")
    );
}

/// The golden documents and reports, by corpus name.
fn golden(name: &str, suffix: &str) -> Vec<u8> {
    let path = fixtures("expected").join(format!("{name}.{suffix}"));
    fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[test]
fn every_golden_document_is_valid_v6_in_the_canonical_form() {
    update_once();
    for name in corpus() {
        let document = golden(&name, "mbs.json");
        assert_valid(&document);
        for bytes in [&document, &golden(&name, "report.json")] {
            assert_canonical_text(bytes);
            assert_keys_sorted(bytes);
        }
    }
}

/// Every string of a JSON value, keys included, but the resources' base64,
/// whose letters can spell anything.
fn strings<'a>(value: &'a Value, out: &mut Vec<&'a str>) {
    match value {
        Value::String(text) => out.push(text),
        Value::Array(items) => items.iter().for_each(|item| strings(item, out)),
        Value::Object(members) => {
            for (key, item) in members {
                out.push(key);
                if key != "dataBase64" {
                    strings(item, out);
                }
            }
        }
        _ => {}
    }
}

/// The words that mark a value the converter stood in for. They are matched
/// as whole words, case aside, so that "todos" or "Unmappedness" pass.
const PLACEHOLDER_WORDS: [&str; 4] = ["unmapped", "placeholder", "todo", "fixme"];

/// Whether `text` holds a placeholder: the `convert-v5.` namespace of the
/// markers, such as `convert-v5.unmapped-paint`, or one of
/// [`PLACEHOLDER_WORDS`] as a word.
fn placeholder(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    if lower.contains("convert-v5") {
        return Some("convert-v5".to_owned());
    }
    lower
        .split(|c: char| !c.is_alphanumeric())
        .find(|word| PLACEHOLDER_WORDS.contains(word))
        .map(str::to_owned)
}

#[test]
fn the_placeholder_check_matches_whole_words() {
    assert_eq!(
        placeholder("convert-v5.unmapped-paint").as_deref(),
        Some("convert-v5")
    );
    assert_eq!(placeholder("a TODO here").as_deref(), Some("todo"));
    assert_eq!(placeholder("unmapped-paint").as_deref(), Some("unmapped"));
    assert_eq!(placeholder("my todos, fixmes and placeholders"), None);
}

/// No output holds a marker the converter wrote while stories were missing,
/// such as the swatch `convert-v5.unmapped-paint` that E1-14 gave line
/// strokes until E1-15, or any other text that stands in for a value.
#[test]
fn no_output_holds_a_placeholder() {
    update_once();
    for name in corpus() {
        for suffix in OUTPUTS {
            let value: Value = serde_json::from_slice(&golden(&name, suffix)).unwrap();
            let mut found = Vec::new();
            strings(&value, &mut found);
            for text in found {
                assert_eq!(placeholder(text), None, "{name}.{suffix} holds {text:?}");
            }
        }
    }
}

/// The notices of a golden report, as (code, element, message).
fn notices(name: &str) -> Vec<(NoticeCode, Option<usize>, String)> {
    let report: Report = serde_json::from_slice(&golden(name, "report.json")).unwrap();
    report
        .notices
        .into_iter()
        .map(|notice| (notice.code, notice.element, notice.message))
        .collect()
}

/// The reports of the two Sheets templates hold only one `font.bitmap` for
/// each text the editor showed in DejaVu Sans: no view state is dropped,
/// because neither shows the cut line. The two files without editor state
/// get a derived id and the `--converted-at` times.
#[test]
fn the_known_files_report_every_lossy_step() {
    update_once();
    let bitmap = "Text of this frame has no font resource, so it prints in the SDK's built-in \
                  8x8 bitmap face, but the editor showed it in \"DejaVu Sans\"; it gets the font \
                  bitmap-8x8, the face it prints in, which the editor will show too.";
    for (name, texts) in [("atelier-products", 1..4), ("example-label", 1..5)] {
        let expected: Vec<_> = texts
            .map(|element| (NoticeCode::FontBitmap, Some(element), bitmap.to_owned()))
            .collect();
        assert_eq!(notices(name), expected, "{name}");
    }
    for (name, id) in [
        ("product-label", "v5-ee2236027210eaa83227a4cd6ab5ce05"),
        ("sdk-v5-text", "v5-9d6165846154cd0b54435510ad5ff43b"),
    ] {
        assert_eq!(
            notices(name),
            [
                (
                    NoticeCode::DocumentIdDerived,
                    None,
                    format!(
                        "The file has no editor id; the id is {id}, from the SHA-256 of the \
                         file's bytes, and a Sheets template that refers to the id the editor \
                         invented for it must be picked again."
                    )
                ),
                (
                    NoticeCode::DocumentTimeAssumed,
                    None,
                    format!(
                        "The file has no editor createdAt; createdAt is the --converted-at \
                         time, {CONVERTED_AT}."
                    )
                ),
                (
                    NoticeCode::DocumentTimeAssumed,
                    None,
                    format!(
                        "The file has no editor modifiedAt; modifiedAt is the --converted-at \
                         time, {CONVERTED_AT}."
                    )
                ),
            ],
            "{name}"
        );
    }
}

/// `fixtures/v6/converted/` holds the four known files' documents, reports
/// and thermal records, and its README; its thermal records are those of
/// `fixtures/expected/`, which `UPDATE_CONVERTED` copies there again.
#[test]
fn the_known_files_are_copied_with_their_thermal_records() {
    update_once();
    let mut expected = vec!["README.md".to_owned()];
    for name in KNOWN {
        for suffix in ["mbs.json", "report.json", "thermal.json"] {
            expected.push(format!("{name}.{suffix}"));
        }
    }
    expected.sort();
    for folder in converted_folders() {
        let mut files: Vec<String> = fs::read_dir(&folder)
            .unwrap_or_else(|error| panic!("{}: {error}", folder.display()))
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        files.sort();
        assert_eq!(files, expected, "{}", folder.display());
        for name in KNOWN {
            let file = format!("{name}.thermal.json");
            assert_eq!(
                fs::read(folder.join(&file)).unwrap(),
                fs::read(fixtures("expected").join(&file)).unwrap(),
                "{} differs from fixtures/expected/{file}; copy it again",
                folder.join(&file).display()
            );
        }
    }
}
