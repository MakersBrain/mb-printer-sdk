// SPDX-License-Identifier: AGPL-3.0-or-later
//! The canonical read: the v5 file as the SDK reads it today, with
//! `mb_studio_render::v5::Document::from_json` and `validate`, after a check that
//! it is version 5 at all. The file is then read again exactly (`json`), and
//! its editor state decoded and the [`EditorView`] built from both.

use std::fmt;

use mb_studio_render::model::{ErrorCode, MAX_DOCUMENT_BYTES, ModelError};
use mb_studio_render::v5::Document;
use serde_json::Value;

use crate::editor_state::{self, EditorState};
use crate::editor_view::EditorView;
use crate::json::{self, Json};
use crate::report::cut;

/// What [`convert`](crate::convert) reads from a v5 file.
pub(crate) struct Source<'a> {
    /// The file's bytes, which derive the id of a file without editor state
    /// (row H1).
    pub bytes: &'a [u8],
    /// The canonical part, as mb-printer-core reads and validates it.
    pub document: Document,
    /// `extensions["makersbrain.editor:state"]`, decoded as the editor
    /// decodes it.
    pub editor: EditorState,
    /// The file as the editor reads it.
    pub view: EditorView,
}

/// The `version` a refused file holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersionFound {
    /// The file has no `version` member.
    Missing,
    /// A number, such as 4 or 6.
    Number(String),
    /// Anything else, as JSON, cut to 64 characters.
    Other(String),
}

/// Why [`convert`](crate::convert) refused a file. The message names what it
/// found, and may quote short values from the file (see `report::quoted`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refusal {
    /// The bytes are not UTF-8 JSON, with serde_json's reason.
    NotJson(String),
    /// The JSON is not an object.
    NotAnObject,
    /// The file is not version 5. `studio` is true when its `format` is
    /// `makersbrain.studio`, a v6 document.
    Version {
        /// The version the file holds.
        found: VersionFound,
        /// Whether the file says it is a Studio document.
        studio: bool,
    },
    /// The file says version 5 but mb-printer-core cannot read it, with its
    /// reason.
    NotV5Document(String),
    /// mb-printer-core reads the file but its `validate` refuses it, with
    /// each reason.
    InvalidV5(Vec<String>),
    /// The file has no valid time for these fields (row H3), and no
    /// `--converted-at` was given.
    NeedsConvertedAt(Vec<&'static str>),
    /// The file holds a value that v6 cannot hold and that the converter
    /// cannot change without changing what prints, such as a barcode whose
    /// data is longer than v6 allows, with what and why.
    NotRepresentable(String),
    /// The converted document fails `mb_studio_render::model::validate`
    /// (story E1-05), as a flat file with the default limits, so it is not
    /// written: a template expression that v6 rule 8 refuses, such as an
    /// unclosed `{{` in a text or a transform neither evaluator knows, or a
    /// document larger than the 16 MiB a flat file may be, which is then
    /// checked as a package's `document.json` too, so every other error is
    /// listed with it. Each error names its code and
    /// its place, never a value of the file.
    InvalidV6(Vec<InvalidV6>),
}

/// One reason a converted document fails `model::validate`
/// ([`Refusal::InvalidV6`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidV6 {
    /// The error, with its code, fixed message and the JSON pointer of the
    /// v6 field, which holds only schema names and indices.
    pub error: ModelError,
    /// The index in the v5 file's `elements` of the element the error is
    /// on, when it is on an element or on the story of a text frame.
    pub element: Option<usize>,
}

impl fmt::Display for InvalidV6 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.error.code == ErrorCode::TooLarge {
            return write!(
                f,
                "{}: the document is larger than the {} MiB a flat .mbs.json may be; the \
                 converter writes flat files only; E3 writes it as a .mbs package",
                self.error.code,
                MAX_DOCUMENT_BYTES / (1024 * 1024)
            );
        }
        write!(f, "{}", self.error.code)?;
        if let Some(field) = &self.error.details.field {
            write!(f, " at {field}")?;
        }
        if let Some(element) = self.element {
            write!(f, " (v5 element {element})")?;
        }
        write!(f, ": {}", self.error.message)
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotJson(reason) => write!(f, "the file is not JSON: {reason}"),
            Self::NotAnObject => f.write_str("the file is not a JSON object"),
            Self::Version { found, studio } => {
                f.write_str("convert-v5 reads version 5 files only, and this file has ")?;
                match found {
                    VersionFound::Missing => f.write_str("no version")?,
                    VersionFound::Number(number) => write!(f, "version {number}")?,
                    VersionFound::Other(value) => {
                        write!(f, "version {value}, which is not a number")?
                    }
                }
                if *studio {
                    f.write_str(" (its format is makersbrain.studio)")?;
                }
                Ok(())
            }
            Self::NotV5Document(reason) => {
                write!(
                    f,
                    "the file says version 5 but is not a v5 document: {reason}"
                )
            }
            Self::InvalidV5(reasons) => write!(
                f,
                "the file is a v5 document that the SDK refuses: {}",
                reasons.join("; ")
            ),
            Self::NeedsConvertedAt(fields) => write!(
                f,
                "the file has no RFC 3339 {} in its editor state, so the time must come from \
                 --converted-at, which was not given",
                fields.join(" and ")
            ),
            Self::NotRepresentable(reason) => write!(
                f,
                "the file cannot be converted without changing what it prints: {reason}"
            ),
            Self::InvalidV6(errors) => {
                f.write_str(
                    "the converted document is not a valid v6 document, so it is not written: ",
                )?;
                for (index, error) in errors.iter().enumerate() {
                    if index > 0 {
                        f.write_str("; ")?;
                    }
                    write!(f, "{error}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for Refusal {}

/// Reads `bytes` as a v5 file, or refuses it.
pub(crate) fn read(bytes: &[u8]) -> Result<Source<'_>, Refusal> {
    let text = std::str::from_utf8(bytes).map_err(|error| Refusal::NotJson(error.to_string()))?;
    let value: Value =
        serde_json::from_str(text).map_err(|error| Refusal::NotJson(error.to_string()))?;
    let Value::Object(object) = &value else {
        return Err(Refusal::NotAnObject);
    };
    let studio = object.get("format").and_then(Value::as_str) == Some("makersbrain.studio");
    match object.get("version") {
        Some(Value::Number(number)) if number.as_u64() == Some(5) => {}
        Some(Value::Number(number)) => {
            return Err(Refusal::Version {
                found: VersionFound::Number(number.to_string()),
                studio,
            });
        }
        Some(other) => {
            return Err(Refusal::Version {
                found: VersionFound::Other(cut(&other.to_string())),
                studio,
            });
        }
        None => {
            return Err(Refusal::Version {
                found: VersionFound::Missing,
                studio,
            });
        }
    }
    let document =
        Document::from_json(text).map_err(|error| Refusal::NotV5Document(error.to_string()))?;
    document
        .validate()
        .map_err(|errors| Refusal::InvalidV5(errors.iter().map(ToString::to_string).collect()))?;
    // The exact read, for the editor state and every value the editor reads
    // that mb-printer-core's types do not keep: numbers as `JSON.parse` reads
    // them, key order, and fields mb-printer-core gives a default.
    let json = json::parse(text).map_err(|error| Refusal::NotJson(error.to_string()))?;
    let state = json
        .as_object()
        .and_then(|root| root.get("extensions"))
        .and_then(Json::as_object)
        .and_then(|extensions| extensions.get(editor_state::KEY));
    let editor = EditorState::decode(state);
    let view = EditorView::read(&document, &json, &editor);
    Ok(Source {
        bytes,
        document,
        editor,
        view,
    })
}
