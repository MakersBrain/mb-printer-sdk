// SPDX-License-Identifier: AGPL-3.0-or-later
//! The one-time converter of v5 label documents to Studio v6 documents
//! (stories E1-11 to E1-18 of mb-studio's `docs/stories/e1-v6-schema.md`).
//! Its rules are the rows of Appendix C there, and each row names the story
//! that implements it.
//!
//! [`convert`] reads a v5 file with mb-printer-core, as the SDK reads it
//! today, maps it to the v6 types of `mb_studio_render::model`, and returns
//! the document with a [`Report`] of every value it dropped, remapped or
//! interpreted. [`Conversion::document_json`] and
//! [`Conversion::report_json`] write both in the [canonical] form,
//! the same bytes on every run: the converter never reads the clock, and a
//! file that needs a time gets the one the caller gives
//! ([`Options::converted_at`]) or is refused.
//!
//! The work is split by area, one module per story, in the order
//! [`convert`] runs them:
//!
//! | Module | Rows of Appendix C | Story |
//! | --- | --- | --- |
//! | `read` | the canonical read, version check | E1-12 |
//! | [`json`] | the exact read of every number | E1-13 |
//! | `editor_state`, [`mod@editor_view`] | the editor state and the file as the editor reads it ([`EditorView`]), H7, H8 | E1-12, E1-13 |
//! | `header` | H1 to H5 | E1-12 |
//! | `pages` | M1 to M10, M13 to M15, M19, and the element and zone ids of M18 | E1-14 |
//! | `paints` | M11, M12, M16 to M18, M20, O7 | E1-15 |
//! | `text` | T1 to T9 | E1-16 |
//! | `output` | O1 to O6, D1 to D4 | E1-17 |
//! | [`canonical`] | H6 | E1-12 |
//!
//! [`UNMAPPED`] lists the areas that are not converted yet. While it is not
//! empty, a converted document does not pass
//! `mb_studio_render::model::validate`, and the command line says so on every
//! run: it has no output profile (E1-17), its text frames show stories it does
//! not have (E1-16), its images and SVGs name resources it does not have, and
//! its lines are stroked with [`UNMAPPED_PAINT`] (E1-15).
//!
//! The crate also holds the v5 corpus it is tested on (`fixtures/v5`, written
//! by mb-studio's `tools/convert-v5-corpus`) and the thermal output users get
//! today for each corpus file (`fixtures/expected/<name>.thermal.json`,
//! written and checked by `tests/thermal_records.rs`).

pub mod canonical;
mod editor_state;
mod editor_text;
pub mod editor_view;
mod header;
mod js;
pub mod json;
mod output;
mod pages;
mod paints;
mod read;
pub mod report;
mod text;

use std::fmt;
use std::str::FromStr;

use mb_studio_render::model::{StudioDocument, is_date_time};

pub use editor_view::EditorView;
pub use pages::UNMAPPED_PAINT;
pub use read::{Refusal, VersionFound};
pub use report::{Notice, NoticeCode, Report};

/// The areas of a v5 document that this version of the converter does not
/// convert yet, each with the story that adds it. Each story removes its
/// entry; the command line warns while any is left.
pub const UNMAPPED: &[&str] = &[
    "paints, resources and ids (E1-15)",
    "text and fonts (E1-16)",
    "the output profile and data (E1-17)",
];

/// The time given for the times a file does not hold (row H3): an RFC 3339
/// date-time, as the v6 schema's `format: date-time` reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertedAt(String);

impl ConvertedAt {
    /// The time as given.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for ConvertedAt {
    type Err = InvalidTime;

    fn from_str(text: &str) -> Result<Self, InvalidTime> {
        if is_date_time(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(InvalidTime)
        }
    }
}

/// A `--converted-at` value that is not an RFC 3339 date-time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidTime;

impl fmt::Display for InvalidTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("--converted-at must be an RFC 3339 date-time, such as 2026-12-21T10:00:00Z")
    }
}

impl std::error::Error for InvalidTime {}

/// What the caller decides for a conversion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    /// The time written for `createdAt` and `modifiedAt` when the file has
    /// no valid one in its editor state (row H3). Without it, such a file is
    /// refused with [`Refusal::NeedsConvertedAt`].
    pub converted_at: Option<ConvertedAt>,
}

/// A converted document and its report.
#[derive(Debug, Clone, PartialEq)]
pub struct Conversion {
    /// The v6 document.
    pub document: StudioDocument,
    /// Every value dropped, remapped or interpreted, in document order.
    pub report: Report,
}

impl Conversion {
    /// The document in the canonical form (row H6).
    pub fn document_json(&self) -> Vec<u8> {
        canonical::to_bytes(&self.document)
    }

    /// The report in the canonical form.
    pub fn report_json(&self) -> Vec<u8> {
        canonical::to_bytes(&self.report)
    }
}

/// Converts the bytes of a v5 file.
///
/// The result depends on `input` and `options` alone: nothing reads the
/// clock, the environment or the file system.
///
/// # Errors
///
/// A [`Refusal`] when the file is not JSON, is not version 5, is not a v5
/// document that mb-printer-core reads and validates, needs a time that
/// `options` does not give, or holds a value v6 cannot hold without printing
/// differently ([`Refusal::NotRepresentable`]).
pub fn convert(input: &[u8], options: &Options) -> Result<Conversion, Refusal> {
    let source = read::read(input)?;
    let mut report = Report::default();
    report_editor_state(&source, &mut report);
    let mut document = header::map(&source, options, &mut report)?;
    // Where each v5 element went, for E1-15 and E1-16 to find it.
    let _placement = pages::map(&source, &mut document, &mut report)?;
    paints::map(&source, &mut document, &mut report);
    text::map(&source, &mut document, &mut report);
    output::map(&source, &mut document, &mut report);
    report.sort();
    Ok(Conversion { document, report })
}

/// Reads the bytes of a v5 file as the editor reads it, with the notices
/// about its editor state (`editor_state.ignored`,
/// `editor_state.field_invalid`), as [`convert`] reports them.
///
/// # Errors
///
/// A [`Refusal`] when [`convert`] would refuse the file before it needs a
/// time: when it is not JSON, not version 5, or not a v5 document that
/// mb-printer-core reads and validates.
pub fn editor_view(input: &[u8]) -> Result<(EditorView, Report), Refusal> {
    let source = read::read(input)?;
    let mut report = Report::default();
    report_editor_state(&source, &mut report);
    report.sort();
    Ok((source.view, report))
}

/// The notices of the editor state, element notices placed on the v5
/// element with the entry's id.
fn report_editor_state(source: &read::Source<'_>, report: &mut Report) {
    let ids: Vec<&str> = source
        .view
        .elements
        .iter()
        .map(|element| element.id.as_str())
        .collect();
    source.editor.report(&ids, report);
}
