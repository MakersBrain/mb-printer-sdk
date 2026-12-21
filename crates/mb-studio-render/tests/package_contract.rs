// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `.mbs` package contract, `schema/studio-package.md`, checked by its
//! reference reader against the fixtures in `fixtures/package/` and against
//! cases built here: the limits, which would be too large to commit, and the
//! structural faults a zip tool never writes.
//!
//! Each table row names the rule of the contract it tests. A fixture without
//! a row, a row without a fixture, a rule without a case or a code without a
//! case fails the build.

mod package_support;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use package_support::fixtures::{self, MARKER, Parts, sha256_hex};
use package_support::reader::{self, Code, Report, read_package};
use package_support::writer::{Archive, Entry, png};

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

/// The rules each valid fixture shows, and the notices it must produce.
const VALID: &[(&str, &[&str], &[Notice])] = &[
    (
        "label-thermal.mbs",
        &["P12", "P13", "P15", "P17", "P18", "P19"],
        &[],
    ),
    ("leaflet-a5.mbs", &["P12", "P13", "P15", "P17", "P19"], &[]),
    (
        "meta-and-thumbnail-ignored.mbs",
        &["P17", "P18"],
        &[
            ("package.meta_ignored", Some(2)),
            ("package.thumbnail_ignored", Some(3)),
        ],
    ),
    (
        "resaved-with-deflate.mbs",
        &["P5", "P11", "P16"],
        &[("package.unknown_entry", Some(3))],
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
        "document-data-base64.mbs",
        "P14",
        "package.data_base64",
        Some(0),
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
        "duplicate-name.mbs",
        "P8",
        "package.duplicate_name",
        Some(5),
    ),
    ("encrypted.mbs", "P4", "package.encrypted", Some(4)),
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
    ("mimetype-deflated.mbs", "P12", "package.mimetype", None),
    ("mimetype-extra-field.mbs", "P12", "package.mimetype", None),
    ("mimetype-missing.mbs", "P12", "package.mimetype", None),
    ("mimetype-not-first.mbs", "P12", "package.mimetype", None),
    ("mimetype-wrong-type.mbs", "P12", "package.mimetype", None),
    ("multiple-disks.mbs", "P2", "package.multiple_disks", None),
    ("name-absolute.mbs", "P6", "package.unsafe_name", Some(5)),
    ("name-backslash.mbs", "P6", "package.unsafe_name", Some(5)),
    ("name-parent.mbs", "P6", "package.unsafe_name", Some(5)),
    ("not-a-zip.mbs", "P1", "package.malformed", None),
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
    (
        "stored-size-mismatch.mbs",
        "P11",
        "package.size_mismatch",
        Some(4),
    ),
    ("symlink.mbs", "P7", "package.symlink", Some(5)),
    ("truncated.mbs", "P1", "package.malformed", None),
    ("zip64.mbs", "P3", "package.zip64", None),
];

/// The cases built by the tests below: test name, rules, codes.
const GENERATED: &[(&str, &[&str], &[&str])] = &[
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
        "compression_ratio_from_the_central_directory",
        &["P10"],
        &["package.compression_ratio"],
    ),
    (
        "a_lying_declared_size_stops_inflating",
        &["P10", "P11"],
        &["package.size_mismatch"],
    ),
    (
        "broken_structures_are_malformed",
        &["P1", "P11"],
        &["package.malformed"],
    ),
    (
        "an_empty_archive_has_no_mimetype",
        &["P12"],
        &["package.mimetype"],
    ),
    (
        "ignored_entries_are_never_inflated",
        &["P16"],
        &["package.unknown_entry", "package.unreferenced_resource"],
    ),
    ("meta_json_notices", &["P17"], &["package.meta_ignored"]),
    (
        "thumbnail_notices",
        &["P18"],
        &["package.thumbnail_ignored"],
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
    assert!(
        total < 200 * 1024,
        "the package fixtures total {total} bytes, over 200 KiB"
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
        GENERATED
            .iter()
            .flat_map(|row| row.1.iter().map(|rule| (*rule).to_owned())),
    );
    assert_eq!(
        rules, covered,
        "every rule of the contract needs a fixture or a generated case"
    );

    let mut codes: BTreeSet<&str> = BTreeSet::new();
    codes.extend(
        VALID
            .iter()
            .flat_map(|row| row.2.iter().map(|notice| notice.0)),
    );
    codes.extend(INVALID.iter().map(|row| row.2));
    codes.extend(GENERATED.iter().flat_map(|row| row.2.iter().copied()));
    let all: BTreeSet<&str> = Code::ALL.iter().map(|code| code.as_str()).collect();
    assert_eq!(all, codes, "every code needs a fixture or a generated case");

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
    for &(test, _, _) in GENERATED {
        let source = include_str!("package_contract.rs");
        assert!(
            source.contains(&format!("fn {test}()")),
            "GENERATED names a missing test {test}"
        );
    }
}

// Generated cases. The thermal label package has the entries mimetype (0),
// document.json (1), meta.json (2), thumbnail.png (3) and its logo (4).

fn label() -> Parts {
    Parts::load(crate_dir(), "label-thermal")
}

fn label_entries() -> Vec<Entry> {
    label().entries(Some(fixtures::label_thumbnail()))
}

fn read(entries: Vec<Entry>) -> Result<reader::Package, Report> {
    read_package(&Archive::of(entries).build())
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
    let over = declared(
        &format!("resources/{}", "a".repeat(64)),
        reader::MAX_RESOURCE_BYTES as u32 + 1,
        16,
    );
    let mut entries = label_entries();
    entries.push(over);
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
fn compression_ratio_from_the_central_directory() {
    let mut at = label_entries();
    at.push(declared("ratio.bin", 1_000, 10));
    assert_eq!(notices(at), vec![report("package.unknown_entry", Some(5))]);
    let mut over = label_entries();
    over.push(declared("ratio.bin", 1_001, 10));
    assert_eq!(refusal(over), report("package.compression_ratio", Some(5)));
}

#[test]
fn a_lying_declared_size_stops_inflating() {
    // The logo's entry declares the logo's 73 bytes, which passes the
    // central directory (ratio far below 100), but inflates to 1 MiB.
    let mut entries = label_entries();
    entries[4].data = vec![0u8; 1024 * 1024];
    entries[4].method = package_support::writer::DEFLATE;
    entries[4].declared_size = Some(73);
    assert_eq!(refusal(entries), report("package.size_mismatch", Some(4)));
}

#[test]
fn broken_structures_are_malformed() {
    let malformed = report("package.malformed", None);
    assert_eq!(
        read_package(&[]).err(),
        Some(malformed.clone()),
        "an empty file"
    );

    // An entry whose data runs into the next entry's local header.
    let mut entries = label_entries();
    let mut overlapping = Entry::stored("a.txt", vec![b'a'; 10]);
    overlapping.declared_size = Some(50);
    overlapping.declared_compressed_size = Some(50);
    entries.push(overlapping);
    entries.push(Entry::stored("b.txt", vec![b'b'; 10]));
    assert_eq!(refusal(entries), malformed, "overlapping entries");

    // The last entry's data runs into the central directory.
    let mut entries = label_entries();
    let mut long = Entry::stored("a.txt", vec![b'a'; 10]);
    long.declared_size = Some(20);
    long.declared_compressed_size = Some(20);
    entries.push(long);
    assert_eq!(
        refusal(entries),
        malformed,
        "data inside the central directory"
    );

    // The end record counts one entry more than the directory holds.
    let mut bytes = Archive::of(label_entries()).build();
    let end = bytes.len() - 22;
    for offset in [8, 10] {
        let count = u16::from_le_bytes([bytes[end + offset], bytes[end + offset + 1]]) + 1;
        bytes[end + offset..end + offset + 2].copy_from_slice(&count.to_le_bytes());
    }
    assert_eq!(
        read_package(&bytes).err(),
        Some(malformed),
        "a short central directory"
    );

    // document.json is not a deflate stream (block type 3 does not exist).
    let mut entries = label_entries();
    entries[1].compressed = Some(vec![0xFF; 100]);
    assert_eq!(
        refusal(entries),
        report("package.malformed", Some(1)),
        "corrupt deflate data"
    );
}

#[test]
fn an_empty_archive_has_no_mimetype() {
    assert_eq!(refusal(Vec::new()), report("package.mimetype", None));
}

#[test]
fn ignored_entries_are_never_inflated() {
    let mut entries = label_entries();
    let mut corrupt = Entry::deflated("notes.txt", Vec::new());
    corrupt.compressed = Some(vec![0xFF; 100]);
    corrupt.declared_size = Some(1_000);
    entries.push(corrupt);
    let wrong = b"bytes that do not hash to the name".to_vec();
    entries.push(Entry::stored(
        format!("resources/{}", "b".repeat(64)),
        wrong,
    ));
    assert_eq!(
        notices(entries),
        vec![
            report("package.unknown_entry", Some(5)),
            report("package.unreferenced_resource", Some(6)),
        ]
    );
}

#[test]
fn meta_json_notices() {
    let mut missing = label_entries();
    missing.remove(2);
    assert_eq!(notices(missing), vec![report("package.meta_ignored", None)]);

    let mut not_json = label_entries();
    not_json[2].data = b"not JSON".to_vec();
    assert_eq!(
        notices(not_json),
        vec![report("package.meta_ignored", Some(2))]
    );

    let mut too_large = label_entries();
    let mut padded = too_large[2].data.clone();
    padded.resize(reader::MAX_META_BYTES as usize + 1, b' ');
    too_large[2].data = padded.clone();
    // Stored: spaces deflate past the ratio limit.
    too_large[2].method = package_support::writer::STORED;
    assert_eq!(
        notices(too_large),
        vec![report("package.meta_ignored", Some(2))]
    );
    padded.truncate(reader::MAX_META_BYTES as usize);
    let mut at = label_entries();
    at[2].data = padded;
    at[2].method = package_support::writer::STORED;
    assert_eq!(notices(at), Vec::new(), "64 KiB of meta.json is read");
}

#[test]
fn thumbnail_notices() {
    let mut not_png = label_entries();
    not_png[3].data = b"not a PNG".to_vec();
    assert_eq!(
        notices(not_png),
        vec![report("package.thumbnail_ignored", Some(3))]
    );

    let mut too_large = label_entries();
    let mut padded = png(100, 100);
    padded.resize(reader::MAX_THUMBNAIL_BYTES as usize + 1, 0);
    too_large[3].data = padded;
    assert_eq!(
        notices(too_large),
        vec![report("package.thumbnail_ignored", Some(3))]
    );

    let mut at = label_entries();
    at[3].data = png(1, reader::MAX_THUMBNAIL_SIDE);
    assert_eq!(
        notices(at),
        Vec::new(),
        "a long side of 1,024 px is accepted"
    );
    let mut empty = label_entries();
    empty[3].data = png(0, 10);
    assert_eq!(
        notices(empty),
        vec![report("package.thumbnail_ignored", Some(3))]
    );
}
