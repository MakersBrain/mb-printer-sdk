// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `convert-v5` command: a single file, a folder, refusals and usage
//! errors, and the same bytes from two runs at different times.
//!
//! The converter never reads the clock (`tests/no_clock.rs` checks the
//! source). These tests run the command twice, more than a second apart and
//! with different time zones and locales, and compare every byte.

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::thread::sleep;
use std::time::Duration;

use support::{corpus, fixtures};

const CONVERTED_AT: &str = "2026-12-21T12:00:00Z";

fn command() -> Command {
    Command::new(env!("CARGO_BIN_EXE_convert-v5"))
}

/// A fresh, empty folder for one test.
fn scratch(test: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("convert-v5-cli")
        .join(test);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

/// Every file of `folder`, by name, with its bytes.
fn files(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().into_string().unwrap(),
                fs::read(entry.path()).unwrap(),
            )
        })
        .collect();
    files.sort();
    files
}

#[test]
fn a_folder_converts_the_same_bytes_on_two_runs() {
    let folder = scratch("folder");
    let mut runs = Vec::new();
    for (run, (zone, locale)) in [("UTC", "C"), ("Pacific/Kiritimati", "fr_FR.UTF-8")]
        .into_iter()
        .enumerate()
    {
        let out = folder.join(format!("run-{run}"));
        let output = command()
            .arg(fixtures("v5"))
            .args(["-o".as_ref(), out.as_os_str()])
            .args(["--converted-at", CONVERTED_AT])
            .env("TZ", zone)
            .env("LC_ALL", locale)
            .env("SOURCE_DATE_EPOCH", format!("{}", 1_700_000_000 + run))
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", stderr(&output));
        assert!(stderr(&output).contains("convert-v5: 18 of 18 files converted"));
        runs.push(files(&out));
        sleep(Duration::from_millis(1100));
    }
    assert_eq!(runs[0], runs[1]);
    let names: Vec<&str> = runs[0].iter().map(|(name, _)| name.as_str()).collect();
    let mut expected = Vec::new();
    for name in corpus() {
        expected.push(format!("{name}.mbs.json"));
        expected.push(format!("{name}.report.json"));
    }
    expected.sort();
    assert_eq!(names, expected);
    // The command writes what the library converts.
    for name in corpus() {
        let input = fs::read(fixtures("v5").join(format!("{name}.mbs.json"))).unwrap();
        let options = convert_v5::Options {
            converted_at: Some(CONVERTED_AT.parse().unwrap()),
        };
        let conversion = convert_v5::convert(&input, &options).unwrap();
        let written = |file: String| &runs[0].iter().find(|(n, _)| *n == file).unwrap().1;
        assert_eq!(
            *written(format!("{name}.mbs.json")),
            conversion.document_json()
        );
        assert_eq!(
            *written(format!("{name}.report.json")),
            conversion.report_json()
        );
    }
}

#[test]
fn a_folder_without_converted_at_converts_all_but_the_files_needing_a_time() {
    let out = scratch("folder-no-time");
    let output = command()
        .arg(fixtures("v5"))
        .args(["-o".as_ref(), out.as_os_str()])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let text = stderr(&output);
    assert!(
        text.contains("convert-v5: 16 of 18 files converted"),
        "{text}"
    );
    for name in ["product-label", "sdk-v5-text"] {
        assert!(
            text.contains(&format!(
                "{name}.mbs.json: refused: the file has no RFC 3339 createdAt and modifiedAt in \
                 its editor state, so the time must come from --converted-at, which was not given"
            )),
            "{text}"
        );
        assert!(!out.join(format!("{name}.mbs.json")).exists());
    }
    assert_eq!(files(&out).len(), 32);
}

#[test]
fn a_single_file_with_its_report() {
    let folder = scratch("single");
    let input = fixtures("v5").join("product-label.mbs.json");
    let mut outputs = Vec::new();
    for run in 0..2 {
        let document = folder.join(format!("label-{run}.mbs.json"));
        let report = folder.join(format!("label-{run}.report.json"));
        let output = command()
            .arg(&input)
            .args(["-o".as_ref(), document.as_os_str()])
            .args(["--report".as_ref(), report.as_os_str()])
            .arg(format!("--converted-at={CONVERTED_AT}"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", stderr(&output));
        assert!(stderr(&output).contains("(3 notices)"));
        outputs.push((fs::read(document).unwrap(), fs::read(report).unwrap()));
        sleep(Duration::from_millis(1100));
    }
    assert_eq!(outputs[0], outputs[1]);
    // Without a report, only the document is written.
    let document = folder.join("alone.mbs.json");
    let output = command()
        .arg(&input)
        .args(["--output".as_ref(), document.as_os_str()])
        .args(["--converted-at", CONVERTED_AT])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(fs::read(&document).unwrap(), outputs[0].0);
    assert_eq!(files(&folder).len(), 5);
}

#[test]
fn the_finished_converter_does_not_warn() {
    assert!(convert_v5::UNMAPPED.is_empty());
    let folder = scratch("finished");
    let output = command()
        .arg(fixtures("v5").join("text.mbs.json"))
        .args(["-o".as_ref(), folder.join("text.mbs.json").as_os_str()])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stderr = stderr(&output);
    assert!(!stderr.contains("warning"), "{stderr}");
    assert!(stderr.starts_with("convert-v5: "), "{stderr}");
}

#[test]
fn a_refused_file_writes_nothing() {
    let folder = scratch("refused");
    let document = folder.join("v4.mbs.json");
    let output = command()
        .arg(support::repository().join("fixtures/v4/valid/all-elements.json"))
        .args(["-o".as_ref(), document.as_os_str()])
        .args(["--converted-at", CONVERTED_AT])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains(
            "refused: convert-v5 reads version 5 files only, and this file has version 4"
        )
    );
    assert!(!document.exists());
}

#[test]
fn usage_errors_exit_with_2() {
    let folder = scratch("usage");
    let input = fixtures("v5").join("text.mbs.json");
    let copy = folder.join("text.mbs.json");
    fs::copy(&input, &copy).unwrap();
    let out = folder.join("out.mbs.json");
    let cases: Vec<(Vec<&std::ffi::OsStr>, &str)> = vec![
        (vec![], "give an input file or folder"),
        (vec![input.as_os_str()], "give the output with -o"),
        (vec!["--frobnicate".as_ref()], "unknown option --frobnicate"),
        (vec![input.as_os_str(), "-o".as_ref()], "-o needs a value"),
        (
            vec![input.as_os_str(), input.as_os_str()],
            "give one input file or folder",
        ),
        (
            vec![
                input.as_os_str(),
                "-o".as_ref(),
                out.as_os_str(),
                "-o".as_ref(),
                out.as_os_str(),
            ],
            "-o is given twice",
        ),
        (
            vec![
                input.as_os_str(),
                "-o".as_ref(),
                out.as_os_str(),
                "--converted-at".as_ref(),
                "today".as_ref(),
            ],
            "--converted-at must be an RFC 3339 date-time",
        ),
        (
            vec![copy.as_os_str(), "-o".as_ref(), copy.as_os_str()],
            "the output or the report would overwrite the input",
        ),
        (
            vec![
                copy.as_os_str(),
                "-o".as_ref(),
                out.as_os_str(),
                "--report".as_ref(),
                out.as_os_str(),
            ],
            "the output and the report are the same file",
        ),
        (
            vec![folder.as_os_str(), "-o".as_ref(), folder.as_os_str()],
            "the output folder is the input folder",
        ),
        (
            vec![
                folder.as_os_str(),
                "-o".as_ref(),
                out.as_os_str(),
                "--report".as_ref(),
                out.as_os_str(),
            ],
            "--report is for a single file",
        ),
    ];
    for (arguments, message) in cases {
        let output = command().args(&arguments).output().unwrap();
        assert_eq!(
            output.status.code(),
            Some(2),
            "{arguments:?}: {}",
            stderr(&output)
        );
        assert!(
            stderr(&output).contains(message),
            "{arguments:?}: {}",
            stderr(&output)
        );
    }
    assert_eq!(fs::read(&copy).unwrap(), fs::read(&input).unwrap());
    assert!(!out.exists());
    let help = command().arg("--help").output().unwrap();
    assert!(help.status.success());
    assert!(
        String::from_utf8(help.stdout)
            .unwrap()
            .starts_with("usage: convert-v5 ")
    );
}

/// Two spellings of the same file are the same file: `./out.json` and
/// `out.json`, a path through `..`, and the input under another name.
#[test]
fn clashes_are_found_whatever_the_spelling() {
    let folder = scratch("spelling");
    fs::create_dir(folder.join("sub")).unwrap();
    let input = fixtures("v5").join("text.mbs.json");
    fs::copy(&input, folder.join("text.mbs.json")).unwrap();
    let cases: &[(&[&str], &str)] = &[
        (
            &["text.mbs.json", "-o", "out.json", "--report", "./out.json"],
            "the output and the report are the same file",
        ),
        (
            &[
                "text.mbs.json",
                "-o",
                "sub/../out.json",
                "--report",
                "out.json",
            ],
            "the output and the report are the same file",
        ),
        (
            &["text.mbs.json", "-o", "./text.mbs.json"],
            "the output or the report would overwrite the input",
        ),
        (
            &[
                "./text.mbs.json",
                "-o",
                "out.json",
                "--report",
                "sub/../text.mbs.json",
            ],
            "the output or the report would overwrite the input",
        ),
        (&[".", "-o", "./"], "the output folder is the input folder"),
    ];
    for (arguments, message) in cases {
        let output = command()
            .current_dir(&folder)
            .args(*arguments)
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(2),
            "{arguments:?}: {}",
            stderr(&output)
        );
        assert!(
            stderr(&output).contains(message),
            "{arguments:?}: {}",
            stderr(&output)
        );
    }
    assert!(!folder.join("out.json").exists());
    assert_eq!(
        fs::read(folder.join("text.mbs.json")).unwrap(),
        fs::read(&input).unwrap()
    );
}
