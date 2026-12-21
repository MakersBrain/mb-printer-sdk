// SPDX-License-Identifier: AGPL-3.0-or-later
//! A zip writer for the package fixtures, written out field by field so that
//! a fixture can break exactly one rule of `schema/studio-package.md`.
//!
//! It depends on no compressor: `deflate` below is a small encoder of its own
//! (greedy LZ77, then one fixed- or dynamic-Huffman block, whichever is
//! shorter), so the bytes of a committed fixture do not change with the
//! version or the backend of a zlib library, and running the generator twice
//! gives identical files.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

/// The date and time of every entry: 2026-12-20 10:00:00 in MS-DOS format,
/// the `createdAt` of the v6 fixtures.
const DOS_TIME: u16 = 10 << 11;
const DOS_DATE: u16 = ((2026 - 1980) << 9) | (12 << 5) | 20;

/// Unix (3) in the high byte, zip specification 2.0 in the low byte.
const MADE_BY_UNIX: u16 = (3 << 8) | 20;
/// A regular file, `rw-r--r--`.
pub const REGULAR_FILE: u32 = 0o100_644 << 16;
/// A directory, `rwxr-xr-x`, with the MS-DOS directory bit.
pub const DIRECTORY: u32 = (0o040_755 << 16) | 0x10;
/// A symbolic link, `rwxrwxrwx`.
pub const SYMLINK: u32 = 0o120_777 << 16;

pub const STORED: u16 = 0;
pub const DEFLATE: u16 = 8;

/// One entry, with every field a fixture may need to get wrong.
#[derive(Clone)]
pub struct Entry {
    pub name: Vec<u8>,
    /// The uncompressed bytes. The CRC-32 and the sizes are computed from
    /// them unless overridden.
    pub data: Vec<u8>,
    pub method: u16,
    /// The compressed bytes, when they are not what `method` makes of `data`.
    pub compressed: Option<Vec<u8>>,
    pub flags: u16,
    pub crc: Option<u32>,
    /// The uncompressed size written in both headers, when it is not
    /// `data.len()`.
    pub declared_size: Option<u32>,
    /// The compressed size written in both headers, when it is not the
    /// length of the compressed bytes.
    pub declared_compressed_size: Option<u32>,
    /// Header fields that differ in the local header only.
    pub local_name: Option<Vec<u8>>,
    pub local_method: Option<u16>,
    pub local_flags: Option<u16>,
    pub local_crc: Option<u32>,
    pub local_size: Option<u32>,
    pub local_extra: Vec<u8>,
    pub central_extra: Vec<u8>,
    /// Write a data descriptor after the data, with zero sizes and CRC in the
    /// local header, as streaming zip writers do.
    pub data_descriptor: bool,
    /// The CRC-32 written in the data descriptor, when it differs.
    pub descriptor_crc: Option<u32>,
    pub external: u32,
    pub disk_start: u16,
    /// Bytes written after this entry (and its data descriptor).
    pub gap_after: Vec<u8>,
}

impl Entry {
    pub fn new(name: impl AsRef<[u8]>, data: impl Into<Vec<u8>>, method: u16) -> Self {
        let name = name.as_ref().to_vec();
        let external = if name.ends_with(b"/") {
            DIRECTORY
        } else {
            REGULAR_FILE
        };
        Self {
            name,
            data: data.into(),
            method,
            compressed: None,
            flags: 0,
            crc: None,
            declared_size: None,
            declared_compressed_size: None,
            local_name: None,
            local_method: None,
            local_flags: None,
            local_crc: None,
            local_size: None,
            local_extra: Vec::new(),
            central_extra: Vec::new(),
            data_descriptor: false,
            descriptor_crc: None,
            external,
            disk_start: 0,
            gap_after: Vec::new(),
        }
    }

    pub fn stored(name: impl AsRef<[u8]>, data: impl Into<Vec<u8>>) -> Self {
        Self::new(name, data, STORED)
    }

    pub fn deflated(name: impl AsRef<[u8]>, data: impl Into<Vec<u8>>) -> Self {
        Self::new(name, data, DEFLATE)
    }

    fn compressed_bytes(&self) -> Vec<u8> {
        match (&self.compressed, self.method) {
            (Some(bytes), _) => bytes.clone(),
            (None, DEFLATE) => deflate(&self.data),
            (None, _) => self.data.clone(),
        }
    }
}

/// Archive-level fields, for the fixtures that break the end record.
#[derive(Clone, Default)]
pub struct Archive {
    pub entries: Vec<Entry>,
    /// Bytes before the first entry.
    pub prefix: Vec<u8>,
    /// Bytes between the last entry and the central directory.
    pub before_directory: Vec<u8>,
    pub disk: u16,
    pub central_directory_disk: u16,
    /// The entry count of this disk, when it differs from the total.
    pub entries_on_disk: Option<u16>,
    /// The total entry count, when it differs from the entries written.
    pub total_entries: Option<u16>,
    /// Write a ZIP64 end record and locator, and 0xFFFF / 0xFFFFFFFF in the
    /// classic end record, as a ZIP64 writer does.
    pub zip64: bool,
    pub comment: Vec<u8>,
    /// Bytes after the end record.
    pub trailing: Vec<u8>,
}

impl Archive {
    pub fn of(entries: Vec<Entry>) -> Self {
        Self {
            entries,
            ..Self::default()
        }
    }

    pub fn build(&self) -> Vec<u8> {
        let mut out = self.prefix.clone();
        let mut central = Vec::new();
        for entry in &self.entries {
            let compressed = entry.compressed_bytes();
            let crc = entry.crc.unwrap_or_else(|| crc32(&entry.data));
            let size = entry.declared_size.unwrap_or(len32(entry.data.len()));
            let compressed_size = entry
                .declared_compressed_size
                .unwrap_or(len32(compressed.len()));
            let flags = entry.flags | if entry.data_descriptor { 0x08 } else { 0 };
            let needed: u16 = if entry.method == STORED { 10 } else { 20 };
            let offset = len32(out.len());

            let local_name = entry.local_name.as_ref().unwrap_or(&entry.name);
            put32(&mut out, 0x0403_4b50);
            put16(&mut out, needed);
            put16(&mut out, entry.local_flags.unwrap_or(flags));
            put16(&mut out, entry.local_method.unwrap_or(entry.method));
            put16(&mut out, DOS_TIME);
            put16(&mut out, DOS_DATE);
            if entry.data_descriptor {
                put32(&mut out, 0);
                put32(&mut out, 0);
                put32(&mut out, 0);
            } else {
                put32(&mut out, entry.local_crc.unwrap_or(crc));
                put32(&mut out, compressed_size);
                put32(&mut out, entry.local_size.unwrap_or(size));
            }
            put16(&mut out, len16(local_name.len()));
            put16(&mut out, len16(entry.local_extra.len()));
            out.extend_from_slice(local_name);
            out.extend_from_slice(&entry.local_extra);
            out.extend_from_slice(&compressed);
            if entry.data_descriptor {
                put32(&mut out, 0x0807_4b50);
                put32(&mut out, entry.descriptor_crc.unwrap_or(crc));
                put32(&mut out, compressed_size);
                put32(&mut out, size);
            }
            out.extend_from_slice(&entry.gap_after);

            put32(&mut central, 0x0201_4b50);
            put16(&mut central, MADE_BY_UNIX);
            put16(&mut central, needed);
            put16(&mut central, flags);
            put16(&mut central, entry.method);
            put16(&mut central, DOS_TIME);
            put16(&mut central, DOS_DATE);
            put32(&mut central, crc);
            put32(&mut central, compressed_size);
            put32(&mut central, size);
            put16(&mut central, len16(entry.name.len()));
            put16(&mut central, len16(entry.central_extra.len()));
            put16(&mut central, 0); // comment length
            put16(&mut central, entry.disk_start);
            put16(&mut central, 0); // internal attributes
            put32(&mut central, entry.external);
            put32(&mut central, offset);
            central.extend_from_slice(&entry.name);
            central.extend_from_slice(&entry.central_extra);
        }
        out.extend_from_slice(&self.before_directory);

        let central_offset = len32(out.len());
        let central_size = len32(central.len());
        out.extend_from_slice(&central);
        let count = self
            .total_entries
            .unwrap_or_else(|| len16(self.entries.len()));

        if self.zip64 {
            let record_offset = out.len() as u64;
            put32(&mut out, 0x0606_4b50);
            out.extend_from_slice(&44u64.to_le_bytes());
            put16(&mut out, (3 << 8) | 45);
            put16(&mut out, 45);
            put32(&mut out, u32::from(self.disk));
            put32(&mut out, u32::from(self.central_directory_disk));
            out.extend_from_slice(&u64::from(count).to_le_bytes());
            out.extend_from_slice(&u64::from(count).to_le_bytes());
            out.extend_from_slice(&u64::from(central_size).to_le_bytes());
            out.extend_from_slice(&u64::from(central_offset).to_le_bytes());
            put32(&mut out, 0x0706_4b50);
            put32(&mut out, 0);
            out.extend_from_slice(&record_offset.to_le_bytes());
            put32(&mut out, 1);
        }

        put32(&mut out, 0x0605_4b50);
        if self.zip64 {
            put16(&mut out, 0xFFFF);
            put16(&mut out, 0xFFFF);
            put16(&mut out, 0xFFFF);
            put16(&mut out, 0xFFFF);
            put32(&mut out, 0xFFFF_FFFF);
            put32(&mut out, 0xFFFF_FFFF);
        } else {
            put16(&mut out, self.disk);
            put16(&mut out, self.central_directory_disk);
            put16(&mut out, self.entries_on_disk.unwrap_or(count));
            put16(&mut out, count);
            put32(&mut out, central_size);
            put32(&mut out, central_offset);
        }
        put16(&mut out, len16(self.comment.len()));
        out.extend_from_slice(&self.comment);
        out.extend_from_slice(&self.trailing);
        out
    }
}

fn put16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn len16(length: usize) -> u16 {
    u16::try_from(length).expect("a zip field of 16 bits")
}

fn len32(length: usize) -> u32 {
    u32::try_from(length).expect("a zip field of 32 bits")
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(data);
    hasher.finalize()
}

/// An Info-ZIP extended timestamp (`UT`) and Unix owner (`ux`) extra field,
/// as `zip` writes on Linux.
pub fn info_zip_extra() -> Vec<u8> {
    let mut extra = Vec::new();
    put16(&mut extra, 0x5455);
    put16(&mut extra, 5);
    extra.push(1);
    put32(&mut extra, 1_797_760_800); // 2026-12-20 10:00:00 UTC
    put16(&mut extra, 0x7875);
    put16(&mut extra, 11);
    extra.extend_from_slice(&[1, 4]);
    put32(&mut extra, 1000);
    extra.push(4);
    put32(&mut extra, 1000);
    extra
}

/// An Info-ZIP Unicode Path extra field (`up`, 0x7075) giving `name` for an
/// entry whose header name is `header_name`.
pub fn unicode_path_extra(header_name: &[u8], name: &[u8]) -> Vec<u8> {
    let mut extra = Vec::new();
    put16(&mut extra, 0x7075);
    put16(&mut extra, len16(5 + name.len()));
    extra.push(1);
    put32(&mut extra, crc32(header_name));
    extra.extend_from_slice(name);
    extra
}

/// A PNG of `width` by `height` grey pixels, all black, for the thumbnails.
pub fn png(width: u32, height: u32) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
        out.extend_from_slice(&len32(body.len()).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 0, 0, 0, 0]); // 8-bit grey, no interlace
    let row = width as usize + 1; // filter byte, then the pixels
    let pixels = vec![0u8; row * height as usize];
    let mut zlib = vec![0x78, 0x01];
    zlib.extend_from_slice(&deflate(&pixels));
    zlib.extend_from_slice(&adler32(&pixels).to_be_bytes());

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DISTANCE_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DISTANCE_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
/// The order in which a dynamic block lists the code-length code lengths.
const CODE_LENGTH_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

#[derive(Clone, Copy)]
enum Token {
    Literal(u8),
    /// A length and distance code, each with its extra bits and their value.
    Match {
        length: (u16, u8, u32),
        distance: (u16, u8, u32),
    },
}

/// Greedy LZ77 over a 32 KiB window, checking the last 32 positions that
/// start with the same three bytes.
fn tokens(data: &[u8]) -> Vec<Token> {
    const WINDOW: usize = 32_768;
    const MAX_MATCH: usize = 258;
    const CANDIDATES: usize = 32;
    let mut out = Vec::new();
    let mut chains: HashMap<[u8; 3], Vec<usize>> = HashMap::new();
    let mut position = 0;
    while position < data.len() {
        let mut best = (0usize, 0usize); // (length, distance)
        if position + 3 <= data.len() {
            let key = [data[position], data[position + 1], data[position + 2]];
            if let Some(chain) = chains.get(&key) {
                for &start in chain.iter().rev().take(CANDIDATES) {
                    let distance = position - start;
                    if distance > WINDOW {
                        break;
                    }
                    let limit = MAX_MATCH.min(data.len() - position);
                    let length = (0..limit)
                        .take_while(|&i| data[start + i] == data[position + i])
                        .count();
                    if length > best.0 {
                        best = (length, distance);
                    }
                }
            }
            chains.entry(key).or_default().push(position);
        }
        if best.0 >= 3 {
            let (length, distance) = best;
            let l = LENGTH_BASE
                .iter()
                .rposition(|&base| usize::from(base) <= length)
                .expect("a length code");
            let d = DISTANCE_BASE
                .iter()
                .rposition(|&base| usize::from(base) <= distance)
                .expect("a distance code");
            out.push(Token::Match {
                length: (
                    257 + l as u16,
                    LENGTH_EXTRA[l],
                    (length - usize::from(LENGTH_BASE[l])) as u32,
                ),
                distance: (
                    d as u16,
                    DISTANCE_EXTRA[d],
                    (distance - usize::from(DISTANCE_BASE[d])) as u32,
                ),
            });
            position += length;
        } else {
            out.push(Token::Literal(data[position]));
            position += 1;
        }
    }
    out
}

/// Raw deflate (RFC 1951) in one final block: the fixed or the dynamic
/// Huffman encoding of the same tokens, whichever is shorter. Deterministic
/// by construction, which is all the fixtures need.
pub fn deflate(data: &[u8]) -> Vec<u8> {
    let tokens = tokens(data);
    let fixed = fixed_block(&tokens);
    match dynamic_block(&tokens) {
        Some(dynamic) if dynamic.len() < fixed.len() => dynamic,
        _ => fixed,
    }
}

fn fixed_lengths() -> (Vec<u8>, Vec<u8>) {
    let mut literal = vec![8u8; 288];
    literal[144..256].fill(9);
    literal[256..280].fill(7);
    (literal, vec![5u8; 30])
}

fn fixed_block(tokens: &[Token]) -> Vec<u8> {
    let (literal, distance) = fixed_lengths();
    let mut bits = BitWriter::default();
    bits.put(1, 1); // final block
    bits.put(1, 2); // fixed Huffman codes
    write_tokens(
        &mut bits,
        tokens,
        &canonical(&literal),
        &canonical(&distance),
    );
    bits.finish()
}

fn dynamic_block(tokens: &[Token]) -> Option<Vec<u8>> {
    let mut literal_freq = vec![0u32; 286];
    let mut distance_freq = vec![0u32; 30];
    literal_freq[256] = 1;
    for token in tokens {
        match *token {
            Token::Literal(byte) => literal_freq[usize::from(byte)] += 1,
            Token::Match { length, distance } => {
                literal_freq[usize::from(length.0)] += 1;
                distance_freq[usize::from(distance.0)] += 1;
            }
        }
    }
    // A code needs two symbols to be complete; add unused ones if needed.
    for freq in [&mut literal_freq, &mut distance_freq] {
        for symbol in 0..freq.len() {
            if freq.iter().filter(|&&f| f > 0).count() >= 2 {
                break;
            }
            if freq[symbol] == 0 {
                freq[symbol] = 1;
            }
        }
    }
    let literal = code_lengths(&literal_freq, 15)?;
    let distance = code_lengths(&distance_freq, 15)?;
    let literal_count = 257.max(literal.iter().rposition(|&l| l > 0).unwrap_or(0) + 1);
    let distance_count = 1.max(distance.iter().rposition(|&l| l > 0).unwrap_or(0) + 1);

    // The code lengths, with runs of zeros as symbols 17 (3 to 10) and 18
    // (11 to 138): (symbol, extra bit count, extra value).
    let all: Vec<u8> = literal[..literal_count]
        .iter()
        .chain(&distance[..distance_count])
        .copied()
        .collect();
    let mut lengths_code = Vec::new();
    let mut i = 0;
    while i < all.len() {
        let run = all[i..].iter().take_while(|&&l| l == all[i]).count();
        if all[i] == 0 && run >= 11 {
            let run = run.min(138);
            lengths_code.push((18u8, 7u8, (run - 11) as u32));
            i += run;
        } else if all[i] == 0 && run >= 3 {
            let run = run.min(10);
            lengths_code.push((17, 3, (run - 3) as u32));
            i += run;
        } else {
            lengths_code.push((all[i], 0, 0));
            i += 1;
        }
    }
    let mut code_freq = vec![0u32; 19];
    for &(symbol, _, _) in &lengths_code {
        code_freq[usize::from(symbol)] += 1;
    }
    for symbol in 0..19 {
        if code_freq.iter().filter(|&&f| f > 0).count() >= 2 {
            break;
        }
        if code_freq[symbol] == 0 {
            code_freq[symbol] = 1;
        }
    }
    let code_lengths_of_code = code_lengths(&code_freq, 7)?;
    let code_count = 4.max(
        CODE_LENGTH_ORDER
            .iter()
            .rposition(|&symbol| code_lengths_of_code[symbol] > 0)
            .unwrap_or(0)
            + 1,
    );

    let mut bits = BitWriter::default();
    bits.put(1, 1); // final block
    bits.put(2, 2); // dynamic Huffman codes
    bits.put((literal_count - 257) as u32, 5);
    bits.put((distance_count - 1) as u32, 5);
    bits.put((code_count - 4) as u32, 4);
    for &symbol in &CODE_LENGTH_ORDER[..code_count] {
        bits.put(u32::from(code_lengths_of_code[symbol]), 3);
    }
    let code_codes = canonical(&code_lengths_of_code);
    for &(symbol, extra_bits, extra) in &lengths_code {
        let (code, length) = code_codes[usize::from(symbol)];
        bits.put_code(code, length);
        bits.put(extra, extra_bits);
    }
    write_tokens(
        &mut bits,
        tokens,
        &canonical(&literal),
        &canonical(&distance),
    );
    Some(bits.finish())
}

fn write_tokens(
    bits: &mut BitWriter,
    tokens: &[Token],
    literal: &[(u32, u8)],
    distance: &[(u32, u8)],
) {
    for token in tokens {
        match *token {
            Token::Literal(byte) => {
                let (code, length) = literal[usize::from(byte)];
                bits.put_code(code, length);
            }
            Token::Match {
                length: (symbol, extra_bits, extra),
                distance: (d_symbol, d_extra_bits, d_extra),
            } => {
                let (code, length) = literal[usize::from(symbol)];
                bits.put_code(code, length);
                bits.put(extra, extra_bits);
                let (code, length) = distance[usize::from(d_symbol)];
                bits.put_code(code, length);
                bits.put(d_extra, d_extra_bits);
            }
        }
    }
    let (code, length) = literal[256];
    bits.put_code(code, length);
}

/// Huffman code lengths for `freq`, or `None` when a code would be longer
/// than `max_bits` (the caller then falls back to the fixed codes). Ties
/// break on the node number, so the result is deterministic.
fn code_lengths(freq: &[u32], max_bits: u8) -> Option<Vec<u8>> {
    let mut parent: Vec<usize> = Vec::new();
    let mut heap = BinaryHeap::new();
    for (symbol, &f) in freq.iter().enumerate() {
        if f > 0 {
            heap.push(Reverse((u64::from(f), parent.len(), symbol)));
            parent.push(usize::MAX);
        }
    }
    let leaves: Vec<usize> = freq
        .iter()
        .enumerate()
        .filter(|(_, f)| **f > 0)
        .map(|(symbol, _)| symbol)
        .collect();
    while heap.len() > 1 {
        let Reverse((fa, a, _)) = heap.pop().expect("two nodes");
        let Reverse((fb, b, _)) = heap.pop().expect("two nodes");
        let node = parent.len();
        parent.push(usize::MAX);
        parent[a] = node;
        parent[b] = node;
        heap.push(Reverse((fa + fb, node, usize::MAX)));
    }
    let mut lengths = vec![0u8; freq.len()];
    for (leaf, &symbol) in leaves.iter().enumerate() {
        let mut depth = 0u8;
        let mut node = leaf;
        while parent[node] != usize::MAX {
            node = parent[node];
            depth += 1;
        }
        if depth > max_bits {
            return None;
        }
        lengths[symbol] = depth;
    }
    Some(lengths)
}

/// Canonical Huffman codes (RFC 1951, 3.2.2) from code lengths.
fn canonical(lengths: &[u8]) -> Vec<(u32, u8)> {
    let mut count = [0u32; 16];
    for &length in lengths {
        count[usize::from(length)] += 1;
    }
    count[0] = 0;
    let mut next = [0u32; 16];
    let mut code = 0;
    for bits in 1..16 {
        code = (code + count[bits - 1]) << 1;
        next[bits] = code;
    }
    lengths
        .iter()
        .map(|&length| {
            if length == 0 {
                (0, 0)
            } else {
                let code = next[usize::from(length)];
                next[usize::from(length)] += 1;
                (code, length)
            }
        })
        .collect()
}

#[derive(Default)]
struct BitWriter {
    out: Vec<u8>,
    buffer: u32,
    count: u8,
}

impl BitWriter {
    /// `count` bits of `value`, least significant first, as deflate stores
    /// extra bits and header fields.
    fn put(&mut self, value: u32, count: u8) {
        for bit in 0..count {
            self.buffer |= ((value >> bit) & 1) << self.count;
            self.count += 1;
            if self.count == 8 {
                self.out.push(self.buffer as u8);
                self.buffer = 0;
                self.count = 0;
            }
        }
    }

    /// A Huffman code, most significant bit first.
    fn put_code(&mut self, code: u32, length: u8) {
        for bit in (0..length).rev() {
            self.put((code >> bit) & 1, 1);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.count > 0 {
            self.out.push(self.buffer as u8);
        }
        self.out
    }
}
