// SPDX-License-Identifier: AGPL-3.0-or-later
//! The conversion report: one [`Notice`] for every value the converter
//! dropped, remapped or interpreted, in document order.
//!
//! In JSON, as [`Conversion::report_json`](crate::Conversion::report_json)
//! writes it in the canonical form:
//!
//! ```json
//! {
//!   "notices": [
//!     {
//!       "code": "document.id_derived",
//!       "message": "The file has no editor id; ..."
//!     },
//!     {
//!       "code": "group.empty_dropped",
//!       "element": 4,
//!       "message": "...",
//!       "page": 0
//!     }
//!   ]
//! }
//! ```
//!
//! `code` is a stable code from Appendix C ([`NoticeCode`]). `page` is the
//! index of the v6 page and `element` the index of the element in the v5
//! file's `elements` array, where the reviewer finds it; both are left out
//! when the notice is about the whole document (or `element` when it is about
//! a page). `message` is English for the team reviewing its own files.
//!
//! What a message may hold. The report is written next to the converted file
//! on the machine that ran the converter, for the team reviewing its own
//! files (D6); it is not a wire error and the converter sends it nowhere, so
//! the rule of `mb_studio_render::model::ModelError`, no document data at
//! all, does not apply. A message may quote a short value that the
//! conversion changed or refused, such as an id or a time that does not fit
//! v6, because the reviewer needs it to find and judge the change; the value
//! is written as a JSON string and cut to 64 characters. A message never
//! quotes text content, names, titles, field values or resource bytes; for
//! those it gives counts and indices. E1-18 commits the reports of the corpus
//! files, whose inputs are in the repository already.

use std::fmt;

use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize, Serializer};

/// The longest value a message quotes, in characters.
const QUOTE_CHARACTERS: usize = 64;

/// `text` cut to 64 characters, with `...` after a cut.
pub(crate) fn cut(text: &str) -> String {
    if text.chars().count() <= QUOTE_CHARACTERS {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(QUOTE_CHARACTERS).collect();
    cut.push_str("...");
    cut
}

/// `text` as a JSON string, cut to 64 characters, for a message.
pub(crate) fn quoted(text: &str) -> String {
    serde_json::to_string(&cut(text)).expect("a string always serialises")
}

/// The notice codes of Appendix C, each with its row. A row's story adds
/// the code's first use; every code of Appendix C is here already, so that
/// the report's codes do not change shape from story to story. H7
/// (`editor_state.ignored`, E1-12) and H8 (`editor_state.field_invalid`,
/// E1-13, a row the plan does not have yet) are the rows of the editor
/// state. `qr.quiet_zone_clamped` (M15) is E1-14's proposal: Appendix C
/// gives M15 no notice yet. `data.label_cut` and `data.label_dropped` (D1)
/// are E1-17's, which Appendix C adds to row D1, and `paint.unused_dropped`
/// (M11) and `resource.name_cut` (M17) E1-15's, which it adds to those rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum NoticeCode {
    /// H1: the editor has no id, or one v6 refuses; the id is derived.
    DocumentIdDerived,
    /// H2: the name is longer than 256 characters and is cut.
    DocumentTitleCut,
    /// H3: a time is missing or not RFC 3339; `--converted-at` is used.
    DocumentTimeAssumed,
    /// M5: `showCutLine`, view state, is dropped.
    ViewDropped,
    /// M7: an empty group is dropped.
    GroupEmptyDropped,
    /// M10: a `min-size` or `inside-media` constraint is dropped.
    ConstraintDropped,
    /// M11, M20: a colour `sdkColour` cannot parse is left out.
    ColourUnparsed,
    /// M13: a path generator value outside the schema's range is clamped.
    GeneratorClamped,
    /// M15: a QR code's quiet zone above 16 modules is written as 16, the
    /// most v6 holds. Proposed by E1-14; Appendix C does not have it yet.
    QrQuietZoneClamped,
    /// M16: a crop prints differently once read as permille of the source.
    ImageCropOutputChanges,
    /// M17: two resources with the same bytes are merged.
    ResourceMerged,
    /// M17: a resource origin with an unknown source is dropped.
    ResourceOriginDropped,
    /// M18: an id outside the v6 pattern is replaced.
    IdReplaced,
    /// M18: a `makersbrain.*` extension is dropped.
    ExtensionDropped,
    /// M19: an element name longer than 256 characters is cut.
    ElementNameCut,
    /// T4: text in the bitmap face that the editor showed in another family.
    FontBitmap,
    /// T8: a text path whose target is not a path is dropped.
    TextPathDropped,
    /// O7: an image dither that never printed is dropped.
    ImageDitherUnused,
    /// D1: a field label longer than 256 characters is cut.
    DataLabelCut,
    /// D1: the label of a derived column, which v6 has no field for, is
    /// dropped when it differs from the column's name.
    DataLabelDropped,
    /// M11: a gradient or pattern that never painted (on a shape that is not
    /// filled, or a gradient beside a pattern) is dropped. Proposed by E1-15.
    PaintUnusedDropped,
    /// M17: a resource name longer than 256 characters is cut. Proposed by
    /// E1-15.
    ResourceNameCut,
    /// H7: the editor state is not an object, so it is ignored as the
    /// editor ignores it.
    EditorStateIgnored,
    /// H8: a field of the editor state that the editor's decoder drops or
    /// clamps is dropped or clamped the same way.
    EditorStateFieldInvalid,
}

impl NoticeCode {
    /// Every code, in the order of Appendix C, with H7 and H8 last.
    pub const ALL: &'static [NoticeCode] = &[
        Self::DocumentIdDerived,
        Self::DocumentTitleCut,
        Self::DocumentTimeAssumed,
        Self::ViewDropped,
        Self::GroupEmptyDropped,
        Self::ConstraintDropped,
        Self::ColourUnparsed,
        Self::GeneratorClamped,
        Self::QrQuietZoneClamped,
        Self::ImageCropOutputChanges,
        Self::ResourceMerged,
        Self::ResourceOriginDropped,
        Self::IdReplaced,
        Self::ExtensionDropped,
        Self::ElementNameCut,
        Self::FontBitmap,
        Self::TextPathDropped,
        Self::ImageDitherUnused,
        Self::DataLabelCut,
        Self::DataLabelDropped,
        Self::PaintUnusedDropped,
        Self::ResourceNameCut,
        Self::EditorStateIgnored,
        Self::EditorStateFieldInvalid,
    ];

    /// The code as Appendix C writes it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DocumentIdDerived => "document.id_derived",
            Self::DocumentTitleCut => "document.title_cut",
            Self::DocumentTimeAssumed => "document.time_assumed",
            Self::ViewDropped => "view.dropped",
            Self::GroupEmptyDropped => "group.empty_dropped",
            Self::ConstraintDropped => "constraint.dropped",
            Self::ColourUnparsed => "colour.unparsed",
            Self::GeneratorClamped => "generator.clamped",
            Self::QrQuietZoneClamped => "qr.quiet_zone_clamped",
            Self::ImageCropOutputChanges => "image.crop_output_changes",
            Self::ResourceMerged => "resource.merged",
            Self::ResourceOriginDropped => "resource.origin_dropped",
            Self::IdReplaced => "id.replaced",
            Self::ExtensionDropped => "extension.dropped",
            Self::ElementNameCut => "element.name_cut",
            Self::FontBitmap => "font.bitmap",
            Self::TextPathDropped => "text_path.dropped",
            Self::ImageDitherUnused => "image.dither_unused",
            Self::DataLabelCut => "data.label_cut",
            Self::DataLabelDropped => "data.label_dropped",
            Self::PaintUnusedDropped => "paint.unused_dropped",
            Self::ResourceNameCut => "resource.name_cut",
            Self::EditorStateIgnored => "editor_state.ignored",
            Self::EditorStateFieldInvalid => "editor_state.field_invalid",
        }
    }

    /// The rows of Appendix C that report the code.
    pub const fn rows(self) -> &'static str {
        match self {
            Self::DocumentIdDerived => "H1",
            Self::DocumentTitleCut => "H2",
            Self::DocumentTimeAssumed => "H3",
            Self::ViewDropped => "M5",
            Self::GroupEmptyDropped => "M7",
            Self::ConstraintDropped => "M10",
            Self::ColourUnparsed => "M11, M20",
            Self::GeneratorClamped => "M13",
            Self::QrQuietZoneClamped => "M15",
            Self::ImageCropOutputChanges => "M16",
            Self::ResourceMerged | Self::ResourceOriginDropped => "M17",
            Self::IdReplaced | Self::ExtensionDropped => "M18",
            Self::ElementNameCut => "M19",
            Self::FontBitmap => "T4",
            Self::TextPathDropped => "T8",
            Self::ImageDitherUnused => "O7",
            Self::DataLabelCut | Self::DataLabelDropped => "D1",
            Self::PaintUnusedDropped => "M11",
            Self::ResourceNameCut => "M17",
            Self::EditorStateIgnored => "H7",
            Self::EditorStateFieldInvalid => "H8",
        }
    }
}

impl fmt::Display for NoticeCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for NoticeCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for NoticeCode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::ALL
            .iter()
            .copied()
            .find(|code| code.as_str() == text)
            .ok_or_else(|| de::Error::custom(format!("unknown notice code {}", quoted(&text))))
    }
}

/// One value the converter dropped, remapped or interpreted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notice {
    /// The stable code.
    pub code: NoticeCode,
    /// The index of the v6 page, unless the notice is about the document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<usize>,
    /// The index of the element in the v5 file's `elements`, unless the
    /// notice is about the document or a page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<usize>,
    /// What happened, in English.
    pub message: String,
}

impl Notice {
    /// A notice about the whole document.
    pub fn document(code: NoticeCode, message: String) -> Self {
        Self {
            code,
            page: None,
            element: None,
            message,
        }
    }

    /// A notice about a page.
    pub fn page(code: NoticeCode, page: usize, message: String) -> Self {
        Self {
            code,
            page: Some(page),
            element: None,
            message,
        }
    }

    /// A notice about an element of a page.
    pub fn element(code: NoticeCode, page: usize, element: usize, message: String) -> Self {
        Self {
            code,
            page: Some(page),
            element: Some(element),
            message,
        }
    }
}

/// The notices of one conversion.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    /// In document order: the document's notices first, then each page's,
    /// each page's own before its elements', elements by their index in the
    /// v5 file. Notices about the same place keep the order the converter
    /// made them in.
    pub notices: Vec<Notice>,
}

impl Report {
    /// Adds a notice.
    pub fn push(&mut self, notice: Notice) {
        self.notices.push(notice);
    }

    /// Puts the notices in document order. The sort is stable, so the
    /// modules of the converter may report in any order of places.
    pub fn sort(&mut self) {
        self.notices
            .sort_by_key(|notice| (notice.page, notice.element));
    }

    /// Whether there is no notice.
    pub fn is_empty(&self) -> bool {
        self.notices.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::{Notice, NoticeCode, Report, cut, quoted};

    #[test]
    fn codes_are_those_of_appendix_c() {
        let codes: Vec<&str> = NoticeCode::ALL.iter().map(|code| code.as_str()).collect();
        assert_eq!(
            codes,
            [
                "document.id_derived",
                "document.title_cut",
                "document.time_assumed",
                "view.dropped",
                "group.empty_dropped",
                "constraint.dropped",
                "colour.unparsed",
                "generator.clamped",
                "qr.quiet_zone_clamped",
                "image.crop_output_changes",
                "resource.merged",
                "resource.origin_dropped",
                "id.replaced",
                "extension.dropped",
                "element.name_cut",
                "font.bitmap",
                "text_path.dropped",
                "image.dither_unused",
                "data.label_cut",
                "data.label_dropped",
                "paint.unused_dropped",
                "resource.name_cut",
                "editor_state.ignored",
                "editor_state.field_invalid",
            ]
        );
        for code in NoticeCode::ALL {
            let json = serde_json::to_string(code).unwrap();
            assert_eq!(serde_json::from_str::<NoticeCode>(&json).unwrap(), *code);
        }
        assert!(serde_json::from_str::<NoticeCode>("\"document.unknown\"").is_err());
    }

    #[test]
    fn notices_sort_into_document_order() {
        let message = String::new;
        let mut report = Report::default();
        report.push(Notice::element(NoticeCode::ColourUnparsed, 0, 5, message()));
        report.push(Notice::element(
            NoticeCode::GroupEmptyDropped,
            0,
            2,
            message(),
        ));
        report.push(Notice::page(NoticeCode::ViewDropped, 0, message()));
        report.push(Notice::document(NoticeCode::DocumentTitleCut, message()));
        report.push(Notice::element(
            NoticeCode::ConstraintDropped,
            0,
            2,
            message(),
        ));
        report.push(Notice::document(NoticeCode::DocumentIdDerived, message()));
        report.sort();
        let order: Vec<NoticeCode> = report.notices.iter().map(|notice| notice.code).collect();
        assert_eq!(
            order,
            [
                NoticeCode::DocumentTitleCut,
                NoticeCode::DocumentIdDerived,
                NoticeCode::ViewDropped,
                NoticeCode::GroupEmptyDropped,
                NoticeCode::ConstraintDropped,
                NoticeCode::ColourUnparsed,
            ]
        );
    }

    #[test]
    fn quotes_are_short_json_strings() {
        assert_eq!(quoted("a\"b"), r#""a\"b""#);
        let long = "é".repeat(70);
        assert_eq!(cut(&long), format!("{}...", "é".repeat(64)));
        assert_eq!(cut(&"x".repeat(64)), "x".repeat(64));
    }
}
