// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rows T1 to T9 of Appendix C: stories, fonts and the bitmap face. Story
//! E1-16.
//!
//! Each text element is already the `text` frame `pages` writes, which
//! shows the story with its own v6 id and keeps `overflow` and
//! `verticalAlign` (T7). Here it gets that story, with one frame (T1), and
//! the document gets a font for each face the text prints in.
//!
//! Everything is read from the [`EditorView`](crate::EditorView), the text
//! as the editor holds it, and written as the editor's print path writes it
//! to the SDK (`toThermalDocument`, `sdk-document.ts:240-257`), so the faces,
//! sizes, colours and runs are those of the thermal output users get:
//!
//! - T2: the story's `text` is the element's, and its runs are the
//!   editor's, normalised as `normalizeRuns` does (`core/text/text-runs.ts:96-142`,
//!   ported in `editor_text`): runs that join to the text, none empty, each
//!   setting only what differs from the element, neighbours of one style
//!   merged, and none at all when none sets anything. There is one v6 run for
//!   each, so a story has runs exactly when the editor printed runs.
//! - T3, T4, T9, the faces: the face the editor prints an element in is
//!   `textFontId` (`core/document-settings.ts:39-50`), a font resource or,
//!   when there is none, `null`, which the SDK prints in its built-in 8x8
//!   bitmap face (`render/runs.rs:186-206`, and `render.rs:1104` for text
//!   without runs). A run's face is `runFontId` (`:18-37`). Each face is a
//!   document font: the bitmap face the font `bitmap-8x8`, family
//!   `Built-in 8x8`, `source.builtin: bitmap-8x8`, whatever family the
//!   editor showed, with `font.bitmap` when that family was not
//!   `sans-serif`, the editor's own name for the built-in face
//!   (`sdk-document.ts:197`); a font resource a font whose `source.resource`
//!   is the SHA-256 of the bytes the editor state's `fonts` holds for it,
//!   which the editor printed and saved, or, when the state has none that
//!   decode, the SHA-256 the v5 file gives that resource (E1-15 writes
//!   `resources` with the same bytes), with the family, weight and style
//!   of the editor state's `fonts` entry for it, or else those its own `name`, `OS/2` and `head`
//!   tables give (`sfnt`), with the resource's name without its extension,
//!   as the editor names a font file it imports (`formats/imports.ts:343`),
//!   for a family the tables do not give. Fonts with the same
//!   bytes, family, weight and style are one font. The story's default font
//!   is the element's face, and a run whose face differs gets its own
//!   `font`. The converter never adds DejaVu Sans or any other font file.
//! - T5: `size` and `letterSpacing` in micrometres, `color` as the editor's
//!   `sdkColour` writes it (opaque `#rrggbb`, as it printed), `italic` and
//!   `underline`, on the story's defaults when the element sets them and on
//!   a run when it sets them differently.
//! - T6: `align` and `lineHeight` always: the line height the editor shows
//!   and sends to print (`lineHeightPermille`, `sdk-document.ts:83`, `:255`),
//!   from the file's `lineHeightPermille`, else the editor state's
//!   `lineHeight`, else 1.2.
//! - T8: a text path becomes the frame's `path` when it names a path of the
//!   page, its offset from percent to permille; any other target is dropped
//!   with `text_path.dropped`.
//!
//! An outlined text's `outlinedText.font` is the font of the resource
//! `Placement::outlined_fonts` records for the path, and is left out when
//! neither the file nor the editor state has that resource.

mod sfnt;

use std::collections::{BTreeMap, BTreeSet};

use mb_studio_render::model::{Font, Story, StudioDocument};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::editor_text::{own_font, run_font_id};
use crate::editor_view::{ElementKind, FontStyle, HorizontalAlign, TextElement, TextRun};
use crate::header::is_v6_id;
use crate::js::{self, sdk_colour};
use crate::pages::{Placed, Placement, replacement_id};
use crate::read::{Refusal, Source};
use crate::report::{Notice, NoticeCode, Report, quoted};

/// The id of the font of the SDK's built-in 8x8 bitmap face.
pub const BITMAP_FONT: &str = "bitmap-8x8";

/// The family of the bitmap face's font.
const BITMAP_FAMILY: &str = "Built-in 8x8";

/// The family the editor gives text in the built-in face: what it reads for
/// a run whose `fontResource` is `null` (`sdk-document.ts:197`), and the
/// default of new text (`core/insert.ts:229`), shown as "System sans".
const EDITOR_BUILTIN_FAMILY: &str = "sans-serif";

/// The line height the editor gives text without one
/// (`defaultLineHeight`, `sdk-document.ts:82`).
const DEFAULT_LINE_HEIGHT: f64 = 1.2;

/// The longest family v6 allows, in characters.
const FAMILY_CHARACTERS: usize = 128;

/// The longest story text v6 allows, in characters.
const STORY_CHARACTERS: usize = 1_000_000;

/// The largest length v6 allows, in micrometres.
const MAX_UM: i64 = 100_000_000;

/// Maps the text of `source` into `document`: a story for each frame
/// `placement` placed, the document's fonts, text paths and the fonts of
/// outlined text, reporting to `report`.
///
/// # Errors
///
/// [`Refusal::NotRepresentable`] for a text longer than v6 allows, a size,
/// letter spacing or line height outside v6's range, or a face whose bytes
/// neither the file nor the editor state holds: each would print
/// differently.
pub(crate) fn map(
    source: &Source<'_>,
    placement: &Placement,
    document: &mut StudioDocument,
    report: &mut Report,
) -> Result<(), Refusal> {
    let view = &source.view;
    // The v5 elements in the order their v6 elements have on the page.
    let mut placed: Vec<(usize, &Placed)> = placement
        .elements
        .iter()
        .enumerate()
        .filter_map(|(index, placed)| placed.as_ref().map(|placed| (index, placed)))
        .collect();
    placed.sort_by_key(|(_, placed)| (placed.page, placed.index));

    let mut fonts = Fonts::new(source);
    let mut stories = Vec::new();
    // For each (page, element) of a frame or path: the field to set.
    let mut frames: BTreeMap<(usize, usize), (&str, Value)> = BTreeMap::new();
    for (index, placed) in placed {
        let element = &view.elements[index];
        match &element.kind {
            ElementKind::Text(text) => {
                let mut notices = Notices {
                    report,
                    page: placed.page,
                    element: index,
                };
                stories.push(story(
                    &placed.id,
                    &element.id,
                    text,
                    &mut fonts,
                    &mut notices,
                )?);
                if let Some(path) = text_path(text, view, placement, &mut notices) {
                    frames.insert((placed.page, placed.index), ("path", path));
                }
            }
            ElementKind::Path(path) if path.source_text.is_some() => {
                let font = placement
                    .outlined_fonts
                    .get(&index)
                    .and_then(|resource| fonts.id(Some(resource)));
                if let (Some(font), Some(text)) = (font, &path.source_text) {
                    frames.insert(
                        (placed.page, placed.index),
                        ("outlinedText", json!({"text": text, "font": font})),
                    );
                }
            }
            _ => {}
        }
    }

    for ((page, index), (key, value)) in frames {
        let mut element = serde_json::to_value(&document.pages[page].elements[index])
            .expect("elements serialise");
        element[key] = value;
        document.pages[page].elements[index] =
            serde_json::from_value(element).expect("the converter writes elements the types read");
    }
    document.stories = stories
        .into_iter()
        .map(|story| {
            serde_json::from_value::<Story>(story)
                .expect("the converter writes stories the generated types read")
        })
        .collect();
    document.fonts = fonts
        .fonts
        .into_iter()
        .map(|font| {
            serde_json::from_value::<Font>(font)
                .expect("the converter writes fonts the generated types read")
        })
        .collect();
    Ok(())
}

/// The report of one element.
struct Notices<'r> {
    report: &'r mut Report,
    page: usize,
    element: usize,
}

impl Notices<'_> {
    fn push(&mut self, code: NoticeCode, message: String) {
        self.report
            .push(Notice::element(code, self.page, self.element, message));
    }
}

/// Millimetres in micrometres, half away from zero (the editor's `mm`).
fn um(mm: f64) -> i64 {
    // Saturating: every v6 range lies well inside i64.
    #[allow(clippy::cast_possible_truncation)]
    let um = js::mm(mm) as i64;
    um
}

/// A length in micrometres, refused outside `min..=MAX_UM`.
fn length(what: &str, id: &str, mm: f64, min: i64) -> Result<i64, Refusal> {
    let value = um(mm);
    if (min..=MAX_UM).contains(&value) {
        Ok(value)
    } else {
        Err(Refusal::NotRepresentable(format!(
            "the {what} of the text {} is {value} micrometres, outside the v6 range {min} to \
             {MAX_UM}",
            quoted(id)
        )))
    }
}

/// The story of a text element (T1 to T6, T9), whose frame has the v6 id
/// `id`; `v5_id` names it in a refusal.
fn story(
    id: &str,
    v5_id: &str,
    text: &TextElement,
    fonts: &mut Fonts<'_>,
    notices: &mut Notices<'_>,
) -> Result<Value, Refusal> {
    let characters = text.text.chars().count();
    if characters > STORY_CHARACTERS {
        return Err(Refusal::NotRepresentable(format!(
            "the text {} has {characters} characters, more than the {STORY_CHARACTERS} a v6 \
             story holds",
            quoted(v5_id)
        )));
    }
    let source = fonts.source;
    let view_fonts = &source.view.fonts;
    let own = own_font(view_fonts, text);
    let own_id = fonts.face(own.as_deref(), v5_id)?;
    // T4: the families the editor showed for text it printed in the bitmap
    // face.
    let mut shown: Vec<&str> = Vec::new();
    if own.is_none() {
        shown.push(&text.font_family);
    }

    let mut defaults = Map::new();
    defaults.insert("font".into(), json!(own_id));
    defaults.insert(
        "size".into(),
        json!(length("size", v5_id, text.font_size, 1)?),
    );
    defaults.insert(
        "align".into(),
        json!(match text.horizontal_align {
            HorizontalAlign::Left => "left",
            HorizontalAlign::Center => "center",
            HorizontalAlign::Right => "right",
        }),
    );
    // T6: the line height the editor shows and prints with, always
    // (`lineHeightPermille`, `sdk-document.ts:83`, `:255`).
    defaults.insert(
        "lineHeight".into(),
        json!(line_height(v5_id, text.line_height)?),
    );
    // T5: as the editor writes them (`sdk-document.ts:251-254`).
    if let Some(colour) = text.color.as_deref().and_then(colour) {
        defaults.insert("color".into(), json!(colour));
    }
    if text.font_style == Some(FontStyle::Italic) {
        defaults.insert("italic".into(), json!(true));
    }
    if text.underline == Some(true) {
        defaults.insert("underline".into(), json!(true));
    }
    if let Some(spacing) = text.letter_spacing.filter(|spacing| *spacing != 0.0) {
        defaults.insert(
            "letterSpacing".into(),
            json!(length("letter spacing", v5_id, spacing, -MAX_UM)?),
        );
    }

    let mut story = Map::new();
    story.insert("id".into(), json!(id));
    story.insert("text".into(), json!(text.text));
    story.insert("defaults".into(), Value::Object(defaults));
    if let Some(runs) = &text.runs {
        let mut values = Vec::with_capacity(runs.len());
        for run in runs {
            let face = run_font_id(view_fonts, text, run);
            if face.is_none() {
                shown.push(run.font_family.as_deref().unwrap_or(&text.font_family));
            }
            let face_id = fonts.face(face.as_deref(), v5_id)?;
            values.push(run_value(
                run,
                (face_id != own_id).then_some(&face_id),
                v5_id,
            )?);
        }
        story.insert("runs".into(), Value::Array(values));
    }

    let mut families: Vec<&str> = Vec::new();
    for family in shown {
        if family != EDITOR_BUILTIN_FAMILY && !families.contains(&family) {
            families.push(family);
        }
    }
    if !families.is_empty() {
        let named: Vec<String> = families.iter().map(|family| quoted(family)).collect();
        notices.push(
            NoticeCode::FontBitmap,
            format!(
                "Text of this frame has no font resource, so it prints in the SDK's built-in \
                 8x8 bitmap face, but the editor showed it in {}; it gets the font \
                 {BITMAP_FONT}, the face it prints in, which the editor will show too.",
                named.join(" and ")
            ),
        );
    }
    Ok(Value::Object(story))
}

/// The line height the editor prints `line_height` with (the editor's
/// reading: the file's `lineHeightPermille`, else the editor state's
/// `lineHeight`, else 1.2), in permille as `lineHeightPermille` writes it:
/// `Math.round`, half up, which is half away from zero for a line height,
/// always positive. Refused outside the v6 range, 100 to 10000.
fn line_height(v5_id: &str, line_height: Option<f64>) -> Result<i64, Refusal> {
    let permille = js::round(line_height.unwrap_or(DEFAULT_LINE_HEIGHT) * 1000.0);
    if (100.0..=10_000.0).contains(&permille) {
        // A whole number from 100 to 10000.
        #[allow(clippy::cast_possible_truncation)]
        Ok(permille as i64)
    } else {
        Err(Refusal::NotRepresentable(format!(
            "the line height of the text {} is {} permille, outside the v6 range 100 to 10000",
            quoted(v5_id),
            crate::canonical::ecmascript_number(permille)
        )))
    }
}

/// A run's colour, or the element's: `sdkColour`, as the editor writes it
/// for the SDK. A colour it cannot read is left out, as the editor leaves
/// it out, so the text prints in the element's colour as it did.
fn colour(value: &str) -> Option<String> {
    sdk_colour(value)
        .filter(|hex| hex.len() == 7 && hex[1..].bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// One run (T2, T5, T9): its text and what it sets, `font` when its face
/// differs from the story's default.
fn run_value(run: &TextRun, font: Option<&String>, v5_id: &str) -> Result<Value, Refusal> {
    let mut value = Map::new();
    value.insert("text".into(), json!(run.text));
    if let Some(font) = font {
        value.insert("font".into(), json!(font));
    }
    if let Some(size) = run.font_size {
        value.insert(
            "size".into(),
            json!(length("size of a run", v5_id, size, 1)?),
        );
    }
    if let Some(colour) = run.color.as_deref().and_then(colour) {
        value.insert("color".into(), json!(colour));
    }
    if let Some(style) = run.font_style {
        value.insert("italic".into(), json!(style == FontStyle::Italic));
    }
    if let Some(underline) = run.underline {
        value.insert("underline".into(), json!(underline));
    }
    if let Some(spacing) = run.letter_spacing {
        value.insert(
            "letterSpacing".into(),
            json!(length("letter spacing of a run", v5_id, spacing, -MAX_UM)?),
        );
    }
    Ok(Value::Object(value))
}

/// T8: the frame's `path` when the text path names a path, else nothing,
/// with `text_path.dropped` when it names something else. An empty id names
/// nothing, as for the editor.
fn text_path(
    text: &TextElement,
    view: &crate::EditorView,
    placement: &Placement,
    notices: &mut Notices<'_>,
) -> Option<Value> {
    let target = text.text_path_id.as_deref().filter(|id| !id.is_empty())?;
    // The editor's `textPathFor` and SVG export: the element with that id
    // that is a path (`svg-export.ts:99-102`).
    let found = view
        .elements
        .iter()
        .enumerate()
        .find(|(_, element)| element.id == target);
    let reason = match found {
        Some((index, element)) => match (&element.kind, &placement.elements[index]) {
            (ElementKind::Path(_), Some(placed)) if placed.page == notices.page => {
                // Percent, 0 to 100 as the editor state decoder clamps it,
                // to permille, half away from zero.
                let offset = text.text_path_offset.unwrap_or(0.0);
                // A whole number from 0 to 1000.
                #[allow(clippy::cast_possible_truncation)]
                let permille = (offset.abs() * 10.0 + 0.5).floor().min(1000.0) as i64;
                return Some(json!({"element": placed.id, "offset": permille}));
            }
            (ElementKind::Path(_), _) => "a path of another page".to_owned(),
            (kind, _) => format!("a {}", kind_name(kind)),
        },
        None => "no element of the file".to_owned(),
    };
    notices.push(
        NoticeCode::TextPathDropped,
        format!(
            "The text path names {}, which is {reason}, not a path of the page; it is dropped. \
             The editor showed and exported this text straight, as it shows text without a \
             path, and thermal printing never set text on a path.",
            quoted(target)
        ),
    );
    None
}

/// The editor's name of an element type.
fn kind_name(kind: &ElementKind) -> &'static str {
    match kind {
        ElementKind::Text(_) => "text",
        ElementKind::Image(_) => "image",
        ElementKind::Svg(_) => "SVG",
        ElementKind::Line(_) => "line",
        ElementKind::Rectangle(_) => "rectangle",
        ElementKind::Ellipse(_) => "ellipse",
        ElementKind::Triangle(_) => "triangle",
        ElementKind::Polygon(_) => "polygon",
        ElementKind::Star(_) => "star",
        ElementKind::Path(_) => "path",
        ElementKind::Barcode(_) => "barcode",
        ElementKind::Qr(_) => "QR code",
        ElementKind::Group(_) => "group",
    }
}

/// The document's fonts, one for each face text prints in.
struct Fonts<'a> {
    source: &'a Source<'a>,
    /// The font of each face met so far: `None`, the bitmap face, or a v5
    /// font resource id; `None` as a value when the face cannot be named.
    by_face: BTreeMap<Option<String>, Option<String>>,
    /// The font of each (SHA-256, family, weight, style).
    by_description: BTreeMap<(String, String, i64, &'static str), String>,
    /// The font ids given, and `bitmap-8x8`.
    taken: BTreeSet<String>,
    /// The fonts, in the order the text first uses them.
    fonts: Vec<Value>,
}

impl<'a> Fonts<'a> {
    fn new(source: &'a Source<'a>) -> Self {
        Self {
            source,
            by_face: BTreeMap::new(),
            by_description: BTreeMap::new(),
            taken: BTreeSet::from([BITMAP_FONT.to_owned()]),
            fonts: Vec::new(),
        }
    }

    /// The font of a face text prints in, refused when the face's bytes are
    /// nowhere: the editor printed with them, so no other face would do.
    fn face(&mut self, face: Option<&str>, v5_id: &str) -> Result<String, Refusal> {
        self.id(face).ok_or_else(|| {
            Refusal::NotRepresentable(format!(
                "the text {} prints in the font resource {}, which neither the file nor its \
                 editor state holds",
                quoted(v5_id),
                quoted(face.unwrap_or_default())
            ))
        })
    }

    /// The font of `face` (`None`, the bitmap face, or a v5 font resource
    /// id), added the first time; `None` when the resource is neither in
    /// the file nor in the editor state.
    fn id(&mut self, face: Option<&str>) -> Option<String> {
        let key = face.map(str::to_owned);
        if let Some(id) = self.by_face.get(&key) {
            return id.clone();
        }
        let id = match face {
            None => {
                self.fonts.push(json!({
                    "id": BITMAP_FONT,
                    "family": BITMAP_FAMILY,
                    "weight": 400,
                    "style": "normal",
                    "source": {"builtin": BITMAP_FONT},
                }));
                Some(BITMAP_FONT.to_owned())
            }
            Some(resource) => self.resource_font(resource),
        };
        self.by_face.insert(key, id.clone());
        id
    }

    /// The font of a v5 font resource: the SHA-256 of the bytes the editor
    /// state holds for it, which the editor printed and saved, else its
    /// SHA-256 in the file, and its description.
    fn resource_font(&mut self, resource: &str) -> Option<String> {
        let view = &self.source.view;
        // A font resource of the file: text faces always are (the SDK's
        // `validate` refuses others), but an outlined text's resource is
        // only named by the editor state.
        let in_file = self
            .source
            .document
            .resources
            .iter()
            .find(|item| item.id == resource && item.media_type.starts_with("font/"));
        let in_state = view.fonts.iter().find(|font| font.id == resource);
        // The editor prints and saves a face of its state from the state's
        // own bytes (`sdkDocument` adds `fonts` to the resources,
        // `sdk-document.ts:215` and `:597-599`): named by their SHA-256,
        // whatever the state's `sha256` or the file says. E1-15 writes the
        // same bytes, or the file's when the state's do not decode.
        let state_bytes = in_state.and_then(crate::paints::state_font_bytes);
        let sha256 = match (&state_bytes, in_file) {
            (Some(bytes), _) => format!("{:x}", Sha256::digest(bytes)),
            (None, Some(item)) => item.sha256.clone(),
            (None, None) => return None,
        };
        let (family, weight, style) = match in_state.filter(|font| !font.family.trim().is_empty()) {
            Some(font) => (
                font.family.clone(),
                js::round(font.weight),
                match font.style {
                    FontStyle::Normal => "normal",
                    FontStyle::Italic => "italic",
                },
            ),
            None => {
                let described = state_bytes
                    .clone()
                    .or_else(|| {
                        in_file.and_then(mb_studio_render::v5::document::Resource::decoded_bytes)
                    })
                    .and_then(|bytes| sfnt::describe(&bytes));
                // The resource's name without its extension, the family the
                // editor gives a font file it knows nothing else about
                // (`importFont`, `formats/imports.ts:343`), or its id.
                let name = view
                    .resources
                    .iter()
                    .find(|item| item.id == resource)
                    .map(|item| without_extension(&item.name).trim().to_owned())
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| resource.to_owned());
                match described {
                    Some(described) => (
                        described.family.unwrap_or(name),
                        f64::from(described.weight),
                        if described.italic { "italic" } else { "normal" },
                    ),
                    None => (name, 400.0, "normal"),
                }
            }
        };
        let family: String = family.chars().take(FAMILY_CHARACTERS).collect();
        // A whole number from 100 to 900, the v6 range.
        #[allow(clippy::cast_possible_truncation)]
        let weight = weight.clamp(100.0, 900.0) as i64;
        let description = (sha256.clone(), family.clone(), weight, style);
        if let Some(id) = self.by_description.get(&description) {
            return Some(id.clone());
        }
        let id = if is_v6_id(resource) && !self.taken.contains(resource) {
            resource.to_owned()
        } else {
            replacement_id(resource, &self.taken)
        };
        self.taken.insert(id.clone());
        self.by_description.insert(description, id.clone());
        self.fonts.push(json!({
            "id": id,
            "family": family,
            "weight": weight,
            "style": style,
            "source": {"resource": sha256},
        }));
        Some(id)
    }
}

/// `name.replace(/\.[^.]+$/, '')`: the name without its last extension.
fn without_extension(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !extension.is_empty() => stem,
        _ => name,
    }
}
