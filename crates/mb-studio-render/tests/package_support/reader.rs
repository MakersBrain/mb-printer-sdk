// SPDX-License-Identifier: AGPL-3.0-or-later
//! The reference reader of `schema/studio-package.md`.
//!
//! It applies every rule of the contract in the contract's reading order and
//! returns the first refusal, or the document, its resources and the
//! notices. It is the oracle that E3's TypeScript reader must agree with:
//! for every fixture, the same code, the same `details` and the same notices.
//!
//! Everything is parsed here byte by byte, from the end record to the
//! inflated data, because the rules are about the bytes and a zip library
//! hides some of them (`zip` keeps one entry per name, so it cannot report a
//! duplicate, and it reads Unicode Path extra fields as names). The reader
//! never panics on any input. `tests/package_contract.rs` opens every
//! package this reader accepts with the `zip` crate as a second opinion,
//! which must agree on every entry and every byte.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use flate2::{Decompress, FlushDecompress, Status};
use serde_json::Value;

use super::fixtures::{MIMETYPE, sha256_hex};

pub const MAX_PACKAGE_BYTES: u64 = 500_000_000;
pub const MAX_ENTRIES: u64 = 1_004;
pub const MAX_DOCUMENT_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_RESOURCE_BYTES: u64 = 50 * 1024 * 1024;
pub const MAX_TOTAL_UNCOMPRESSED: u64 = 500_000_000;
pub const MAX_RATIO: u64 = 100;
pub const MAX_META_BYTES: u64 = 64 * 1024;
pub const MAX_THUMBNAIL_BYTES: u64 = 512 * 1024;
pub const MAX_THUMBNAIL_SIDE: u32 = 1_024;

/// Every code a reader reports: refusals, then notices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Code {
    TooLarge,
    Malformed,
    Zip64,
    MultipleDisks,
    TooManyEntries,
    Encrypted,
    CompressionMethod,
    UnsafeName,
    Symlink,
    DuplicateName,
    EntryTooLarge,
    CompressionRatio,
    TotalTooLarge,
    LocalHeaderMismatch,
    Mimetype,
    MissingDocument,
    DocumentInvalid,
    DataBase64,
    MissingResource,
    ResourceLength,
    ResourceHash,
    SizeMismatch,
    CrcMismatch,
    UnknownEntry,
    UnreferencedResource,
    MetaIgnored,
    ThumbnailIgnored,
}

impl Code {
    pub const ALL: [Code; 27] = [
        Code::TooLarge,
        Code::Malformed,
        Code::Zip64,
        Code::MultipleDisks,
        Code::TooManyEntries,
        Code::Encrypted,
        Code::CompressionMethod,
        Code::UnsafeName,
        Code::Symlink,
        Code::DuplicateName,
        Code::EntryTooLarge,
        Code::CompressionRatio,
        Code::TotalTooLarge,
        Code::LocalHeaderMismatch,
        Code::Mimetype,
        Code::MissingDocument,
        Code::DocumentInvalid,
        Code::DataBase64,
        Code::MissingResource,
        Code::ResourceLength,
        Code::ResourceHash,
        Code::SizeMismatch,
        Code::CrcMismatch,
        Code::UnknownEntry,
        Code::UnreferencedResource,
        Code::MetaIgnored,
        Code::ThumbnailIgnored,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Code::TooLarge => "package.too_large",
            Code::Malformed => "package.malformed",
            Code::Zip64 => "package.zip64",
            Code::MultipleDisks => "package.multiple_disks",
            Code::TooManyEntries => "package.too_many_entries",
            Code::Encrypted => "package.encrypted",
            Code::CompressionMethod => "package.compression_method",
            Code::UnsafeName => "package.unsafe_name",
            Code::Symlink => "package.symlink",
            Code::DuplicateName => "package.duplicate_name",
            Code::EntryTooLarge => "package.entry_too_large",
            Code::CompressionRatio => "package.compression_ratio",
            Code::TotalTooLarge => "package.total_too_large",
            Code::LocalHeaderMismatch => "package.local_header_mismatch",
            Code::Mimetype => "package.mimetype",
            Code::MissingDocument => "package.missing_document",
            Code::DocumentInvalid => "package.document_invalid",
            Code::DataBase64 => "package.data_base64",
            Code::MissingResource => "package.missing_resource",
            Code::ResourceLength => "package.resource_length",
            Code::ResourceHash => "package.resource_hash",
            Code::SizeMismatch => "package.size_mismatch",
            Code::CrcMismatch => "package.crc_mismatch",
            Code::UnknownEntry => "package.unknown_entry",
            Code::UnreferencedResource => "package.unreferenced_resource",
            Code::MetaIgnored => "package.meta_ignored",
            Code::ThumbnailIgnored => "package.thumbnail_ignored",
        }
    }

    /// The fixed message of the code. Messages never carry anything read
    /// from the package.
    pub fn message(self) -> &'static str {
        match self {
            Code::TooLarge => "The package is larger than 500 MB.",
            Code::Malformed => "The package is not a readable zip file.",
            Code::Zip64 => "The package uses ZIP64, which Studio packages never need.",
            Code::MultipleDisks => "The package is split across several disks.",
            Code::TooManyEntries => "The package has more than 1,004 entries.",
            Code::Encrypted => "The package has an encrypted entry.",
            Code::CompressionMethod => {
                "An entry uses a compression method other than stored or deflate."
            }
            Code::UnsafeName => {
                "An entry name is absolute, could reach outside the package, or is changed by an extra field."
            }
            Code::Symlink => "An entry is a symbolic link.",
            Code::DuplicateName => "Two entries have the same name.",
            Code::EntryTooLarge => "An entry is larger than its limit.",
            Code::CompressionRatio => {
                "An entry would inflate to more than 100 times its compressed size."
            }
            Code::TotalTooLarge => "The entries inflate to more than 500 MB in total.",
            Code::LocalHeaderMismatch => "A local header does not match the central directory.",
            Code::Mimetype => "The package does not start with the Studio mimetype entry.",
            Code::MissingDocument => "The package has no document.json.",
            Code::DocumentInvalid => "document.json is not a valid Studio v6 document.",
            Code::DataBase64 => {
                "A resource in document.json carries dataBase64, which a package keeps in resources/."
            }
            Code::MissingResource => "A resource of the document has no entry in resources/.",
            Code::ResourceLength => "A resource entry's length is not the resource's byteLength.",
            Code::ResourceHash => "A resource entry's bytes do not hash to its name.",
            Code::SizeMismatch => "An entry's data is not the size the central directory declares.",
            Code::CrcMismatch => "An entry's data does not match its CRC-32.",
            Code::UnknownEntry => "An entry the package format does not define was ignored.",
            Code::UnreferencedResource => {
                "A resource entry the document does not name was ignored."
            }
            Code::MetaIgnored => {
                "meta.json is missing, unreadable or disagrees with document.json, so document.json was used."
            }
            Code::ThumbnailIgnored => {
                "thumbnail.png is not a PNG within the size limits and was ignored."
            }
        }
    }

    pub fn is_notice(self) -> bool {
        matches!(
            self,
            Code::UnknownEntry
                | Code::UnreferencedResource
                | Code::MetaIgnored
                | Code::ThumbnailIgnored
        )
    }
}

/// A refusal or a notice, in the shape of the wire error of the
/// architecture plan, 8.2: a code, its fixed message, and `details` limited
/// to an item index and a schema field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub code: Code,
    /// The entry's index in the central directory, or for `field:
    /// "resources"` the index in `document.json`'s `resources`.
    pub item: Option<usize>,
    pub field: Option<&'static str>,
}

impl Report {
    fn new(code: Code) -> Self {
        Self {
            code,
            item: None,
            field: None,
        }
    }

    fn entry(code: Code, item: usize) -> Self {
        Self {
            code,
            item: Some(item),
            field: None,
        }
    }

    fn resource(code: Code, item: usize) -> Self {
        Self {
            code,
            item: Some(item),
            field: Some("resources"),
        }
    }

    /// The wire form: `{ version: 1, code, message, details? }`.
    pub fn wire(&self) -> Value {
        let mut error = serde_json::json!({
            "version": 1,
            "code": self.code.as_str(),
            "message": self.code.message(),
        });
        let mut details = serde_json::Map::new();
        if let Some(item) = self.item {
            details.insert("item".into(), item.into());
        }
        if let Some(field) = self.field {
            details.insert("field".into(), field.into());
        }
        if !details.is_empty() {
            error["details"] = Value::Object(details);
        }
        error
    }
}

/// A package that was read: its document, the resources it names, and the
/// notices, sorted by item (none first), then by code.
pub struct Package {
    pub document: Value,
    pub resources: BTreeMap<String, Vec<u8>>,
    pub notices: Vec<Report>,
    /// Every entry in central-directory order, for the writer check and the
    /// comparison with the `zip` crate.
    pub entries: Vec<EntryInfo>,
}

/// What the reader found for one entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryInfo {
    pub name: Vec<u8>,
    pub method: u16,
    pub crc: u32,
    pub compressed: u64,
    pub size: u64,
    pub local_offset: u64,
    pub data_start: u64,
}

/// One central-directory entry, with what its local header says.
struct Entry {
    made_by: u16,
    flags: u16,
    method: u16,
    crc: u32,
    compressed: u64,
    size: u64,
    name: Vec<u8>,
    central_extra: Vec<u8>,
    disk_start: u16,
    external: u32,
    local_offset: u64,
    local_extra: Vec<u8>,
    data_start: u64,
}

#[derive(PartialEq, Eq)]
enum Role {
    Mimetype,
    Document,
    Meta,
    Thumbnail,
    Resource(String),
    Unknown,
}

fn role(name: &[u8]) -> Role {
    match name {
        b"mimetype" => Role::Mimetype,
        b"document.json" => Role::Document,
        b"meta.json" => Role::Meta,
        b"thumbnail.png" => Role::Thumbnail,
        _ => match name.strip_prefix(b"resources/") {
            Some(hash)
                if hash.len() == 64
                    && hash
                        .iter()
                        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) =>
            {
                Role::Resource(String::from_utf8(hash.to_vec()).expect("ASCII"))
            }
            _ => Role::Unknown,
        },
    }
}

fn u16_at(bytes: &[u8], at: u64) -> Option<u16> {
    let at = usize::try_from(at).ok()?;
    Some(u16::from_le_bytes(
        bytes.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn u32_at(bytes: &[u8], at: u64) -> Option<u32> {
    let at = usize::try_from(at).ok()?;
    Some(u32::from_le_bytes(
        bytes.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn slice(bytes: &[u8], at: u64, length: u64) -> Option<&[u8]> {
    let at = usize::try_from(at).ok()?;
    let length = usize::try_from(length).ok()?;
    bytes.get(at..at.checked_add(length)?)
}

/// P1: the end record is the last 22 bytes plus its comment, so it is the
/// signature at the offset where the comment length reaches exactly the end
/// of the file, searched from the end.
fn find_end_record(bytes: &[u8]) -> Option<u64> {
    let length = bytes.len() as u64;
    if length < 22 {
        return None;
    }
    let lowest = length.saturating_sub(22 + 0xFFFF);
    (lowest..=length - 22).rev().find(|&at| {
        u32_at(bytes, at) == Some(0x0605_4b50)
            && u16_at(bytes, at + 20).is_some_and(|comment| at + 22 + u64::from(comment) == length)
    })
}

fn is_unsafe_name(name: &[u8]) -> bool {
    name.is_empty()
        || name[0] == b'/'
        || name.contains(&b'\\')
        || name.contains(&b':')
        || name.contains(&0)
        || name.windows(2).any(|pair| pair == b"..")
}

/// P6: whether an Info-ZIP Unicode Path extra field (0x7075) in `extra`
/// gives a name other than `name`. The extra field is a run of records (ID,
/// length, data); a record that runs past the end ends the walk.
fn renames(extra: &[u8], name: &[u8]) -> bool {
    let mut at = 0;
    while at + 4 <= extra.len() {
        let id = u16::from_le_bytes([extra[at], extra[at + 1]]);
        let length = usize::from(u16::from_le_bytes([extra[at + 2], extra[at + 3]]));
        let Some(data) = extra.get(at + 4..at + 4 + length) else {
            return false;
        };
        // Version (1 byte), CRC-32 of the header name (4 bytes), the name.
        if id == 0x7075 && data.get(5..) != Some(name) {
            return true;
        }
        at += 4 + length;
    }
    false
}

fn is_symlink(entry: &Entry) -> bool {
    entry.made_by >> 8 == 3 && (entry.external >> 16) & 0o170_000 == 0o120_000
}

/// The flag bits P9 compares: encrypted (0), data descriptor (3), strong
/// encryption (6).
const COMPARED_FLAGS: u16 = 0x49;

/// Steps 1 to 5 of the reading order: everything that is checked without
/// inflating a byte.
fn read_structure(bytes: &[u8]) -> Result<Vec<Entry>, Report> {
    let malformed = || Report::new(Code::Malformed);

    // Step 1: the file.
    if bytes.len() as u64 > MAX_PACKAGE_BYTES {
        return Err(Report::new(Code::TooLarge));
    }

    // Step 2: the end record.
    let end = find_end_record(bytes).ok_or_else(malformed)?;
    let field16 = |offset: u64| u16_at(bytes, end + offset).expect("inside the end record");
    let field32 = |offset: u64| u32_at(bytes, end + offset).expect("inside the end record");
    let (disk, directory_disk, on_disk, total) = (field16(4), field16(6), field16(8), field16(10));
    let (directory_size, directory_offset) = (u64::from(field32(12)), u64::from(field32(16)));
    let locator = end >= 20 && u32_at(bytes, end - 20) == Some(0x0706_4b50);
    if locator
        || [disk, directory_disk, on_disk, total].contains(&0xFFFF)
        || [directory_size, directory_offset].contains(&0xFFFF_FFFF)
    {
        return Err(Report::new(Code::Zip64));
    }
    if disk != 0 || directory_disk != 0 || on_disk != total {
        return Err(Report::new(Code::MultipleDisks));
    }
    if u64::from(total) > MAX_ENTRIES {
        return Err(Report::new(Code::TooManyEntries));
    }
    // The central directory ends where the end record starts.
    if directory_offset + directory_size != end {
        return Err(malformed());
    }

    // Step 3: parse the central directory.
    let mut entries = Vec::new();
    let mut at = directory_offset;
    for _ in 0..total {
        if at + 46 > end || u32_at(bytes, at) != Some(0x0201_4b50) {
            return Err(malformed());
        }
        let get16 = |offset: u64| u16_at(bytes, at + offset).expect("inside the directory");
        let get32 = |offset: u64| u32_at(bytes, at + offset).expect("inside the directory");
        let (name_length, extra_length, comment_length) = (
            u64::from(get16(28)),
            u64::from(get16(30)),
            u64::from(get16(32)),
        );
        let next = at + 46 + name_length + extra_length + comment_length;
        if next > end {
            return Err(malformed());
        }
        entries.push(Entry {
            made_by: get16(4),
            flags: get16(8),
            method: get16(10),
            crc: get32(16),
            compressed: u64::from(get32(20)),
            size: u64::from(get32(24)),
            name: slice(bytes, at + 46, name_length).expect("inside").to_vec(),
            central_extra: slice(bytes, at + 46 + name_length, extra_length)
                .expect("inside")
                .to_vec(),
            disk_start: get16(34),
            external: get32(38),
            local_offset: u64::from(get32(42)),
            local_extra: Vec::new(),
            data_start: 0,
        });
        at = next;
    }
    if at != end {
        return Err(malformed());
    }

    // Step 3, continued: each entry in order, first failing check wins.
    let mut seen = BTreeSet::new();
    for (index, entry) in entries.iter().enumerate() {
        let refuse = |code| Err(Report::entry(code, index));
        if entry.disk_start != 0 {
            return refuse(Code::MultipleDisks);
        }
        if [entry.compressed, entry.size, entry.local_offset].contains(&0xFFFF_FFFF) {
            return refuse(Code::Zip64);
        }
        if entry.flags & 0x41 != 0 || entry.method == 99 {
            return refuse(Code::Encrypted);
        }
        if entry.method != 0 && entry.method != 8 {
            return refuse(Code::CompressionMethod);
        }
        if is_unsafe_name(&entry.name) || renames(&entry.central_extra, &entry.name) {
            return refuse(Code::UnsafeName);
        }
        if is_symlink(entry) {
            return refuse(Code::Symlink);
        }
        if !seen.insert(entry.name.clone()) {
            return refuse(Code::DuplicateName);
        }
        if entry.method == 0 && entry.compressed != entry.size {
            return refuse(Code::SizeMismatch);
        }
        let cap = match role(&entry.name) {
            Role::Document => Some(MAX_DOCUMENT_BYTES),
            Role::Resource(_) => Some(MAX_RESOURCE_BYTES),
            _ => None,
        };
        if cap.is_some_and(|cap| entry.size > cap) {
            return refuse(Code::EntryTooLarge);
        }
        if entry.size > MAX_RATIO * entry.compressed {
            return refuse(Code::CompressionRatio);
        }
    }

    // Step 4: the total.
    if entries.iter().map(|entry| entry.size).sum::<u64>() > MAX_TOTAL_UNCOMPRESSED {
        return Err(Report::new(Code::TotalTooLarge));
    }

    // Step 5: local headers and data descriptors.
    let mut ranges: Vec<(u64, u64)> = Vec::new();
    for (index, entry) in entries.iter_mut().enumerate() {
        let at = entry.local_offset;
        if at + 30 > directory_offset || u32_at(bytes, at) != Some(0x0403_4b50) {
            return Err(malformed());
        }
        let get16 = |offset: u64| u16_at(bytes, at + offset).expect("inside");
        let get32 = |offset: u64| u32_at(bytes, at + offset).expect("inside");
        let (local_flags, local_method) = (get16(6), get16(8));
        let (local_crc, local_compressed, local_size) = (get32(14), get32(18), get32(22));
        let name_length = u64::from(get16(26));
        let extra_length = u64::from(get16(28));
        entry.data_start = at + 30 + name_length + extra_length;
        let data_end = entry.data_start + entry.compressed;
        if data_end > directory_offset {
            return Err(malformed());
        }
        // A data descriptor: an optional signature, then CRC-32 and sizes.
        let descriptor = if entry.flags & 0x08 != 0 {
            let signed = u32_at(bytes, data_end) == Some(0x0807_4b50);
            let start = data_end + if signed { 4 } else { 0 };
            if start + 12 > directory_offset {
                return Err(malformed());
            }
            Some((start, start + 12))
        } else {
            None
        };
        ranges.push((at, descriptor.map_or(data_end, |(_, end)| end)));

        let local_name = slice(bytes, at + 30, name_length).expect("inside");
        entry.local_extra = slice(bytes, at + 30 + name_length, extra_length)
            .expect("inside")
            .to_vec();
        let values_agree = match descriptor {
            None => {
                (
                    local_crc,
                    u64::from(local_compressed),
                    u64::from(local_size),
                ) == (entry.crc, entry.compressed, entry.size)
            }
            Some((start, _)) => {
                let read = |offset| u64::from(u32_at(bytes, start + offset).expect("inside"));
                (read(0), read(4), read(8)) == (u64::from(entry.crc), entry.compressed, entry.size)
            }
        };
        if local_name != entry.name.as_slice()
            || local_method != entry.method
            || local_flags & COMPARED_FLAGS != entry.flags & COMPARED_FLAGS
            || !values_agree
        {
            return Err(Report::entry(Code::LocalHeaderMismatch, index));
        }
        if renames(&entry.local_extra, &entry.name) {
            return Err(Report::entry(Code::UnsafeName, index));
        }
    }
    // The entries follow each other with nothing between them or before the
    // central directory, and do not overlap.
    ranges.sort();
    let tiled = ranges.windows(2).all(|pair| pair[0].1 == pair[1].0)
        && ranges.last().is_none_or(|last| last.1 == directory_offset);
    if !tiled {
        return Err(malformed());
    }
    Ok(entries)
}

/// P11: the bytes of one entry, inflated at most one byte past the size the
/// central directory declares, which step 3 held to 100 times the
/// compressed size.
fn read_entry(bytes: &[u8], entries: &[Entry], index: usize) -> Result<Vec<u8>, Report> {
    let entry = &entries[index];
    let refuse = |code| Report::entry(code, index);
    let raw = slice(bytes, entry.data_start, entry.compressed).expect("checked in step 5");
    let data = if entry.method == 0 {
        raw.to_vec()
    } else {
        let limit = entry.size + 1;
        let mut out: Vec<u8> = Vec::new();
        let mut inflater = Decompress::new(false);
        loop {
            // Never ask for more than the declared size plus one byte, so
            // nothing past that byte is ever examined.
            let room = (limit - out.len() as u64).min(64 * 1024) as usize;
            let mut chunk = vec![0u8; room];
            let (before_in, before_out) = (inflater.total_in(), inflater.total_out());
            let input = &raw[before_in as usize..];
            let status = inflater
                .decompress(input, &mut chunk, FlushDecompress::None)
                .map_err(|_| refuse(Code::Malformed))?;
            let produced = (inflater.total_out() - before_out) as usize;
            out.extend_from_slice(&chunk[..produced]);
            if out.len() as u64 > entry.size {
                return Err(refuse(Code::SizeMismatch));
            }
            match status {
                Status::StreamEnd => break,
                _ if produced == 0 && inflater.total_in() == before_in => {
                    // The compressed bytes ran out before the final block.
                    return Err(refuse(Code::Malformed));
                }
                _ => {}
            }
        }
        if inflater.total_in() != raw.len() as u64 {
            // Bytes after the final block.
            return Err(refuse(Code::Malformed));
        }
        out
    };
    if data.len() as u64 != entry.size {
        return Err(refuse(Code::SizeMismatch));
    }
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(&data);
    if hasher.finalize() != entry.crc {
        return Err(refuse(Code::CrcMismatch));
    }
    Ok(data)
}

/// The largest integer a JSON number may hold, as in I-JSON (RFC 7493).
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// P13: JSON as `document.json` and `meta.json` hold it. UTF-8 without a
/// byte-order mark, decoded strictly; no lone surrogate; finite numbers; a
/// member that appears twice keeps its last value (serde_json's map does
/// that); a number without a fractional part is an integer, and integers
/// stay within +-(2^53 - 1). `None` when the bytes break any of this.
pub fn parse_json(bytes: &[u8]) -> Option<Value> {
    if bytes.starts_with(b"\xEF\xBB\xBF") {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    // serde_json refuses lone surrogates and numbers out of the f64 range.
    let mut value: Value = serde_json::from_str(text).ok()?;
    normalise_numbers(&mut value).then_some(value)
}

fn normalise_numbers(value: &mut Value) -> bool {
    match value {
        Value::Array(items) => items.iter_mut().all(normalise_numbers),
        Value::Object(members) => members.values_mut().all(normalise_numbers),
        Value::Number(number) => {
            let float = number.as_f64().expect("every JSON number has an f64 value");
            if !float.is_finite() {
                return false;
            }
            if let Some(integer) = number.as_i64() {
                return integer.unsigned_abs() <= MAX_SAFE_INTEGER as u64;
            }
            if number.is_u64() {
                return false; // above i64::MAX, so above 2^53 - 1
            }
            if float.fract() == 0.0 {
                if float.abs() > MAX_SAFE_INTEGER {
                    return false;
                }
                *value = Value::from(float as i64);
            }
            true
        }
        _ => true,
    }
}

fn schema_validator() -> &'static jsonschema::Validator {
    static VALIDATOR: OnceLock<jsonschema::Validator> = OnceLock::new();
    VALIDATOR.get_or_init(|| {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/schema/studio-v6.schema.json");
        let text = std::fs::read_to_string(path).expect("the v6 schema");
        let schema: Value = serde_json::from_str(&text).expect("the v6 schema is JSON");
        jsonschema::draft202012::options()
            .should_validate_formats(true)
            .build(&schema)
            .expect("the v6 schema compiles")
    })
}

/// P13 and P14: `document.json` is a v6 document without `dataBase64`.
///
/// Until E1-05 lands, this checks the JSON against the v6 schema with
/// `jsonschema` 0.33, as `tests/schema.rs` does. E1-05 replaces the schema
/// check with `model::validate(json, Container::Package, &DocumentLimits)`,
/// which adds rules 1 to 9 of `schema/studio-v6.md`, and maps any failure to
/// `package.document_invalid`. For a reader to agree with this one, E1-05
/// must validate the value `parse_json` returns, not the raw text: duplicate
/// members are resolved (last wins) and integral floats such as `6.0` are
/// integers before the schema and the typed deserialisation see them. The
/// `dataBase64` check stays in front of it, so the code of that refusal does
/// not depend on the order of E1-05's checks.
pub fn validate_document_json(bytes: &[u8]) -> Result<Value, Report> {
    let document = parse_json(bytes).ok_or(Report::new(Code::DocumentInvalid))?;
    if let Some(index) = document
        .get("resources")
        .and_then(Value::as_array)
        .and_then(|resources| {
            resources
                .iter()
                .position(|resource| resource.get("dataBase64").is_some())
        })
    {
        return Err(Report::resource(Code::DataBase64, index));
    }
    if !schema_validator().is_valid(&document) {
        return Err(Report::new(Code::DocumentInvalid));
    }
    Ok(document)
}

fn is_thumbnail(png: &[u8]) -> bool {
    if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" || &png[8..16] != b"\0\0\0\x0dIHDR" {
        return false;
    }
    let width = u32::from_be_bytes(png[16..20].try_into().expect("four bytes"));
    let height = u32::from_be_bytes(png[20..24].try_into().expect("four bytes"));
    (1..=MAX_THUMBNAIL_SIDE).contains(&width) && (1..=MAX_THUMBNAIL_SIDE).contains(&height)
}

/// P17: values compare as JSON values after `parse_json`: numbers by value,
/// strings code point for code point.
fn meta_agrees(meta: &[u8], document: &Value) -> bool {
    let Some(meta) = parse_json(meta) else {
        return false;
    };
    let same = |key: &str, theirs: &Value| meta.get(key).is_some_and(|ours| ours == theirs);
    meta["generator"]["name"].is_string()
        && meta["generator"]["version"].is_string()
        && same("schemaVersion", &document["version"])
        && same("createdAt", &document["createdAt"])
        && same("modifiedAt", &document["modifiedAt"])
}

/// Reads a package as `schema/studio-package.md` says, loading every
/// resource the document names.
pub fn read_package(bytes: &[u8]) -> Result<Package, Report> {
    let entries = read_structure(bytes)?;

    // Step 6: the mimetype.
    let first = entries.first().ok_or(Report::new(Code::Mimetype))?;
    if first.name != b"mimetype"
        || first.local_offset != 0
        || first.method != 0
        || first.flags & 0x08 != 0
        || !first.central_extra.is_empty()
        || !first.local_extra.is_empty()
        || first.size != MIMETYPE.len() as u64
    {
        return Err(Report::new(Code::Mimetype));
    }
    if read_entry(bytes, &entries, 0)? != MIMETYPE {
        return Err(Report::new(Code::Mimetype));
    }

    let find = |wanted: &Role| {
        entries
            .iter()
            .position(|entry| role(&entry.name) == *wanted)
    };

    // Step 7: document.json.
    let document_index = find(&Role::Document).ok_or(Report::new(Code::MissingDocument))?;
    let document = validate_document_json(&read_entry(bytes, &entries, document_index)?)?;

    // Step 8: the resources the document names, in its order.
    let mut resources = BTreeMap::new();
    let named = document["resources"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for (index, resource) in named.iter().enumerate() {
        let hash = resource["sha256"]
            .as_str()
            .expect("the schema requires sha256");
        let byte_length = resource["byteLength"]
            .as_u64()
            .expect("the schema requires byteLength");
        let entry = find(&Role::Resource(hash.to_owned()))
            .ok_or(Report::resource(Code::MissingResource, index))?;
        if entries[entry].size != byte_length {
            return Err(Report::resource(Code::ResourceLength, index));
        }
        let bytes = read_entry(bytes, &entries, entry)?;
        if sha256_hex(&bytes) != hash {
            return Err(Report::resource(Code::ResourceHash, index));
        }
        resources.insert(hash.to_owned(), bytes);
    }

    // Step 9: notices. Nothing from here on refuses the package.
    let mut notices = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        match role(&entry.name) {
            Role::Unknown => notices.push(Report::entry(Code::UnknownEntry, index)),
            Role::Resource(hash) if !resources.contains_key(&hash) => {
                notices.push(Report::entry(Code::UnreferencedResource, index));
            }
            _ => {}
        }
    }
    match find(&Role::Meta) {
        None => notices.push(Report::new(Code::MetaIgnored)),
        Some(index) => {
            let agrees = entries[index].size <= MAX_META_BYTES
                && read_entry(bytes, &entries, index)
                    .is_ok_and(|meta| meta_agrees(&meta, &document));
            if !agrees {
                notices.push(Report::entry(Code::MetaIgnored, index));
            }
        }
    }
    if let Some(index) = find(&Role::Thumbnail) {
        let usable = entries[index].size <= MAX_THUMBNAIL_BYTES
            && read_entry(bytes, &entries, index).is_ok_and(|png| is_thumbnail(&png));
        if !usable {
            notices.push(Report::entry(Code::ThumbnailIgnored, index));
        }
    }
    notices.sort_by_key(|notice| (notice.item, notice.code));

    Ok(Package {
        document,
        resources,
        notices,
        entries: entries
            .iter()
            .map(|entry| EntryInfo {
                name: entry.name.clone(),
                method: entry.method,
                crc: entry.crc,
                compressed: entry.compressed,
                size: entry.size,
                local_offset: entry.local_offset,
                data_start: entry.data_start,
            })
            .collect(),
    })
}

/// The writer rules (P19): what a package Studio writes looks like, beyond
/// what a reader accepts. Returns the first rule broken.
pub fn check_writer_rules(bytes: &[u8]) -> Result<(), String> {
    let package = read_package(bytes).map_err(|report| format!("refused: {report:?}"))?;
    if !package.notices.is_empty() {
        return Err(format!("notices: {:?}", package.notices));
    }
    let names: Vec<&[u8]> = package
        .entries
        .iter()
        .map(|entry| entry.name.as_slice())
        .collect();
    let mut expected: Vec<Vec<u8>> = vec![
        b"mimetype".to_vec(),
        b"document.json".to_vec(),
        b"meta.json".to_vec(),
    ];
    if names.contains(&b"thumbnail.png".as_slice()) {
        expected.push(b"thumbnail.png".to_vec());
    }
    expected.extend(
        package
            .resources
            .keys()
            .map(|hash| format!("resources/{hash}").into_bytes()),
    );
    if names != expected.iter().map(Vec::as_slice).collect::<Vec<_>>() {
        return Err("entries are not in the writer's order".into());
    }
    for entry in &package.entries {
        let text = entry.name == b"document.json" || entry.name == b"meta.json";
        if entry.method != 0 && !text {
            return Err(format!(
                "{} is not stored",
                String::from_utf8_lossy(&entry.name)
            ));
        }
    }
    Ok(())
}
