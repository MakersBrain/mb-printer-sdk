// SPDX-License-Identifier: AGPL-3.0-or-later
//! The errors of [`validate`](super::validate): a code, a fixed message and
//! the place, as the wire error of the architecture plan (8.2) wants them.

use std::fmt;

/// Why a document was refused. Each code has a fixed message, and neither
/// carries anything from the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum ErrorCode {
    /// The input is larger than [`DocumentLimits::max_input_bytes`](super::DocumentLimits::max_input_bytes).
    TooLarge,
    /// The input is not UTF-8 JSON.
    NotJson,
    /// More pages than [`DocumentLimits::max_pages`](super::DocumentLimits::max_pages).
    TooManyPages,
    /// More elements, on all pages together, than
    /// [`DocumentLimits::max_elements`](super::DocumentLimits::max_elements).
    TooManyElements,
    /// More resources than [`DocumentLimits::max_resources`](super::DocumentLimits::max_resources).
    TooManyResources,
    /// A resource larger than
    /// [`DocumentLimits::max_resource_bytes`](super::DocumentLimits::max_resource_bytes).
    ResourceTooLarge,
    /// The document does not match `studio-v6.schema.json`.
    Schema,
    /// The document matches the schema but not the generated types. The two
    /// come from the same schema, so this is a bug in the generator.
    Model,
    /// Rule 1: an id is used twice within its kind, or a resource hash twice.
    DuplicateId,
    /// Rule 2: a reference does not resolve to what it must name.
    Reference,
    /// Rule 3: an element is a child of more than one group.
    GroupShared,
    /// Rule 3: groups contain each other.
    GroupCycle,
    /// Rule 2: zones clone each other (`cloneOf`).
    ZoneCycle,
    /// Rule 4: a story's runs do not join to its text.
    StoryRuns,
    /// Rule 4: a story has more `paragraphs` entries than paragraphs.
    StoryParagraphs,
    /// Rule 5: a story is shown by no text frame, or by more than one.
    StoryFrame,
    /// Rule 5: a story has `frames`, which is reserved for flow mode.
    StoryThreading,
    /// Rule 6: the offsets of a gradient's stops decrease.
    GradientOrder,
    /// Rule 6: continuous media of fixed length without `fixedLength`.
    ContinuousLength,
    /// Rule 6: continuous media whose `minLength` exceeds its `maxLength`.
    ContinuousRange,
    /// Rule 7: a resource's `dataBase64` is missing in a flat file, present in
    /// a package, or not base64.
    ResourceData,
    /// Rule 7: a resource's bytes do not have its `sha256`.
    ResourceHash,
    /// Rule 7: a resource's bytes are not `byteLength` long.
    ResourceLength,
    /// Rule 8: two data fields have the same key, or a derived column repeats
    /// a field or another derived column.
    DataDuplicate,
    /// Rule 8: `quantityField` names no field and no derived column.
    DataQuantityField,
    /// Rule 8: a `{{...}}` expression does not parse.
    DataExpression,
    /// Rule 9: two swatches have the same spot name.
    SpotDuplicate,
    /// Rule 2: a resource's `mediaType` does not fit its use: an image must
    /// be PNG or JPEG, an SVG `image/svg+xml`, a font `font/*`.
    ResourceMedia,
    /// Rule 11: a zone is not inside its page, or a profile's printable
    /// bounds are not inside every page it outputs.
    Bounds,
    /// Rule 11: an imposition grid has more slots than a sheet may have.
    SheetSlots,
    /// Rule 11: a profile names a media preset without a printer model.
    MediaPreset,
}

impl ErrorCode {
    /// Every code, in declaration order.
    pub const ALL: &'static [ErrorCode] = &[
        Self::TooLarge,
        Self::NotJson,
        Self::TooManyPages,
        Self::TooManyElements,
        Self::TooManyResources,
        Self::ResourceTooLarge,
        Self::Schema,
        Self::Model,
        Self::DuplicateId,
        Self::Reference,
        Self::GroupShared,
        Self::GroupCycle,
        Self::ZoneCycle,
        Self::StoryRuns,
        Self::StoryParagraphs,
        Self::StoryFrame,
        Self::StoryThreading,
        Self::GradientOrder,
        Self::ContinuousLength,
        Self::ContinuousRange,
        Self::ResourceData,
        Self::ResourceHash,
        Self::ResourceLength,
        Self::DataDuplicate,
        Self::DataQuantityField,
        Self::DataExpression,
        Self::SpotDuplicate,
        Self::ResourceMedia,
        Self::Bounds,
        Self::SheetSlots,
        Self::MediaPreset,
    ];

    /// The code as the wire error writes it, such as `document.reference`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TooLarge => "document.too_large",
            Self::NotJson => "document.not_json",
            Self::TooManyPages => "document.too_many_pages",
            Self::TooManyElements => "document.too_many_elements",
            Self::TooManyResources => "document.too_many_resources",
            Self::ResourceTooLarge => "document.resource_too_large",
            Self::Schema => "document.schema",
            Self::Model => "document.model",
            Self::DuplicateId => "document.duplicate_id",
            Self::Reference => "document.reference",
            Self::GroupShared => "document.group_shared",
            Self::GroupCycle => "document.group_cycle",
            Self::ZoneCycle => "document.zone_cycle",
            Self::StoryRuns => "document.story_runs",
            Self::StoryParagraphs => "document.story_paragraphs",
            Self::StoryFrame => "document.story_frame",
            Self::StoryThreading => "document.story_threading",
            Self::GradientOrder => "document.gradient_order",
            Self::ContinuousLength => "document.continuous_length",
            Self::ContinuousRange => "document.continuous_range",
            Self::ResourceData => "document.resource_data",
            Self::ResourceHash => "document.resource_hash",
            Self::ResourceLength => "document.resource_length",
            Self::DataDuplicate => "document.data_duplicate",
            Self::DataQuantityField => "document.data_quantity_field",
            Self::DataExpression => "document.data_expression",
            Self::SpotDuplicate => "document.spot_duplicate",
            Self::ResourceMedia => "document.resource_media",
            Self::Bounds => "document.bounds",
            Self::SheetSlots => "document.sheet_slots",
            Self::MediaPreset => "document.media_preset",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Where an error is, without anything the user wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct ErrorDetails {
    /// The index of the page in `pages`, when the error is on one page.
    pub page: Option<usize>,
    /// A JSON pointer made only of the schema's property names and array
    /// indices, such as `/pages/0/elements/3/children/1`. Under
    /// `extensions` and under a record of `data.records`, whose keys the user
    /// chooses, it stops at the map: `/extensions`, `/data/records/2`.
    pub field: Option<String>,
}

/// One reason [`validate`](super::validate) refused a document. Safe to show
/// and to log: the message is fixed text, and the details hold only a page
/// index and a schema field.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModelError {
    /// What is wrong.
    pub code: ErrorCode,
    /// A fixed English sentence for the code. It never holds document data.
    pub message: &'static str,
    /// Where it is wrong.
    pub details: ErrorDetails,
}

impl ModelError {
    pub(crate) fn new(code: ErrorCode, message: &'static str) -> Self {
        Self {
            code,
            message,
            details: ErrorDetails::default(),
        }
    }

    /// An error at `field`, a pointer of schema names and indices. The page
    /// index is read from a pointer that starts with `/pages/<index>`.
    pub(crate) fn at(code: ErrorCode, message: &'static str, field: String) -> Self {
        let page = field
            .strip_prefix("/pages/")
            .and_then(|rest| rest.split('/').next())
            .and_then(|index| index.parse().ok());
        Self {
            code,
            message,
            details: ErrorDetails {
                page,
                field: Some(field),
            },
        }
    }
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)?;
        if let Some(field) = &self.details.field {
            write!(f, " (at {field})")?;
        }
        Ok(())
    }
}

impl std::error::Error for ModelError {}
