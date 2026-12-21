// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rows H1 to H5 of Appendix C: the document's id, title, times, format and
//! version, and no display unit. The result is the whole document with no
//! pages and no output profile, which later rows fill in.

use std::collections::BTreeMap;

use mb_studio_render::model::{StudioDocument, is_date_time};
use sha2::{Digest, Sha256};

use crate::Options;
use crate::read::{Refusal, Source};
use crate::report::{Notice, NoticeCode, Report, quoted};

/// The longest title v6 allows, in characters (code points), as the
/// schema's `maxLength` counts them.
const TITLE_CHARACTERS: usize = 256;

/// Whether `id` matches the v6 id pattern, `^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$`.
pub(crate) fn is_v6_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    let Some((first, rest)) = bytes.split_first() else {
        return false;
    };
    first.is_ascii_alphanumeric()
        && rest.len() <= 127
        && rest
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

/// The id of a file whose editor state has none, or none v6 accepts (row
/// H1): `v5-` and the first 32 hex digits, lower case, of the SHA-256 of the
/// file's bytes. 35 characters, inside the v6 id pattern.
pub(crate) fn derived_id(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut id = String::from("v5-");
    for byte in &digest[..16] {
        id.push_str(&format!("{byte:02x}"));
    }
    id
}

/// Maps the header, or refuses a file that needs a time no one gave.
pub(crate) fn map(
    source: &Source<'_>,
    options: &Options,
    report: &mut Report,
) -> Result<StudioDocument, Refusal> {
    let editor = &source.editor;
    let times = [
        ("createdAt", editor.created_at.as_deref()),
        ("modifiedAt", editor.modified_at.as_deref()),
    ];
    let missing: Vec<&'static str> = times
        .iter()
        .filter(|(_, time)| !time.is_some_and(is_date_time))
        .map(|(field, _)| *field)
        .collect();
    if !missing.is_empty() && options.converted_at.is_none() {
        return Err(Refusal::NeedsConvertedAt(missing));
    }

    // H1: the editor's id, or one derived from the bytes.
    let id = match editor.id.as_deref() {
        Some(id) if is_v6_id(id) => id.to_owned(),
        kept => {
            let derived = derived_id(source.bytes);
            let message = match kept {
                // The editor gave such a file a random id each time it opened
                // it, which a Sheets template may have saved.
                None => format!(
                    "The file has no editor id; the id is {derived}, from the SHA-256 of the \
                     file's bytes, and a Sheets template that refers to the id the editor \
                     invented for it must be picked again."
                ),
                Some(id) => format!(
                    "The editor id {} does not match the v6 id pattern; the id is {derived}, \
                     from the SHA-256 of the file's bytes, and a Sheets template that refers \
                     to the old id must be picked again.",
                    quoted(id)
                ),
            };
            report.push(Notice::document(NoticeCode::DocumentIdDerived, message));
            derived
        }
    };

    // H2: the name, cut to 256 characters.
    let name = &source.document.name;
    let characters = name.chars().count();
    let title: String = name.chars().take(TITLE_CHARACTERS).collect();
    if characters > TITLE_CHARACTERS {
        report.push(Notice::document(
            NoticeCode::DocumentTitleCut,
            format!(
                "The name has {characters} characters; the title keeps the first \
                 {TITLE_CHARACTERS}."
            ),
        ));
    }

    // H3: the editor's times, or --converted-at.
    let [created_at, modified_at] = times.map(|(field, time)| match time {
        Some(time) if is_date_time(time) => time.to_owned(),
        _ => {
            let converted_at = options
                .converted_at
                .as_ref()
                .expect("a missing time without --converted-at was refused above");
            let reason = match time {
                None => format!("The file has no editor {field}"),
                Some(time) => format!(
                    "The editor {field} {} is not an RFC 3339 date-time",
                    quoted(time)
                ),
            };
            report.push(Notice::document(
                NoticeCode::DocumentTimeAssumed,
                format!(
                    "{reason}; {field} is the --converted-at time, {}.",
                    converted_at.as_str()
                ),
            ));
            converted_at.as_str().to_owned()
        }
    });

    // H4 and H5: format and version 6, and no `display`, which means
    // millimetres, as the editor always shows (v5 `media.unit` is the storage
    // unit, not a display unit).
    Ok(StudioDocument {
        created_at,
        data: None,
        default_output: None,
        display: None,
        extensions: BTreeMap::new(),
        fonts: Vec::new(),
        format: "makersbrain.studio"
            .parse()
            .expect("the v6 format is makersbrain.studio"),
        id: id.parse().expect("the id matches the v6 id pattern"),
        modified_at,
        outputs: Vec::new(),
        pages: Vec::new(),
        resources: Vec::new(),
        stories: Vec::new(),
        swatches: Vec::new(),
        title: title
            .parse()
            .expect("a v5 name is not empty, and the title is cut to 256 characters"),
        version: 6_i64.try_into().expect("v6 is version 6"),
    })
}

#[cfg(test)]
mod tests {
    use super::{derived_id, is_v6_id};

    #[test]
    fn derived_ids_match_the_v6_pattern() {
        for bytes in [&b""[..], b"{}", "étiquette".as_bytes()] {
            let id = derived_id(bytes);
            assert_eq!(id.len(), 35, "{id}");
            assert!(is_v6_id(&id), "{id}");
        }
        // SHA-256 of the empty input starts e3b0c442 98fc1c14 9afbf4c8 996fb924.
        assert_eq!(derived_id(b""), "v5-e3b0c44298fc1c149afbf4c8996fb924");
    }

    #[test]
    fn ids_follow_the_v6_pattern() {
        let longest = format!("a{}", "b".repeat(127));
        for good in [
            "a",
            "0",
            "479d9670-e45c-47fb-9bda-9480144127f4",
            "a.b_c:d-e",
            &longest,
        ] {
            assert!(is_v6_id(good), "{good}");
        }
        let too_long = format!("a{}", "b".repeat(128));
        for bad in [
            "", "-a", ".a", "_a", ":a", "a b", "a/b", "é", "a\n", &too_long,
        ] {
            assert!(!is_v6_id(bad), "{bad}");
        }
    }
}
