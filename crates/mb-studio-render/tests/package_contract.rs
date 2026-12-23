// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `.mbs` package contract, `schema/studio-package.md`, checked by its
//! reference reader against the fixtures in `fixtures/package/` and against
//! the cases too large to commit, which the tests below build as the
//! contract's "Cases built by the test" describes.
//!
//! Each table row names the rule of the contract it tests. A fixture without
//! a row, a row without a fixture, a rule without a case or a code without a
//! case fails the build. Every package the reader accepts is also opened
//! with the `zip` crate, which must see the same entries and bytes.

#![cfg(feature = "model")]

mod package_support;

use std::collections::BTreeSet;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use package_support::fixtures::{self, MARKER, Parts, sha256_hex};
use package_support::reader::{self, Code, Package, Report, read_package};
use package_support::writer::{Archive, Entry, STORED, png};

fn crate_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn fixture_files(kind: &str) -> Vec<PathBuf> {
    let folder = crate_dir().join("fixtures/package").join(kind);
    let mut paths: Vec<PathBuf> = fs::read_dir(&folder)
        .unwrap_or_else(|error| panic!("cannot list {}: {error}", folder.display()))
        .map(|entry| entry.expect("readable folder entry").path())
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "{} has no fixtures", folder.display());
    paths
}

fn name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

fn code(text: &str) -> Code {
    *Code::ALL
        .iter()
        .find(|code| code.as_str() == text)
        .unwrap_or_else(|| panic!("{text} is not a code of the reader"))
}

/// A refusal or notice as the tables write it.
fn report(code_text: &str, item: Option<usize>) -> Report {
    let code = code(code_text);
    let field = matches!(
        code,
        Code::DataBase64 | Code::MissingResource | Code::ResourceLength | Code::ResourceHash
    )
    .then_some("resources");
    Report { code, item, field }
}

/// A notice as the tables write it: its code and `details.item`.
type Notice = (&'static str, Option<usize>);

/// The rules each valid fixture shows, and the notices it must produce, in
/// the contract's order (by item, none first, then by code).
const VALID: &[(&str, &[&str], &[Notice])] = &[
    ("archive-comment.mbs", &["P1"], &[]),
    ("document-json-variants.mbs", &["P13", "P17"], &[]),
    (
        "ignored-entries-not-inflated.mbs",
        &["P16"],
        &[
            ("package.unknown_entry", Some(5)),
            ("package.unreferenced_resource", Some(6)),
        ],
    ),
    (
        "label-thermal.mbs",
        &["P12", "P13", "P15", "P17", "P18", "P19"],
        &[],
    ),
    ("leaflet-a5.mbs", &["P12", "P13", "P15", "P17", "P19"], &[]),
    (
        "meta-and-thumbnail-crc.mbs",
        &["P11", "P17", "P18"],
        &[
            ("package.meta_ignored", Some(2)),
            ("package.thumbnail_ignored", Some(3)),
        ],
    ),
    (
        "meta-and-thumbnail-ignored.mbs",
        &["P17", "P18"],
        &[
            ("package.meta_ignored", Some(2)),
            ("package.thumbnail_ignored", Some(3)),
        ],
    ),
    (
        "meta-and-thumbnail-not-parsed.mbs",
        &["P17", "P18"],
        &[
            ("package.meta_ignored", Some(2)),
            ("package.thumbnail_ignored", Some(3)),
        ],
    ),
    (
        "meta-missing-thumbnail-too-tall.mbs",
        &["P17", "P18"],
        &[
            ("package.meta_ignored", None),
            ("package.thumbnail_ignored", Some(2)),
        ],
    ),
    (
        "odd-names.mbs",
        &["P6", "P16"],
        &[
            ("package.unknown_entry", Some(5)),
            ("package.unknown_entry", Some(6)),
        ],
    ),
    (
        "ratio-at-limit.mbs",
        &["P10"],
        &[("package.unknown_entry", Some(5))],
    ),
    (
        "resaved-with-deflate.mbs",
        &["P5", "P9", "P11", "P16"],
        &[("package.unknown_entry", Some(3))],
    ),
    ("thumbnail-at-limit.mbs", &["P18"], &[]),
    (
        "thumbnail-zero-width.mbs",
        &["P18"],
        &[("package.thumbnail_ignored", Some(3))],
    ),
    (
        "unknown-entries.mbs",
        &["P16"],
        &[
            ("package.unknown_entry", Some(5)),
            ("package.unreferenced_resource", Some(6)),
            ("package.unknown_entry", Some(7)),
        ],
    ),
];

/// Each invalid fixture: the rule it breaks, the code and `details.item`.
const INVALID: &[(&str, &str, &str, Option<usize>)] = &[
    (
        "bytes-before-directory.mbs",
        "P1",
        "package.malformed",
        None,
    ),
    (
        "comment-fake-end-record.mbs",
        "P1",
        "package.malformed",
        None,
    ),
    (
        "compression-method.mbs",
        "P5",
        "package.compression_method",
        Some(4),
    ),
    (
        "compression-ratio.mbs",
        "P10",
        "package.compression_ratio",
        Some(5),
    ),
    ("crc-mismatch.mbs", "P11", "package.crc_mismatch", Some(4)),
    (
        "data-descriptor-mismatch.mbs",
        "P9",
        "package.local_header_mismatch",
        Some(1),
    ),
    ("data-into-directory.mbs", "P1", "package.malformed", None),
    ("deflate-corrupt.mbs", "P11", "package.malformed", Some(1)),
    (
        "deflate-trailing-bytes.mbs",
        "P11",
        "package.malformed",
        Some(1),
    ),
    ("deflate-truncated.mbs", "P11", "package.malformed", Some(1)),
    ("document-bom.mbs", "P13", "package.document_invalid", None),
    (
        "document-crc-mismatch.mbs",
        "P11",
        "package.crc_mismatch",
        Some(1),
    ),
    (
        "document-data-base64-null.mbs",
        "P14",
        "package.data_base64",
        Some(0),
    ),
    (
        "document-data-base64.mbs",
        "P14",
        "package.data_base64",
        Some(0),
    ),
    (
        "document-deflated-past-ratio.mbs",
        "P19",
        "package.compression_ratio",
        Some(1),
    ),
    (
        "document-infinite-number.mbs",
        "P13",
        "package.document_invalid",
        None,
    ),
    (
        "document-invalid-utf8.mbs",
        "P13",
        "package.document_invalid",
        None,
    ),
    (
        "document-lone-surrogate.mbs",
        "P13",
        "package.document_invalid",
        None,
    ),
    (
        "document-missing.mbs",
        "P13",
        "package.missing_document",
        None,
    ),
    (
        "document-not-json.mbs",
        "P13",
        "package.document_invalid",
        None,
    ),
    (
        "document-schema-invalid.mbs",
        "P13",
        "package.document_invalid",
        None,
    ),
    (
        "document-unsafe-integer.mbs",
        "P13",
        "package.document_invalid",
        None,
    ),
    (
        "duplicate-name.mbs",
        "P8",
        "package.duplicate_name",
        Some(5),
    ),
    ("empty-file.mbs", "P1", "package.malformed", None),
    ("encrypted-aes.mbs", "P4", "package.encrypted", Some(4)),
    ("encrypted-strong.mbs", "P4", "package.encrypted", Some(4)),
    ("encrypted.mbs", "P4", "package.encrypted", Some(4)),
    (
        "entries-on-disk-mismatch.mbs",
        "P2",
        "package.multiple_disks",
        None,
    ),
    (
        "entry-on-disk-1.mbs",
        "P2",
        "package.multiple_disks",
        Some(4),
    ),
    ("gap-between-entries.mbs", "P1", "package.malformed", None),
    (
        "inflates-past-declared-size.mbs",
        "P11",
        "package.size_mismatch",
        Some(1),
    ),
    (
        "inflates-short-of-declared-size.mbs",
        "P11",
        "package.size_mismatch",
        Some(1),
    ),
    (
        "local-crc-mismatch.mbs",
        "P9",
        "package.local_header_mismatch",
        Some(4),
    ),
    (
        "local-flags-mismatch.mbs",
        "P9",
        "package.local_header_mismatch",
        Some(1),
    ),
    (
        "local-method-mismatch.mbs",
        "P9",
        "package.local_header_mismatch",
        Some(1),
    ),
    (
        "local-name-mismatch.mbs",
        "P9",
        "package.local_header_mismatch",
        Some(4),
    ),
    (
        "local-size-mismatch.mbs",
        "P9",
        "package.local_header_mismatch",
        Some(4),
    ),
    (
        "lying-declared-size.mbs",
        "P11",
        "package.size_mismatch",
        Some(4),
    ),
    ("mimetype-after-prefix.mbs", "P12", "package.mimetype", None),
    (
        "mimetype-data-descriptor.mbs",
        "P12",
        "package.mimetype",
        None,
    ),
    ("mimetype-deflated.mbs", "P12", "package.mimetype", None),
    ("mimetype-extra-field.mbs", "P12", "package.mimetype", None),
    ("mimetype-missing.mbs", "P12", "package.mimetype", None),
    ("mimetype-not-first.mbs", "P12", "package.mimetype", None),
    ("mimetype-wrong-type.mbs", "P12", "package.mimetype", None),
    ("multiple-disks.mbs", "P2", "package.multiple_disks", None),
    ("name-absolute.mbs", "P6", "package.unsafe_name", Some(5)),
    ("name-backslash.mbs", "P6", "package.unsafe_name", Some(5)),
    ("name-colon.mbs", "P6", "package.unsafe_name", Some(5)),
    ("name-dots-inside.mbs", "P6", "package.unsafe_name", Some(5)),
    ("name-empty.mbs", "P6", "package.unsafe_name", Some(5)),
    ("name-nul.mbs", "P6", "package.unsafe_name", Some(5)),
    ("name-parent.mbs", "P6", "package.unsafe_name", Some(5)),
    (
        "name-unicode-path-central.mbs",
        "P6",
        "package.unsafe_name",
        Some(4),
    ),
    (
        "name-unicode-path-local.mbs",
        "P6",
        "package.unsafe_name",
        Some(4),
    ),
    ("not-a-zip.mbs", "P1", "package.malformed", None),
    ("overlapping-entries.mbs", "P1", "package.malformed", None),
    (
        "ratio-over-limit.mbs",
        "P10",
        "package.compression_ratio",
        Some(5),
    ),
    ("resource-hash.mbs", "P15", "package.resource_hash", Some(0)),
    (
        "resource-length.mbs",
        "P15",
        "package.resource_length",
        Some(0),
    ),
    (
        "resource-missing.mbs",
        "P15",
        "package.missing_resource",
        Some(0),
    ),
    ("short-directory.mbs", "P1", "package.malformed", None),
    (
        "stored-size-mismatch.mbs",
        "P11",
        "package.size_mismatch",
        Some(4),
    ),
    ("symlink.mbs", "P7", "package.symlink", Some(5)),
    ("trailing-bytes.mbs", "P1", "package.malformed", None),
    ("truncated.mbs", "P1", "package.malformed", None),
    ("zip64-size.mbs", "P3", "package.zip64", Some(4)),
    ("zip64.mbs", "P3", "package.zip64", None),
];

/// The cases too large to commit, built by the tests of the same name as
/// the contract's "Cases built by the test" describes: rules and codes.
const BUILT: &[(&str, &[&str], &[&str])] = &[
    (
        "package_size_limit",
        &["P10"],
        &["package.too_large", "package.malformed"],
    ),
    (
        "entry_count_limit",
        &["P10", "P16"],
        &["package.too_many_entries", "package.unknown_entry"],
    ),
    (
        "resource_size_limit",
        &["P10", "P15"],
        &["package.entry_too_large"],
    ),
    (
        "document_size_limit",
        &["P10", "P13"],
        &["package.entry_too_large"],
    ),
    (
        "total_uncompressed_limit",
        &["P10"],
        &["package.total_too_large", "package.unknown_entry"],
    ),
    (
        "meta_and_thumbnail_size_limits",
        &["P17", "P18"],
        &["package.meta_ignored", "package.thumbnail_ignored"],
    ),
    (
        "a_document_stored_past_the_ratio_is_read",
        &["P10", "P19"],
        &[],
    ),
];

/// No refusal or notice may repeat a name or byte of the package (8.2).
fn assert_no_user_data(reports: &[Report], context: &str) {
    for report in reports {
        let wire = report.wire().to_string();
        assert!(
            !wire.contains(MARKER),
            "{context}: {wire} carries package data"
        );
        assert_eq!(report.wire()["message"], report.code.message());
    }
}

#[test]
fn valid_fixtures_are_read_with_their_notices() {
    let on_disk: Vec<String> = fixture_files("valid")
        .iter()
        .map(|path| name(path))
        .collect();
    let in_table: Vec<String> = VALID.iter().map(|row| row.0.to_owned()).collect();
    assert_eq!(
        on_disk, in_table,
        "every valid fixture needs one row in VALID, in name order"
    );

    let mut problems = Vec::new();
    for &(fixture, _, notices) in VALID {
        let bytes = fs::read(crate_dir().join("fixtures/package/valid").join(fixture)).unwrap();
        // read_package validates document.json (validate_document_json), so
        // an accepted fixture's document passes the package validation.
        match read_package(&bytes) {
            Err(error) => problems.push(format!("{fixture}: refused with {:?}", error)),
            Ok(package) => {
                zip_agrees(&bytes, &package);
                // In the order the contract sorts notices: by item, then code.
                let expected: Vec<Report> = notices
                    .iter()
                    .map(|&(code, item)| report(code, item))
                    .collect();
                if package.notices != expected {
                    problems.push(format!(
                        "{fixture}: notices {:?}, expected {expected:?}",
                        package.notices
                    ));
                }
                assert_no_user_data(&package.notices, fixture);
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn invalid_fixtures_are_refused_with_their_codes() {
    let on_disk: Vec<String> = fixture_files("invalid")
        .iter()
        .map(|path| name(path))
        .collect();
    let in_table: Vec<String> = INVALID.iter().map(|row| row.0.to_owned()).collect();
    assert_eq!(
        on_disk, in_table,
        "every invalid fixture needs one row in INVALID, in name order"
    );

    let mut problems = Vec::new();
    for &(fixture, _, code, item) in INVALID {
        let bytes = fs::read(crate_dir().join("fixtures/package/invalid").join(fixture)).unwrap();
        let expected = report(code, item);
        match read_package(&bytes) {
            Ok(_) => problems.push(format!("{fixture}: accepted")),
            Err(error) if error != expected => {
                problems.push(format!(
                    "{fixture}: refused with {error:?}, expected {expected:?}"
                ));
            }
            Err(error) => assert_no_user_data(&[error], fixture),
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_flat_fixtures_survive_as_packages() {
    for (fixture, flat) in [
        ("label-thermal.mbs", "label-thermal"),
        ("leaflet-a5.mbs", "leaflet-a5"),
    ] {
        let bytes = fs::read(crate_dir().join("fixtures/package/valid").join(fixture)).unwrap();
        let package = read_package(&bytes).expect("a valid fixture");
        let parts = Parts::load(crate_dir(), flat);
        let mut document: serde_json::Value = serde_json::from_slice(&parts.flat).unwrap();
        for resource in document["resources"].as_array_mut().unwrap() {
            resource.as_object_mut().unwrap().remove("dataBase64");
        }
        assert_eq!(
            package.document, document,
            "{fixture}: document.json is the flat file without dataBase64"
        );
        let resources: Vec<(String, Vec<u8>)> = package.resources.into_iter().collect();
        assert_eq!(
            resources, parts.resources,
            "{fixture}: the resources are the decoded dataBase64"
        );
        reader::check_writer_rules(&bytes).unwrap_or_else(|rule| panic!("{fixture}: {rule}"));
    }
    for fixture in ["resaved-with-deflate.mbs", "unknown-entries.mbs"] {
        let bytes = fs::read(crate_dir().join("fixtures/package/valid").join(fixture)).unwrap();
        assert!(
            reader::check_writer_rules(&bytes).is_err(),
            "{fixture} is accepted by readers but no writer makes it"
        );
    }
}

#[test]
fn committed_fixtures_are_what_the_generator_writes() {
    let generated = fixtures::all(crate_dir());
    let mut committed: Vec<String> = ["valid", "invalid"]
        .iter()
        .flat_map(|kind| {
            fixture_files(kind)
                .into_iter()
                .map(move |path| format!("{kind}/{}", name(&path)))
        })
        .collect();
    committed.sort();
    let mut names: Vec<String> = generated.iter().map(|(name, _)| name.clone()).collect();
    names.sort();
    assert_eq!(
        committed, names,
        "run `cargo run -p mb-studio-render --example write_package_fixtures`"
    );
    let mut total = 0;
    for (name, bytes) in &generated {
        let on_disk = fs::read(crate_dir().join("fixtures/package").join(name)).unwrap();
        assert!(
            on_disk == *bytes,
            "fixtures/package/{name} differs from the generator: run `cargo run -p mb-studio-render --example write_package_fixtures`"
        );
        total += bytes.len();
    }
    // One copy; the repository holds two (fixtures/package and the crate's).
    assert!(
        total < 200 * 1024,
        "one copy of the package fixtures totals {total} bytes, over 200 KiB"
    );
}

/// Every rule of the contract and every code has a case, and the codes and
/// messages of the contract are the reader's.
#[test]
fn every_rule_and_code_has_a_case() {
    let contract = fs::read_to_string(crate_dir().join("schema/studio-package.md")).unwrap();
    let rules: BTreeSet<String> = contract
        .lines()
        .filter_map(|line| line.strip_prefix("### P"))
        .map(|rest| format!("P{}", rest.split('.').next().unwrap()))
        .collect();
    assert_eq!(rules.len(), 19, "the contract has rules P1 to P19");

    let mut covered: BTreeSet<String> = BTreeSet::new();
    covered.extend(
        VALID
            .iter()
            .flat_map(|row| row.1.iter().map(|rule| (*rule).to_owned())),
    );
    covered.extend(INVALID.iter().map(|row| row.1.to_owned()));
    covered.extend(
        BUILT
            .iter()
            .flat_map(|row| row.1.iter().map(|rule| (*rule).to_owned())),
    );
    assert_eq!(
        rules, covered,
        "every rule of the contract needs a fixture or a built case"
    );

    let mut codes: BTreeSet<&str> = BTreeSet::new();
    codes.extend(
        VALID
            .iter()
            .flat_map(|row| row.2.iter().map(|notice| notice.0)),
    );
    codes.extend(INVALID.iter().map(|row| row.2));
    codes.extend(BUILT.iter().flat_map(|row| row.2.iter().copied()));
    let all: BTreeSet<&str> = Code::ALL.iter().map(|code| code.as_str()).collect();
    assert_eq!(all, codes, "every code needs a fixture or a built case");

    // The contract's table of codes: | `package.x` | refusal or notice | Pn | message |
    let table: Vec<Vec<String>> = contract
        .lines()
        .filter_map(|line| line.strip_prefix("| `package."))
        .map(|rest| {
            let mut cells: Vec<String> = rest
                .trim_end_matches(" |")
                .split(" | ")
                .map(str::to_owned)
                .collect();
            cells[0] = format!("package.{}", cells[0].trim_end_matches('`'));
            cells
        })
        .collect();
    let documented: BTreeSet<&str> = table.iter().map(|cells| cells[0].as_str()).collect();
    assert_eq!(
        all, documented,
        "the contract lists every code of the reader"
    );
    assert_eq!(table.len(), all.len(), "the contract lists each code once");
    for cells in &table {
        let code = code(&cells[0]);
        let kind = if code.is_notice() {
            "notice"
        } else {
            "refusal"
        };
        assert_eq!(cells.len(), 4, "{}: code, kind, rules, message", cells[0]);
        assert_eq!(cells[1], kind, "the kind of {}", cells[0]);
        assert_eq!(cells[3], code.message(), "the message of {}", cells[0]);
    }
    // Each built case is a test here and a row of the contract's table of
    // built cases, and the contract has no other row.
    let source = include_str!("package_contract.rs");
    let described: BTreeSet<&str> = contract
        .lines()
        .filter_map(|line| line.strip_prefix("| `case."))
        .map(|rest| rest.split('`').next().unwrap())
        .collect();
    let built: BTreeSet<&str> = BUILT.iter().map(|row| row.0).collect();
    assert_eq!(described, built, "the contract describes every built case");
    for test in built {
        assert!(
            source.contains(&format!("fn {test}()")),
            "BUILT names a missing test {test}"
        );
    }
}

/// The `zip` crate's view of an accepted package: the same entries, at the
/// same offsets, with the same sizes, CRC-32 and raw bytes.
fn zip_agrees(bytes: &[u8], package: &Package) {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip opens the package");
    assert_eq!(
        archive.len(),
        package.entries.len(),
        "zip sees the same entries"
    );
    for (index, entry) in package.entries.iter().enumerate() {
        let mut file = archive.by_index_raw(index).expect("zip reads the entry");
        let theirs = (
            file.name_raw().to_vec(),
            file.header_start(),
            file.data_start(),
            file.compressed_size(),
            file.size(),
            file.crc32(),
        );
        let ours = (
            entry.name.clone(),
            entry.local_offset,
            Some(entry.data_start),
            entry.compressed,
            entry.size,
            entry.crc,
        );
        assert_eq!(
            theirs, ours,
            "zip and the reference reader disagree on entry {index}"
        );
        let mut raw = Vec::new();
        file.read_to_end(&mut raw).expect("zip reads the raw bytes");
        let start = entry.data_start as usize;
        assert!(
            raw == bytes[start..start + entry.compressed as usize],
            "zip reads other bytes for entry {index}"
        );
    }
}

// Built cases. The thermal label package has the entries mimetype (0),
// document.json (1), meta.json (2), thumbnail.png (3) and its logo (4).

fn label() -> Parts {
    Parts::load(crate_dir(), "label-thermal")
}

fn label_entries() -> Vec<Entry> {
    label().entries(Some(fixtures::label_thumbnail()))
}

fn read(entries: Vec<Entry>) -> Result<Package, Report> {
    let bytes = Archive::of(entries).build();
    let result = read_package(&bytes);
    if let Ok(package) = &result {
        zip_agrees(&bytes, package);
    }
    result
}

fn refusal(entries: Vec<Entry>) -> Report {
    match read(entries) {
        Ok(package) => panic!("accepted, with notices {:?}", package.notices),
        Err(error) => error,
    }
}

fn notices(entries: Vec<Entry>) -> Vec<Report> {
    read(entries)
        .unwrap_or_else(|error| panic!("refused with {error:?}"))
        .notices
}

/// An entry with a declared size and arbitrary compressed bytes, for limits
/// that are checked before anything is inflated.
fn declared(name: &str, size: u32, compressed_length: usize) -> Entry {
    let mut entry = Entry::deflated(name, Vec::new());
    entry.compressed = Some(vec![0x5A; compressed_length]);
    entry.declared_size = Some(size);
    entry
}

#[test]
fn package_size_limit() {
    // Zeroed memory: the reader looks at the length first, so the pages are
    // never touched.
    let over = vec![0u8; reader::MAX_PACKAGE_BYTES as usize + 1];
    assert_eq!(
        read_package(&over).err(),
        Some(report("package.too_large", None))
    );
    drop(over);
    let at = vec![0u8; reader::MAX_PACKAGE_BYTES as usize];
    assert_eq!(
        read_package(&at).err(),
        Some(report("package.malformed", None))
    );
}

#[test]
fn entry_count_limit() {
    let mut entries = label_entries();
    let base = entries.len();
    while entries.len() < reader::MAX_ENTRIES as usize {
        entries.push(Entry::stored(
            format!("extra/{:04}", entries.len()),
            Vec::new(),
        ));
    }
    let expected: Vec<Report> = (base..entries.len())
        .map(|index| report("package.unknown_entry", Some(index)))
        .collect();
    assert_eq!(
        notices(entries.clone()),
        expected,
        "1,004 entries are accepted"
    );
    entries.push(Entry::stored("extra/last", Vec::new()));
    assert_eq!(refusal(entries), report("package.too_many_entries", None));
}

#[test]
fn resource_size_limit() {
    let mut entries = label_entries();
    entries.push(declared(
        &format!("resources/{}", "a".repeat(64)),
        reader::MAX_RESOURCE_BYTES as u32 + 1,
        16,
    ));
    assert_eq!(refusal(entries), report("package.entry_too_large", Some(5)));

    // A resource of exactly 50 MiB, named by the document, is read.
    let parts = label();
    let big = vec![0x2Eu8; reader::MAX_RESOURCE_BYTES as usize];
    let hash = sha256_hex(&big);
    let mut document: serde_json::Value = serde_json::from_slice(&parts.document).unwrap();
    document["resources"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "sha256": hash,
            "mediaType": "application/octet-stream",
            "byteLength": reader::MAX_RESOURCE_BYTES,
        }));
    let mut entries = parts.entries(None);
    entries[1].data = serde_json::to_vec(&document).unwrap();
    entries.push(Entry::stored(format!("resources/{hash}"), big));
    let package = read(entries).expect("a 50 MiB resource is accepted");
    assert_eq!(
        package.resources[&hash].len(),
        reader::MAX_RESOURCE_BYTES as usize
    );
}

#[test]
fn document_size_limit() {
    let mut entries = label_entries();
    entries[1] = declared("document.json", reader::MAX_DOCUMENT_BYTES as u32 + 1, 16);
    assert_eq!(refusal(entries), report("package.entry_too_large", Some(1)));
}

#[test]
fn total_uncompressed_limit() {
    let entries = label_entries();
    let used: u64 = entries.iter().map(|entry| entry.data.len() as u64).sum();
    let filler = |size: u64| {
        let compressed = size.div_ceil(reader::MAX_RATIO) as usize;
        declared("filler.bin", size as u32, compressed)
    };
    let mut at = entries.clone();
    at.push(filler(reader::MAX_TOTAL_UNCOMPRESSED - used));
    assert_eq!(notices(at), vec![report("package.unknown_entry", Some(5))]);
    let mut over = entries;
    over.push(filler(reader::MAX_TOTAL_UNCOMPRESSED - used + 1));
    assert_eq!(refusal(over), report("package.total_too_large", None));
}

#[test]
fn meta_and_thumbnail_size_limits() {
    // meta.json padded with spaces, stored (deflated, spaces pass the ratio
    // limit): 64 KiB is read, one byte more is ignored.
    let padded = |length: usize| {
        let mut entries = label_entries();
        let mut meta = entries[2].data.clone();
        meta.resize(length, b' ');
        entries[2].data = meta;
        entries[2].method = STORED;
        entries
    };
    assert_eq!(notices(padded(reader::MAX_META_BYTES as usize)), Vec::new());
    assert_eq!(
        notices(padded(reader::MAX_META_BYTES as usize + 1)),
        vec![report("package.meta_ignored", Some(2))]
    );

    // A PNG padded with zeros after its last chunk: 512 KiB is used, one
    // byte more is ignored.
    let thumbnail = |length: usize| {
        let mut entries = label_entries();
        let mut png = png(100, 100);
        png.resize(length, 0);
        entries[3].data = png;
        entries
    };
    assert_eq!(
        notices(thumbnail(reader::MAX_THUMBNAIL_BYTES as usize)),
        Vec::new()
    );
    assert_eq!(
        notices(thumbnail(reader::MAX_THUMBNAIL_BYTES as usize + 1)),
        vec![report("package.thumbnail_ignored", Some(3))]
    );
}

#[test]
fn a_document_stored_past_the_ratio_is_read() {
    // The document.json of document-deflated-past-ratio.mbs, stored as P19
    // asks, is read.
    let mut entries = label_entries();
    let padded = entries[1].data.len() + fixtures::DEFLATE_PAST_RATIO_PADDING;
    entries[1].data.resize(padded, b' ');
    entries[1].method = STORED;
    assert_eq!(notices(entries), Vec::new());
}

/// The reader returns a result for any input: every truncation of the label
/// package and every byte of it inverted. What it accepts, `zip` reads the
/// same way.
#[test]
fn no_damaged_label_makes_the_reader_panic() {
    let bytes = fs::read(crate_dir().join("fixtures/package/valid/label-thermal.mbs")).unwrap();
    let mut accepted = 0;
    for length in 0..bytes.len() {
        assert!(
            read_package(&bytes[..length]).is_err(),
            "a truncation is refused"
        );
    }
    for at in 0..bytes.len() {
        let mut damaged = bytes.clone();
        damaged[at] ^= 0xFF;
        if let Ok(package) = read_package(&damaged) {
            zip_agrees(&damaged, &package);
            accepted += 1;
        }
    }
    // Inverting a byte of the DOS time or date, or of an unchecked field such
    // as "version needed", leaves a readable package.
    assert!(
        accepted < bytes.len() / 4,
        "{accepted} damaged packages accepted"
    );
}
