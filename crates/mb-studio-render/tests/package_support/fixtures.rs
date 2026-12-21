// SPDX-License-Identifier: AGPL-3.0-or-later
//! The committed `.mbs` package fixtures, built from the flat v6 fixtures.
//!
//! `examples/write_package_fixtures.rs` writes them to `fixtures/package/`
//! and to this crate's copy; `tests/package_contract.rs` builds them again
//! and fails when a committed file differs. Each invalid fixture is the
//! thermal label package with one change, named after the rule of
//! `schema/studio-package.md` it breaks.

use std::path::Path;

use super::writer::{Archive, DEFLATE, Entry, SYMLINK, info_zip_extra, png};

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

/// The thumbnail of the thermal label: 250 by 150 pixels, its page's shape.
pub fn label_thumbnail() -> Vec<u8> {
    png(250, 150)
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

/// Every committed fixture: its path under `fixtures/package/` and its bytes.
pub fn all(crate_dir: &Path) -> Vec<(String, Vec<u8>)> {
    let label = Parts::load(crate_dir, "label-thermal");
    let leaflet = Parts::load(crate_dir, "leaflet-a5");
    let thumbnail = label_thumbnail();
    // mimetype, document.json, meta.json, thumbnail.png, resources/<logo>.
    let base = label.entries(Some(thumbnail.clone()));
    let logo = label.resources[0].clone();
    const RESOURCE: usize = 4;

    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut add = |name: &str, bytes: Vec<u8>| out.push((name.to_owned(), bytes));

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
    {
        let document: serde_json::Value =
            serde_json::from_slice(&label.document).expect("document.json is JSON");
        let entries = with(
            with(base.clone(), 2, |entry| {
                entry.data = meta_json(&document, Some("2026-12-21T09:30:00Z"));
            }),
            3,
            |entry| entry.data = png(2048, 1),
        );
        add("valid/meta-and-thumbnail-ignored.mbs", zip(entries));
    }

    // Invalid packages, one per refusal.
    add("invalid/not-a-zip.mbs", label.flat.clone());
    {
        let whole = zip(base.clone());
        add("invalid/truncated.mbs", whole[..whole.len() - 10].to_vec());
    }
    add(
        "invalid/multiple-disks.mbs",
        Archive {
            disk: 1,
            central_directory_disk: 1,
            ..Archive::of(base.clone())
        }
        .build(),
    );
    add(
        "invalid/zip64.mbs",
        Archive {
            zip64: true,
            ..Archive::of(base.clone())
        }
        .build(),
    );
    add(
        "invalid/encrypted.mbs",
        zip(with(base.clone(), RESOURCE, |entry| entry.flags |= 1)),
    );
    add(
        "invalid/compression-method.mbs",
        zip(with(base.clone(), RESOURCE, |entry| {
            entry.method = 12; // bzip2
            entry.compressed = Some(entry.data.clone());
        })),
    );
    let unknown = |name: &str| Entry::stored(name, marker_file("unknown entry"));
    add(
        "invalid/name-absolute.mbs",
        zip(plus(base.clone(), unknown(&format!("/{MARKER}.txt")))),
    );
    add(
        "invalid/name-parent.mbs",
        zip(plus(
            base.clone(),
            unknown(&format!("resources/../{MARKER}.txt")),
        )),
    );
    add(
        "invalid/name-backslash.mbs",
        zip(plus(
            base.clone(),
            unknown(&format!("resources\\{MARKER}.txt")),
        )),
    );
    add(
        "invalid/symlink.mbs",
        zip(plus(base.clone(), {
            let mut link = Entry::stored(format!("{MARKER}-link"), b"document.json".to_vec());
            link.external = SYMLINK;
            link
        })),
    );
    add(
        "invalid/duplicate-name.mbs",
        zip(plus(
            base.clone(),
            Entry::deflated("document.json", label.document.clone()),
        )),
    );
    add(
        "invalid/local-name-mismatch.mbs",
        zip(with(base.clone(), RESOURCE, |entry| {
            entry.local_name = Some(format!("{MARKER}.png").into_bytes());
        })),
    );
    add(
        "invalid/local-method-mismatch.mbs",
        zip(with(base.clone(), 1, |entry| entry.local_method = Some(0))),
    );
    add("invalid/mimetype-missing.mbs", zip(base[1..].to_vec()));
    {
        let mut entries = base.clone();
        entries.swap(0, 1);
        add("invalid/mimetype-not-first.mbs", zip(entries));
    }
    add(
        "invalid/mimetype-deflated.mbs",
        zip(with(base.clone(), 0, |entry| entry.method = DEFLATE)),
    );
    add(
        "invalid/mimetype-extra-field.mbs",
        zip(with(base.clone(), 0, |entry| {
            entry.local_extra = info_zip_extra();
            entry.central_extra = info_zip_extra();
        })),
    );
    add(
        "invalid/mimetype-wrong-type.mbs",
        zip(with(base.clone(), 0, |entry| {
            entry.data = b"application/zip".to_vec();
        })),
    );
    {
        let mut entries = base.clone();
        entries.remove(1);
        add("invalid/document-missing.mbs", zip(entries));
    }
    add(
        "invalid/document-not-json.mbs",
        zip(with(base.clone(), 1, |entry| {
            entry.data = marker_file("not JSON")
        })),
    );
    add(
        "invalid/document-schema-invalid.mbs",
        zip(with(base.clone(), 1, |entry| {
            let text = String::from_utf8(label.document.clone()).expect("UTF-8");
            let changed = text.replacen("\"version\": 6", "\"version\": 5", 1);
            assert_ne!(text, changed, "the label names its version");
            entry.data = changed.into_bytes();
        })),
    );
    add(
        "invalid/document-data-base64.mbs",
        zip(with(base.clone(), 1, |entry| {
            entry.data = label.flat.clone()
        })),
    );
    {
        let mut entries = base.clone();
        entries.remove(RESOURCE);
        add("invalid/resource-missing.mbs", zip(entries));
    }
    add(
        "invalid/resource-length.mbs",
        zip(with(base.clone(), RESOURCE, |entry| entry.data.push(0))),
    );
    add(
        "invalid/resource-hash.mbs",
        zip(with(base.clone(), RESOURCE, |entry| {
            let last = entry.data.len() - 1;
            entry.data[last] ^= 1;
        })),
    );
    add(
        "invalid/crc-mismatch.mbs",
        zip(with(base.clone(), RESOURCE, |entry| {
            entry.crc = Some(super::writer::crc32(&entry.data) ^ 1);
        })),
    );
    add(
        "invalid/stored-size-mismatch.mbs",
        zip(with(base.clone(), RESOURCE, |entry| {
            entry.declared_size = Some(entry.data.len() as u32 + 1);
        })),
    );
    add(
        "invalid/inflates-past-declared-size.mbs",
        zip(with(base.clone(), 1, |entry| {
            entry.declared_size = Some(entry.data.len() as u32 - 100);
        })),
    );
    add(
        "invalid/inflates-short-of-declared-size.mbs",
        zip(with(base.clone(), 1, |entry| {
            entry.declared_size = Some(entry.data.len() as u32 + 100);
        })),
    );
    {
        // 100 KiB of zeros deflate to about 640 bytes: a ratio of about 160,
        // refused from the central directory without inflating.
        let bomb = Entry::deflated(format!("{MARKER}.bin"), vec![0u8; 100 * 1024]);
        add(
            "invalid/compression-ratio.mbs",
            zip(plus(base.clone(), bomb)),
        );
    }
    out
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
