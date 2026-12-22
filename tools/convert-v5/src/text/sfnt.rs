// SPDX-License-Identifier: AGPL-3.0-or-later
//! The family, weight and style a font file gives itself, for a font
//! resource the editor state does not describe (row T3): the `name` table's
//! typographic family (name 16) or family (name 1), the `OS/2` table's
//! `usWeightClass` and italic bit, and the `head` table's `macStyle` where
//! there is no `OS/2` table.
//!
//! It reads what the SDK prints (`sfnt_bytes`, `render.rs:1474-1487`):
//! TrueType and OpenType files, WOFF and WOFF2, which it unpacks with the
//! SDK's own `wuff`, and the first face of a collection, the face
//! `rustybuzz::Face::from_slice(bytes, 0)` prints. Anything it cannot read
//! gives `None`, and the caller falls back to the resource's name.

/// What a font file says about its face.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Described {
    /// The family, when the `name` table has one this reads.
    pub family: Option<String>,
    /// `usWeightClass`, or 700 for a `macStyle` bold face and 400 otherwise.
    pub weight: u16,
    /// The `OS/2` italic or oblique bit, or the `macStyle` italic bit.
    pub italic: bool,
}

/// Reads the face of `bytes`, `None` when it is not a font file this reads.
pub(super) fn describe(bytes: &[u8]) -> Option<Described> {
    let unpacked;
    let bytes = match bytes.get(..4)? {
        b"wOFF" => {
            unpacked = wuff::decompress_woff1(bytes).ok()?;
            unpacked.as_slice()
        }
        b"wOF2" => {
            unpacked = wuff::decompress_woff2(bytes).ok()?;
            unpacked.as_slice()
        }
        _ => bytes,
    };
    // A collection: its first face, whose tables are at offsets from the
    // start of the file, as in a single font.
    let directory = if bytes.get(..4)? == b"ttcf" {
        usize::try_from(u32_at(bytes, 12)?).ok()?
    } else {
        0
    };
    match bytes.get(directory..directory.checked_add(4)?)? {
        [0, 1, 0, 0] | b"OTTO" | b"true" => {}
        _ => return None,
    }
    let table = |tag: &[u8; 4]| table(bytes, directory, tag);
    let family = table(b"name").and_then(family);
    let mac_style = table(b"head").and_then(|head| u16_at(head, 44));
    let os2 = table(b"OS/2");
    let weight = os2.and_then(|os2| u16_at(os2, 4)).unwrap_or(
        if mac_style.is_some_and(|style| style & 1 != 0) {
            700
        } else {
            400
        },
    );
    let italic = match os2.and_then(|os2| u16_at(os2, 62)) {
        // ITALIC (bit 0) or OBLIQUE (bit 9).
        Some(selection) => selection & 0x0201 != 0,
        None => mac_style.is_some_and(|style| style & 2 != 0),
    };
    Some(Described {
        family,
        weight,
        italic,
    })
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// The table `tag` of the font whose table directory is at `directory`.
fn table<'a>(bytes: &'a [u8], directory: usize, tag: &[u8; 4]) -> Option<&'a [u8]> {
    let count = usize::from(u16_at(bytes, directory + 4)?);
    (0..count).find_map(|index| {
        let record = directory + 12 + 16 * index;
        if bytes.get(record..record + 4)? != tag {
            return None;
        }
        let offset = usize::try_from(u32_at(bytes, record + 8)?).ok()?;
        let length = usize::try_from(u32_at(bytes, record + 12)?).ok()?;
        bytes.get(offset..offset.checked_add(length)?)
    })
}

/// The family of a `name` table: the typographic family (name 16), else
/// the family (name 1); of each, a Windows Unicode name in US English, then
/// any Windows Unicode name, then a Unicode-platform name, then an ASCII Mac
/// Roman name in English.
fn family(name: &[u8]) -> Option<String> {
    let count = usize::from(u16_at(name, 2)?);
    let strings = usize::from(u16_at(name, 4)?);
    let records: Vec<[u16; 6]> = (0..count)
        .map_while(|index| {
            let at = 6 + 12 * index;
            Some([
                u16_at(name, at)?,
                u16_at(name, at + 2)?,
                u16_at(name, at + 4)?,
                u16_at(name, at + 6)?,
                u16_at(name, at + 8)?,
                u16_at(name, at + 10)?,
            ])
        })
        .collect();
    let text = |record: &[u16; 6]| -> Option<String> {
        let [platform, encoding, _, _, length, offset] = *record;
        let start = strings + usize::from(offset);
        let bytes = name.get(start..start + usize::from(length))?;
        let text = match (platform, encoding) {
            (0, _) | (3, 1 | 10) => {
                let units: Vec<u16> = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| u16::from_be_bytes(*pair))
                    .collect();
                String::from_utf16(&units).ok()?
            }
            (1, 0) if bytes.is_ascii() => String::from_utf8(bytes.to_vec()).ok()?,
            _ => return None,
        };
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    };
    let ranks: [fn(&[u16; 6]) -> bool; 4] = [
        |[platform, encoding, language, ..]| {
            *platform == 3 && matches!(encoding, 1 | 10) && *language == 0x0409
        },
        |[platform, encoding, ..]| *platform == 3 && matches!(encoding, 1 | 10),
        |[platform, ..]| *platform == 0,
        |[platform, encoding, language, ..]| *platform == 1 && *encoding == 0 && *language == 0,
    ];
    [16, 1].into_iter().find_map(|id| {
        ranks.iter().find_map(|rank| {
            records
                .iter()
                .filter(|record| record[3] == id && rank(record))
                .find_map(text)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::{Described, describe};

    /// A font file with only the tables given, in the order given: enough
    /// for [`describe`], not for printing.
    fn font(tables: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut bytes = vec![0, 1, 0, 0];
        let count = u16::try_from(tables.len()).unwrap();
        bytes.extend(count.to_be_bytes());
        bytes.extend([0; 6]);
        let mut offset = 12 + 16 * tables.len();
        let mut data: Vec<u8> = Vec::new();
        for (tag, table) in tables {
            bytes.extend(*tag);
            bytes.extend([0; 4]);
            bytes.extend(u32::try_from(offset).unwrap().to_be_bytes());
            bytes.extend(u32::try_from(table.len()).unwrap().to_be_bytes());
            data.extend(table);
            offset += table.len();
        }
        bytes.extend(data);
        bytes
    }

    /// A `name` table with these (platform, encoding, language, name id,
    /// text) records, UTF-16 for platforms 0 and 3, bytes for platform 1.
    fn name(records: &[(u16, u16, u16, u16, &str)]) -> Vec<u8> {
        let mut strings = Vec::new();
        let mut table = Vec::new();
        table.extend(0u16.to_be_bytes());
        table.extend(u16::try_from(records.len()).unwrap().to_be_bytes());
        table.extend(u16::try_from(6 + 12 * records.len()).unwrap().to_be_bytes());
        for (platform, encoding, language, id, text) in records {
            let encoded: Vec<u8> = if *platform == 1 {
                text.as_bytes().to_vec()
            } else {
                text.encode_utf16().flat_map(u16::to_be_bytes).collect()
            };
            for value in [
                *platform,
                *encoding,
                *language,
                *id,
                u16::try_from(encoded.len()).unwrap(),
                u16::try_from(strings.len()).unwrap(),
            ] {
                table.extend(value.to_be_bytes());
            }
            strings.extend(encoded);
        }
        table.extend(strings);
        table
    }

    /// An `OS/2` table with this weight class and `fsSelection`.
    fn os2(weight: u16, selection: u16) -> Vec<u8> {
        let mut table = vec![0; 64];
        table[4..6].copy_from_slice(&weight.to_be_bytes());
        table[62..64].copy_from_slice(&selection.to_be_bytes());
        table
    }

    /// A `head` table with this `macStyle`.
    fn head(style: u16) -> Vec<u8> {
        let mut table = vec![0; 54];
        table[44..46].copy_from_slice(&style.to_be_bytes());
        table
    }

    #[test]
    fn the_typographic_family_weight_and_italic_bit_are_read() {
        let bytes = font(&[
            (
                b"name",
                name(&[
                    (1, 0, 0, 1, "Mac Family"),
                    (3, 1, 0x040c, 1, "Famille"),
                    (3, 1, 0x0409, 1, "Family"),
                    (3, 1, 0x0409, 16, "Typographic Family"),
                ]),
            ),
            (b"OS/2", os2(600, 1)),
        ]);
        assert_eq!(
            describe(&bytes),
            Some(Described {
                family: Some("Typographic Family".into()),
                weight: 600,
                italic: true,
            })
        );
    }

    #[test]
    fn names_are_ranked_by_platform_and_language() {
        let family = |records: &[(u16, u16, u16, u16, &str)]| {
            describe(&font(&[(b"name", name(records))])).unwrap().family
        };
        assert_eq!(
            family(&[(3, 1, 0x040c, 1, "Famille"), (3, 1, 0x0409, 1, "Family")]),
            Some("Family".into())
        );
        assert_eq!(
            family(&[(1, 0, 0, 1, "Mac"), (3, 10, 0x040c, 1, "Famille")]),
            Some("Famille".into())
        );
        assert_eq!(
            family(&[(1, 0, 0, 1, "Mac"), (0, 3, 0, 1, "Unicode")]),
            Some("Unicode".into())
        );
        assert_eq!(family(&[(1, 0, 0, 1, "Mac")]), Some("Mac".into()));
        // Not ASCII on the Mac platform, or blank: not read.
        assert_eq!(
            family(&[(1, 0, 0, 1, "Caf\u{e9}"), (3, 1, 0x0409, 1, "  ")]),
            None
        );
    }

    #[test]
    fn without_os2_the_head_style_bits_give_weight_and_italic() {
        let bold_italic = font(&[(b"head", head(3))]);
        assert_eq!(
            describe(&bold_italic),
            Some(Described {
                family: None,
                weight: 700,
                italic: true,
            })
        );
        let plain = font(&[(b"head", head(0))]);
        assert_eq!(
            describe(&plain),
            Some(Described {
                family: None,
                weight: 400,
                italic: false,
            })
        );
        // The OS/2 oblique bit counts as italic.
        let oblique = font(&[(b"OS/2", os2(400, 0x0200)), (b"head", head(0))]);
        assert!(describe(&oblique).unwrap().italic);
    }

    #[test]
    fn a_collection_gives_its_first_face_and_woff_is_unpacked() {
        let single = font(&[(b"name", name(&[(3, 1, 0x0409, 1, "First")]))]);
        // ttcf, version 1.0, one font at offset 16; the font's table offsets
        // move by those 16 bytes.
        let mut collection = b"ttcf".to_vec();
        collection.extend([0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 16]);
        let mut moved = single.clone();
        let offset = u32::from_be_bytes(moved[20..24].try_into().unwrap()) + 16;
        moved[20..24].copy_from_slice(&offset.to_be_bytes());
        collection.extend(moved);
        assert_eq!(describe(&collection).unwrap().family, Some("First".into()));

        let woff = woff1(&single);
        assert_eq!(describe(&woff).unwrap().family, Some("First".into()));
    }

    #[test]
    fn what_is_not_a_font_gives_nothing() {
        assert_eq!(describe(b""), None);
        assert_eq!(describe(b"\x89PNG\r\n\x1a\n"), None);
        assert_eq!(describe(b"wOFF not really"), None);
        // A table directory past the end of the file.
        assert_eq!(
            describe(&[0, 1, 0, 0, 0, 9]).map(|face| face.family),
            Some(None)
        );
    }

    /// `font` as WOFF 1.0 with every table stored uncompressed.
    fn woff1(font: &[u8]) -> Vec<u8> {
        let count = usize::from(u16::from_be_bytes([font[4], font[5]]));
        let header = 44 + 20 * count;
        let mut tables = Vec::new();
        let mut directory = Vec::new();
        for index in 0..count {
            let record = &font[12 + 16 * index..28 + 16 * index];
            let offset = u32::from_be_bytes(record[8..12].try_into().unwrap()) as usize;
            let length = u32::from_be_bytes(record[12..16].try_into().unwrap()) as usize;
            let at = header + tables.len();
            directory.extend(&record[..4]);
            directory.extend(u32::try_from(at).unwrap().to_be_bytes());
            directory.extend(u32::try_from(length).unwrap().to_be_bytes());
            directory.extend(u32::try_from(length).unwrap().to_be_bytes());
            directory.extend(&record[4..8]);
            tables.extend(&font[offset..offset + length]);
            while tables.len() % 4 != 0 {
                tables.push(0);
            }
        }
        let mut woff = b"wOFF".to_vec();
        woff.extend(&font[..4]);
        woff.extend(u32::try_from(header + tables.len()).unwrap().to_be_bytes());
        woff.extend(u16::try_from(count).unwrap().to_be_bytes());
        woff.extend([0, 0]);
        let sfnt_size = 12 + 16 * count + tables.len();
        woff.extend(u32::try_from(sfnt_size).unwrap().to_be_bytes());
        woff.extend([0; 24]);
        woff.extend(directory);
        woff.extend(tables);
        woff
    }
}
