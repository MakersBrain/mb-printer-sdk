// SPDX-License-Identifier: AGPL-3.0-or-later
//! A zip writer for the package fixtures, written out field by field so that
//! a fixture can break exactly one rule of `schema/studio-package.md`.
//!
//! It depends on no compressor: `deflate` below is a small fixed-Huffman
//! encoder, so the bytes of a committed fixture do not change with the
//! version or the backend of a zlib library, and running the generator twice
//! gives identical files.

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
    pub local_extra: Vec<u8>,
    pub central_extra: Vec<u8>,
    /// Write a data descriptor after the data, with zero sizes and CRC in the
    /// local header, as streaming zip writers do.
    pub data_descriptor: bool,
    pub external: u32,
    pub disk_start: u16,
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
            local_extra: Vec::new(),
            central_extra: Vec::new(),
            data_descriptor: false,
            external,
            disk_start: 0,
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
    pub disk: u16,
    pub central_directory_disk: u16,
    /// The entry count of this disk, when it differs from the total.
    pub entries_on_disk: Option<u16>,
    /// Write a ZIP64 end record and locator, and 0xFFFF / 0xFFFFFFFF in the
    /// classic end record, as a ZIP64 writer does.
    pub zip64: bool,
    pub comment: Vec<u8>,
}

impl Archive {
    pub fn of(entries: Vec<Entry>) -> Self {
        Self {
            entries,
            ..Self::default()
        }
    }

    pub fn build(&self) -> Vec<u8> {
        let mut out = Vec::new();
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
            put16(&mut out, flags);
            put16(&mut out, entry.local_method.unwrap_or(entry.method));
            put16(&mut out, DOS_TIME);
            put16(&mut out, DOS_DATE);
            if entry.data_descriptor {
                put32(&mut out, 0);
                put32(&mut out, 0);
                put32(&mut out, 0);
            } else {
                put32(&mut out, crc);
                put32(&mut out, compressed_size);
                put32(&mut out, size);
            }
            put16(&mut out, len16(local_name.len()));
            put16(&mut out, len16(entry.local_extra.len()));
            out.extend_from_slice(local_name);
            out.extend_from_slice(&entry.local_extra);
            out.extend_from_slice(&compressed);
            if entry.data_descriptor {
                put32(&mut out, 0x0807_4b50);
                put32(&mut out, crc);
                put32(&mut out, compressed_size);
                put32(&mut out, size);
            }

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

        let central_offset = len32(out.len());
        let central_size = len32(central.len());
        out.extend_from_slice(&central);
        let count = len16(self.entries.len());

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

/// Raw deflate (RFC 1951) in one fixed-Huffman block, with greedy LZ77
/// matching. Deterministic by construction, which is all the fixtures need.
pub fn deflate(data: &[u8]) -> Vec<u8> {
    const LENGTH_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LENGTH_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DISTANCE_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DISTANCE_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    const WINDOW: usize = 32_768;
    const MAX_MATCH: usize = 258;
    const CANDIDATES: usize = 32;

    let mut bits = BitWriter::default();
    bits.put(1, 1); // final block
    bits.put(1, 2); // fixed Huffman codes

    let literal = |bits: &mut BitWriter, symbol: u16| match symbol {
        0..=143 => bits.put_code(0x30 + u32::from(symbol), 8),
        144..=255 => bits.put_code(0x190 + u32::from(symbol - 144), 9),
        256..=279 => bits.put_code(u32::from(symbol - 256), 7),
        _ => bits.put_code(0xC0 + u32::from(symbol - 280), 8),
    };

    let mut chains: std::collections::HashMap<[u8; 3], Vec<usize>> =
        std::collections::HashMap::new();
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
            let code = LENGTH_BASE
                .iter()
                .rposition(|&base| usize::from(base) <= length)
                .expect("a length code");
            literal(&mut bits, 257 + code as u16);
            bits.put(
                (length - usize::from(LENGTH_BASE[code])) as u32,
                LENGTH_EXTRA[code],
            );
            let code = DISTANCE_BASE
                .iter()
                .rposition(|&base| usize::from(base) <= distance)
                .expect("a distance code");
            bits.put_code(code as u32, 5);
            bits.put(
                (distance - usize::from(DISTANCE_BASE[code])) as u32,
                DISTANCE_EXTRA[code],
            );
            position += length;
        } else {
            literal(&mut bits, u16::from(data[position]));
            position += 1;
        }
    }
    literal(&mut bits, 256); // end of block
    bits.finish()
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
