// SPDX-License-Identifier: AGPL-3.0-or-later
//! The committed `.mbs` package fixtures, built from the flat v6 fixtures.
//!
//! `examples/write_package_fixtures.rs` writes them to `fixtures/package/`
//! and to this crate's copy; `tests/package_contract.rs` builds them again
//! and fails when a committed file differs. Each invalid fixture is the
//! thermal label package with one change, named after the rule of
//! `schema/studio-package.md` it breaks.

use std::path::Path;

use super::writer::{
    Archive, DEFLATE, Entry, SYMLINK, crc32, deflate, info_zip_extra, png, unicode_path_extra,
};

pub const MIMETYPE: &[u8] = b"application/vnd.makersbrain.studio+zip";
/// Put in every entry name and every byte a fixture adds, so a test can
/// assert that no error or notice repeats what the package contains.
pub const MARKER: &str = "USERDATA-7f3a";

/// A flat v6 fixture split into the parts of a package.
#[derive(Clone)]
pub struct Parts {
    /// The flat file, with `dataBase64`.
    pub flat: Vec<u8>,
    /// The same text without the `dataBase64` lines: `document.json`.
    pub document: Vec<u8>,
    pub meta: Vec<u8>,
    /// `(sha256, bytes)`, sorted by hash.
    pub resources: Vec<(String, Vec<u8>)>,
}

impl Parts {
    /// Reads `fixtures/v6/valid/<name>.json` under `crate_dir`.
    pub fn load(crate_dir: &Path, name: &str) -> Self {
        let path = crate_dir.join(format!("fixtures/v6/valid/{name}.json"));
        let flat = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        let mut lines: Vec<&str> = Vec::new();
        let mut resources = Vec::new();
        let mut hash = None;
        for line in flat.lines() {
            let trimmed = line.trim_start();
            if let Some(value) = trimmed.strip_prefix("\"sha256\": \"") {
                hash = Some(value[..64].to_owned());
            }
            if let Some(value) = trimmed.strip_prefix("\"dataBase64\": \"") {
                // The flat fixtures write `dataBase64` as the last member of
                // its resource, so the line before loses its comma.
                let previous = lines.pop().expect("a line before dataBase64");
                lines.push(previous.strip_suffix(',').expect("a comma to remove"));
                let encoded = value.strip_suffix('"').expect("a one-line string");
                let hash = hash.take().expect("sha256 before dataBase64");
                resources.push((hash, base64_decode(encoded)));
                continue;
            }
            lines.push(line);
        }
        resources.sort();
        let mut document = lines.join("\n");
        document.push('\n');
        let value: serde_json::Value =
            serde_json::from_str(&document).expect("document.json is JSON");
        Self {
            meta: meta_json(&value, None),
            flat: flat.into_bytes(),
            document: document.into_bytes(),
            resources,
        }
    }

    /// The entries a conforming writer produces, in its order: `mimetype`,
    /// `document.json` and `meta.json` (both deflated), the thumbnail if
    /// any, then the resources in hash order, stored.
    pub fn entries(&self, thumbnail: Option<Vec<u8>>) -> Vec<Entry> {
        let mut entries = vec![
            Entry::stored("mimetype", MIMETYPE),
            Entry::deflated("document.json", self.document.clone()),
            Entry::deflated("meta.json", self.meta.clone()),
        ];
        if let Some(thumbnail) = thumbnail {
            entries.push(Entry::stored("thumbnail.png", thumbnail));
        }
        for (hash, bytes) in &self.resources {
            entries.push(Entry::stored(format!("resources/{hash}"), bytes.clone()));
        }
        entries
    }
}

/// `meta.json` for a document, with `modifiedAt` replaced when given.
pub fn meta_json(document: &serde_json::Value, modified_at: Option<&str>) -> Vec<u8> {
    let created = document["createdAt"].as_str().expect("createdAt");
    let modified =
        modified_at.unwrap_or_else(|| document["modifiedAt"].as_str().expect("modifiedAt"));
    format!(
        "{{\n  \"generator\": {{ \"name\": \"mb-studio-render package fixtures\", \"version\": \"1\" }},\n  \"schemaVersion\": 6,\n  \"createdAt\": \"{created}\",\n  \"modifiedAt\": \"{modified}\"\n}}\n"
    )
    .into_bytes()
}

/// The thumbnail of the thermal label: 10 by 6 pixels, its page's shape.
pub fn label_thumbnail() -> Vec<u8> {
    png(10, 6)
}

fn base64_decode(text: &str) -> Vec<u8> {
    let value = |byte: u8| -> u32 {
        match byte {
            b'A'..=b'Z' => u32::from(byte - b'A'),
            b'a'..=b'z' => u32::from(byte - b'a') + 26,
            b'0'..=b'9' => u32::from(byte - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            _ => panic!("not base64"),
        }
    };
    let bytes = text.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        let mut group = 0u32;
        for (i, &byte) in chunk.iter().enumerate() {
            group |= value(byte) << (18 - 6 * i);
        }
        let produced = chunk.len() * 6 / 8;
        out.extend_from_slice(&group.to_be_bytes()[1..=produced]);
    }
    out
}

fn with(mut entries: Vec<Entry>, index: usize, change: impl FnOnce(&mut Entry)) -> Vec<Entry> {
    change(&mut entries[index]);
    entries
}

fn plus(mut entries: Vec<Entry>, entry: Entry) -> Vec<Entry> {
    entries.push(entry);
    entries
}

fn zip(entries: Vec<Entry>) -> Vec<u8> {
    Archive::of(entries).build()
}

fn marker_file(suffix: &str) -> Vec<u8> {
    format!("{MARKER} {suffix}\n").into_bytes()
}

/// The label's `document.json` with `from` replaced by `to` once.
fn edited(document: &[u8], from: &str, to: &[u8]) -> Vec<u8> {
    let at = document
        .windows(from.len())
        .position(|window| window == from.as_bytes())
        .unwrap_or_else(|| panic!("the label has {from}"));
    [&document[..at], to, &document[at + from.len()..]].concat()
}

/// Every committed fixture: its path under `fixtures/package/` and its bytes.
pub fn all(crate_dir: &Path) -> Vec<(String, Vec<u8>)> {
    let label = Parts::load(crate_dir, "label-thermal");
    let leaflet = Parts::load(crate_dir, "leaflet-a5");
    let thumbnail = label_thumbnail();
    // mimetype, document.json, meta.json, thumbnail.png, resources/<logo>.
    let base = label.entries(Some(thumbnail.clone()));
    let logo = label.resources[0].clone();
    const DOCUMENT: usize = 1;
    const META: usize = 2;
    const THUMBNAIL: usize = 3;
    const RESOURCE: usize = 4;
    let document: serde_json::Value =
        serde_json::from_slice(&label.document).expect("document.json is JSON");

    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut add = |name: &str, bytes: Vec<u8>| out.push((name.to_owned(), bytes));
    let changed =
        |index: usize, change: &dyn Fn(&mut Entry)| zip(with(base.clone(), index, change));
    let added = |entry: Entry| zip(plus(base.clone(), entry));
    let archive = |change: &dyn Fn(&mut Archive)| {
        let mut archive = Archive::of(base.clone());
        change(&mut archive);
        archive.build()
    };
    let unknown = |name: &[u8]| Entry::stored(name, marker_file("unknown entry"));
    let declared = |name: &str, size: u32, compressed_length: usize| {
        let mut entry = Entry::deflated(name, Vec::new());
        entry.compressed = Some(vec![0x5A; compressed_length]);
        entry.declared_size = Some(size);
        entry
    };
    let corrupt_deflate = || vec![0xFFu8; 100]; // block type 3 does not exist

    // Valid packages.
    add("valid/label-thermal.mbs", zip(base.clone()));
    add("valid/leaflet-a5.mbs", zip(leaflet.entries(None)));
    {
        let unreferenced = marker_file("unreferenced resource");
        let hash = sha256_hex(&unreferenced);
        let entries = plus(
            plus(
                plus(
                    base.clone(),
                    Entry::deflated("notes.txt", marker_file("notes")),
                ),
                Entry::stored(format!("resources/{hash}"), unreferenced),
            ),
            Entry::stored(
                format!("resources/{}", logo.0.to_uppercase()),
                logo.1.clone(),
            ),
        );
        add("valid/unknown-entries.mbs", zip(entries));
    }
    add(
        "valid/odd-names.mbs",
        zip(plus(
            plus(base.clone(), unknown(b"./notes.txt")),
            unknown(b"notes-\xFF.txt"),
        )),
    );
    {
        // As `zip -r` re-saves a package on Linux: a directory entry,
        // Info-ZIP extra fields and data descriptors, everything deflated but
        // the mimetype.
        let resaved = |name: &str, data: Vec<u8>| {
            let mut entry = Entry::deflated(name, data);
            entry.local_extra = info_zip_extra();
            entry.central_extra = info_zip_extra();
            entry.data_descriptor = true;
            entry
        };
        let mut directory = Entry::stored("resources/", Vec::new());
        directory.local_extra = info_zip_extra();
        directory.central_extra = info_zip_extra();
        let entries = vec![
            Entry::stored("mimetype", MIMETYPE),
            resaved("document.json", label.document.clone()),
            resaved("meta.json", label.meta.clone()),
            directory,
            resaved(&format!("resources/{}", logo.0), logo.1.clone()),
            resaved("thumbnail.png", thumbnail.clone()),
        ];
        add("valid/resaved-with-deflate.mbs", zip(entries));
    }
    add(
        "valid/archive-comment.mbs",
        archive(&|archive| archive.comment = marker_file("archive comment")),
    );
    add(
        "valid/document-json-variants.mbs",
        changed(DOCUMENT, &|entry| {
            entry.data = edited(
                &label.document,
                "\"version\": 6,",
                b"\"version\": 5, \"version\": 6.0,",
            );
        }),
    );
    add(
        "valid/ratio-at-limit.mbs",
        added(declared("ratio.bin", 1_000, 10)),
    );
    {
        let mut corrupt = Entry::deflated("notes.txt", Vec::new());
        corrupt.compressed = Some(corrupt_deflate());
        corrupt.declared_size = Some(1_000);
        let wrong = Entry::stored(
            format!("resources/{}", "b".repeat(64)),
            marker_file("wrong bytes"),
        );
        add(
            "valid/ignored-entries-not-inflated.mbs",
            zip(plus(plus(base.clone(), corrupt), wrong)),
        );
    }
    add(
        "valid/meta-and-thumbnail-ignored.mbs",
        zip(with(
            with(base.clone(), META, |entry| {
                entry.data = meta_json(&document, Some("2026-12-21T09:30:00Z"));
            }),
            THUMBNAIL,
            |entry| entry.data = png(2048, 1),
        )),
    );
    add(
        "valid/meta-and-thumbnail-not-parsed.mbs",
        zip(with(
            with(base.clone(), META, |entry| {
                entry.data = marker_file("not JSON")
            }),
            THUMBNAIL,
            |entry| entry.data = marker_file("not a PNG"),
        )),
    );
    add(
        "valid/meta-and-thumbnail-crc.mbs",
        zip(with(
            with(base.clone(), META, |entry| {
                entry.crc = Some(crc32(&entry.data) ^ 1)
            }),
            THUMBNAIL,
            |entry| entry.crc = Some(crc32(&entry.data) ^ 1),
        )),
    );
    {
        let mut entries = with(base.clone(), THUMBNAIL, |entry| entry.data = png(10, 1025));
        entries.remove(META);
        add("valid/meta-missing-thumbnail-too-tall.mbs", zip(entries));
    }
    add(
        "valid/thumbnail-at-limit.mbs",
        changed(THUMBNAIL, &|entry| entry.data = png(1, 1024)),
    );
    add(
        "valid/thumbnail-zero-width.mbs",
        changed(THUMBNAIL, &|entry| entry.data = png(0, 10)),
    );

    // Invalid packages, one per refusal.
    add("invalid/empty-file.mbs", Vec::new());
    add("invalid/not-a-zip.mbs", label.flat.clone());
    {
        let whole = zip(base.clone());
        add("invalid/truncated.mbs", whole[..whole.len() - 10].to_vec());
    }
    add(
        "invalid/trailing-bytes.mbs",
        archive(&|archive| archive.trailing = marker_file("after the end record")),
    );
    add(
        "invalid/comment-fake-end-record.mbs",
        archive(&|archive| {
            // The last 22 bytes of the comment look like an end record whose
            // central directory starts past the end of the file.
            let mut fake = b"PK\x05\x06\0\0\0\0\0\0\0\0\0\0\0\0".to_vec();
            fake.extend_from_slice(&0x00FF_FFFFu32.to_le_bytes());
            fake.extend_from_slice(&[0, 0]);
            archive.comment = [marker_file("comment").as_slice(), &fake].concat();
        }),
    );
    add(
        "invalid/short-directory.mbs",
        archive(&|archive| archive.total_entries = Some(6)),
    );
    add(
        "invalid/bytes-before-directory.mbs",
        archive(&|archive| archive.before_directory = marker_file("before the directory")),
    );
    add(
        "invalid/gap-between-entries.mbs",
        changed(DOCUMENT, &|entry| {
            entry.gap_after = marker_file("between entries")
        }),
    );
    {
        // a.txt claims 50 bytes, which run into b.txt's local header.
        let mut overlapping = Entry::stored("a.txt", vec![b'a'; 10]);
        overlapping.declared_size = Some(50);
        overlapping.declared_compressed_size = Some(50);
        add(
            "invalid/overlapping-entries.mbs",
            zip(plus(
                plus(base.clone(), overlapping),
                Entry::stored("b.txt", vec![b'b'; 10]),
            )),
        );
    }
    {
        let mut long = Entry::stored("a.txt", vec![b'a'; 10]);
        long.declared_size = Some(20);
        long.declared_compressed_size = Some(20);
        add("invalid/data-into-directory.mbs", added(long));
    }
    add(
        "invalid/deflate-corrupt.mbs",
        changed(DOCUMENT, &|entry| {
            entry.compressed = Some(corrupt_deflate())
        }),
    );
    add(
        "invalid/deflate-truncated.mbs",
        changed(DOCUMENT, &|entry| {
            let whole = deflate(&entry.data);
            entry.compressed = Some(whole[..whole.len() - 20].to_vec());
        }),
    );
    add(
        "invalid/deflate-trailing-bytes.mbs",
        changed(DOCUMENT, &|entry| {
            entry.compressed = Some([deflate(&entry.data), vec![0; 8]].concat());
        }),
    );
    add(
        "invalid/multiple-disks.mbs",
        archive(&|archive| {
            archive.disk = 1;
            archive.central_directory_disk = 1;
        }),
    );
    add(
        "invalid/entries-on-disk-mismatch.mbs",
        archive(&|archive| archive.entries_on_disk = Some(4)),
    );
    add(
        "invalid/entry-on-disk-1.mbs",
        changed(RESOURCE, &|entry| entry.disk_start = 1),
    );
    add(
        "invalid/zip64.mbs",
        archive(&|archive| archive.zip64 = true),
    );
    add(
        "invalid/zip64-size.mbs",
        changed(RESOURCE, &|entry| entry.declared_size = Some(0xFFFF_FFFF)),
    );
    add(
        "invalid/encrypted.mbs",
        changed(RESOURCE, &|entry| entry.flags |= 1),
    );
    add(
        "invalid/encrypted-strong.mbs",
        changed(RESOURCE, &|entry| entry.flags |= 0x40),
    );
    add(
        "invalid/encrypted-aes.mbs",
        changed(RESOURCE, &|entry| {
            entry.method = 99;
            entry.compressed = Some(entry.data.clone());
        }),
    );
    add(
        "invalid/compression-method.mbs",
        changed(RESOURCE, &|entry| {
            entry.method = 12; // bzip2
            entry.compressed = Some(entry.data.clone());
        }),
    );
    let name = |text: &str| text.replace("M", MARKER).into_bytes();
    add("invalid/name-absolute.mbs", added(unknown(&name("/M.txt"))));
    add(
        "invalid/name-parent.mbs",
        added(unknown(&name("resources/../M.txt"))),
    );
    add(
        "invalid/name-dots-inside.mbs",
        added(unknown(&name("M..txt"))),
    );
    add(
        "invalid/name-backslash.mbs",
        added(unknown(&name("resources\\M.txt"))),
    );
    add("invalid/name-colon.mbs", added(unknown(&name("c:M.txt"))));
    add("invalid/name-nul.mbs", added(unknown(&name("M.txt\0.png"))));
    add("invalid/name-empty.mbs", added(unknown(b"")));
    add(
        "invalid/name-unicode-path-central.mbs",
        changed(RESOURCE, &|entry| {
            entry.central_extra = unicode_path_extra(&entry.name, b"document.json");
        }),
    );
    add(
        "invalid/name-unicode-path-local.mbs",
        changed(RESOURCE, &|entry| {
            entry.local_extra = unicode_path_extra(&entry.name, b"document.json");
        }),
    );
    add(
        "invalid/symlink.mbs",
        added({
            let mut link = Entry::stored(format!("{MARKER}-link"), b"document.json".to_vec());
            link.external = SYMLINK;
            link
        }),
    );
    add(
        "invalid/duplicate-name.mbs",
        added(Entry::deflated("document.json", label.document.clone())),
    );
    add(
        "invalid/local-name-mismatch.mbs",
        changed(RESOURCE, &|entry| {
            entry.local_name = Some(format!("{MARKER}.png").into_bytes());
        }),
    );
    add(
        "invalid/local-method-mismatch.mbs",
        changed(DOCUMENT, &|entry| entry.local_method = Some(0)),
    );
    add(
        "invalid/local-flags-mismatch.mbs",
        changed(DOCUMENT, &|entry| entry.local_flags = Some(0x08)),
    );
    add(
        "invalid/local-crc-mismatch.mbs",
        changed(RESOURCE, &|entry| {
            entry.local_crc = Some(crc32(&entry.data) ^ 1)
        }),
    );
    add(
        "invalid/local-size-mismatch.mbs",
        changed(RESOURCE, &|entry| entry.local_size = Some(74)),
    );
    add(
        "invalid/data-descriptor-mismatch.mbs",
        changed(DOCUMENT, &|entry| {
            entry.data_descriptor = true;
            entry.descriptor_crc = Some(crc32(&entry.data) ^ 1);
        }),
    );
    add("invalid/mimetype-missing.mbs", zip(base[1..].to_vec()));
    {
        let mut entries = base.clone();
        entries.swap(0, 1);
        add("invalid/mimetype-not-first.mbs", zip(entries));
    }
    add(
        "invalid/mimetype-deflated.mbs",
        changed(0, &|entry| entry.method = DEFLATE),
    );
    add(
        "invalid/mimetype-extra-field.mbs",
        changed(0, &|entry| {
            entry.local_extra = info_zip_extra();
            entry.central_extra = info_zip_extra();
        }),
    );
    add(
        "invalid/mimetype-data-descriptor.mbs",
        changed(0, &|entry| entry.data_descriptor = true),
    );
    add(
        "invalid/mimetype-wrong-type.mbs",
        changed(0, &|entry| entry.data = b"application/zip".to_vec()),
    );
    add(
        "invalid/mimetype-after-prefix.mbs",
        archive(&|archive| archive.prefix = vec![0; 16]),
    );
    {
        let mut entries = base.clone();
        entries.remove(DOCUMENT);
        add("invalid/document-missing.mbs", zip(entries));
    }
    let document_is = |data: Vec<u8>| changed(DOCUMENT, &|entry| entry.data = data.clone());
    add(
        "invalid/document-not-json.mbs",
        document_is(marker_file("not JSON")),
    );
    add(
        "invalid/document-schema-invalid.mbs",
        document_is(edited(&label.document, "\"version\": 6", b"\"version\": 5")),
    );
    add(
        "invalid/document-bom.mbs",
        document_is([b"\xEF\xBB\xBF".as_slice(), &label.document].concat()),
    );
    add(
        "invalid/document-invalid-utf8.mbs",
        document_is(edited(&label.document, "mug label\"", b"mug label\xFF\"")),
    );
    add(
        "invalid/document-lone-surrogate.mbs",
        document_is(edited(
            &label.document,
            "mug label\"",
            b"mug label\\udc00\"",
        )),
    );
    let extension = |value: &str| {
        let member = format!("\"extensions\": {{ \"example:value\": {value} }},\n  \"display\"");
        edited(&label.document, "\"display\"", member.as_bytes())
    };
    add(
        "invalid/document-infinite-number.mbs",
        document_is(extension("1e400")),
    );
    add(
        "invalid/document-unsafe-integer.mbs",
        document_is(extension("9007199254740993")),
    );
    add(
        "invalid/document-data-base64.mbs",
        document_is(label.flat.clone()),
    );
    add(
        "invalid/document-data-base64-null.mbs",
        document_is(edited(
            &label.document,
            "\"byteLength\": 73",
            b"\"byteLength\": 73, \"dataBase64\": null",
        )),
    );
    {
        let mut entries = base.clone();
        entries.remove(RESOURCE);
        add("invalid/resource-missing.mbs", zip(entries));
    }
    add(
        "invalid/resource-length.mbs",
        changed(RESOURCE, &|entry| entry.data.push(0)),
    );
    add(
        "invalid/resource-hash.mbs",
        changed(RESOURCE, &|entry| {
            let last = entry.data.len() - 1;
            entry.data[last] ^= 1;
        }),
    );
    add(
        "invalid/crc-mismatch.mbs",
        changed(RESOURCE, &|entry| entry.crc = Some(crc32(&entry.data) ^ 1)),
    );
    add(
        "invalid/document-crc-mismatch.mbs",
        changed(DOCUMENT, &|entry| entry.crc = Some(crc32(&entry.data) ^ 1)),
    );
    add(
        "invalid/stored-size-mismatch.mbs",
        changed(RESOURCE, &|entry| {
            entry.declared_size = Some(entry.data.len() as u32 + 1)
        }),
    );
    add(
        "invalid/inflates-past-declared-size.mbs",
        changed(DOCUMENT, &|entry| {
            entry.declared_size = Some(entry.data.len() as u32 - 100)
        }),
    );
    add(
        "invalid/inflates-short-of-declared-size.mbs",
        changed(DOCUMENT, &|entry| {
            entry.declared_size = Some(entry.data.len() as u32 + 100)
        }),
    );
    add(
        "invalid/lying-declared-size.mbs",
        changed(RESOURCE, &|entry| {
            // Declares the logo's 73 bytes, which the central directory
            // accepts, but inflates to 64 KiB.
            entry.data = vec![0; 64 * 1024];
            entry.method = DEFLATE;
            entry.declared_size = Some(73);
        }),
    );
    // 100 KiB of zeros deflate to a few hundred bytes: refused from the
    // central directory without inflating.
    add(
        "invalid/compression-ratio.mbs",
        added(Entry::deflated(
            format!("{MARKER}.bin"),
            vec![0u8; 100 * 1024],
        )),
    );
    add(
        "invalid/ratio-over-limit.mbs",
        added(declared("ratio.bin", 1_001, 10)),
    );
    add(
        "invalid/document-deflated-past-ratio.mbs",
        changed(DOCUMENT, &|entry| {
            // What a writer that deflates everything makes of a document
            // padded with whitespace: P19 says to store it instead.
            entry.data = [
                entry.data.as_slice(),
                &vec![b' '; DEFLATE_PAST_RATIO_PADDING],
            ]
            .concat();
        }),
    );
    out
}

/// The whitespace after the label's `document.json` in
/// `document-deflated-past-ratio.mbs`: enough for a ratio above 100.
pub const DEFLATE_PAST_RATIO_PADDING: usize = 400 * 1024;

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
