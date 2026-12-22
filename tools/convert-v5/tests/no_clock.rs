// SPDX-License-Identifier: AGPL-3.0-or-later
//! The converter never reads the clock (story E1-12): no source file names a
//! clock or a time crate, and the crate depends on none. Its only times are
//! those of the file and `--converted-at`.

use std::fs;
use std::path::Path;

/// Names that read the clock, or crates that do.
const CLOCK: &[&str] = &[
    "SystemTime",
    "Instant",
    "UNIX_EPOCH",
    "std::time",
    "chrono",
    "jiff",
    "time::",
    "now()",
    "Date::",
    "Utc",
    "Local",
];

/// Time crates the converter must not depend on.
const TIME_CRATES: &[&str] = &["chrono", "time", "jiff", "humantime"];

#[test]
fn the_source_names_no_clock() {
    let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    let mut files = Vec::new();
    // Every file of src/, in its subfolders too.
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                files.push(path);
            }
        }
    }
    let mut checked = 0;
    for path in files {
        let text = fs::read_to_string(&path).unwrap();
        for name in CLOCK {
            assert!(
                !text.contains(name),
                "{} names {name}: the converter must not read the clock",
                path.display()
            );
        }
        checked += 1;
    }
    assert!(checked >= 10, "src/ holds {checked} files");
}

#[test]
fn the_crate_depends_on_no_time_crate() {
    let manifest =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    for line in manifest.lines() {
        let name = line.split(['=', '.', ' ']).next().unwrap_or_default();
        assert!(
            !TIME_CRATES.contains(&name),
            "Cargo.toml depends on {name}: the converter must not read the clock"
        );
    }
}
