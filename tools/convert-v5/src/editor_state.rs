// SPDX-License-Identifier: AGPL-3.0-or-later
//! The editor state of a v5 file, `extensions["makersbrain.editor:state"]`,
//! which only mb-studio's TypeScript reads today.
//!
//! [`EditorState::decode`] ports `decodeEditorMetadata` and its helpers
//! (mb-studio `packages/studio-editor/src/engine/editor-metadata.ts:267-480`,
//! with `ditherSetting`, `gradientSetting` and `patternSetting` from
//! `core/document-settings.ts:52-98` and `resourceOrigin` from
//! `core/resources.ts:41-45`). Unlike `completeEditorMetadata` (`:198-211`),
//! a missing field stays missing: the converter never invents an id with
//! `uuid()` or a time with `new Date()`.
//!
//! What the editor does with an editor state it cannot use, and so the
//! converter:
//!
//! - A state that is not a JSON object is ignored as a whole, as if the file
//!   had none: `editor_state.ignored` (row H7).
//! - In a state that is an object, each field the decoder refuses is
//!   dropped on its own, and the file's own value, or the editor's default,
//!   is read instead; a value out of range is clamped. Some fields go as a
//!   whole: a template with one bad record, a continuous setting with one
//!   bad number, all of an element's runs for one bad run, a gradient left
//!   with fewer than two stops. Each such field gets an
//!   `editor_state.field_invalid` notice that names it.
//!
//! The decoder is typed where the editor's is not, so it differs from the
//! editor for states the editor never writes, each time keeping less, never
//! more:
//!
//! - Keys that no editor type has, which the editor would carry along unread
//!   inside a `template`, a font or a `fallback`, are not kept.
//! - A `fallback` (the editable shape behind an SVG drawing) is checked
//!   field by field, where the editor takes it as it is: a field of the
//!   wrong type is dropped with a notice, and a fallback without its
//!   `strokeWidth`, `filled` or, for a path, valid `commands` is ignored, so
//!   the element stays the SVG drawing the file prints. The editor reads a
//!   fallback only for an SVG element, so on any other element only a
//!   fallback its own `fallbackElement` refuses is reported, and nothing
//!   the stricter check finds. Files saved by older Studio versions may
//!   hold fallbacks that only this check refuses; see the README.
//! - Where the editor compares `String(value)` with a list of words and then
//!   keeps the value itself (`lengthMode`, a gradient's or pattern's `type`,
//!   a constraint's `kind`, a fallback's `type`), the value must be a string:
//!   `["fixed"]` passes the editor's test and then breaks its later
//!   comparisons. Where the editor keeps `String(value)`, as for an image's
//!   `fit`, the port does the same.
//! - Elements are looked up by own keys only: an id such as `constructor`
//!   would find `Object.prototype` members in the editor.

use std::collections::BTreeMap;

use mb_studio_render::v5::Document;
use mb_studio_render::v5::document::Element as CoreElement;

use crate::editor_view::common_of;
use crate::editor_view::{
    BatchLengthMode, Bounds, Constraint, ConstraintKind, ConstraintValue, ContinuousSettings,
    DerivedField, Dither, DitherAlgorithm, ElementKind, FillGradient, FillPattern, FillRule,
    FontResource, FontStyle, Generator, GradientKind, GradientStop, ImageFit, LengthMode,
    PathCommand, PathCommandKind, PathElement, PatternKind, Perspective, ResourceOrigin, Shape,
    StrokeCap, StrokeDash, StrokeJoin, Template, TextRun,
};
use crate::js;
use crate::json::{Json, Object};
use crate::report::{Notice, NoticeCode, Report, quoted};

/// The extension key of the editor state.
pub(crate) const KEY: &str = "makersbrain.editor:state";

/// The editor state as `decodeEditorMetadata` reads it: each field present
/// only when the file has it and the decoder accepts it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct EditorState {
    /// `id`, when it is a string.
    pub id: Option<String>,
    /// `createdAt`, when it is a string.
    pub created_at: Option<String>,
    /// `modifiedAt`, when it is a string.
    pub modified_at: Option<String>,
    /// `template`, when it is a valid template.
    pub template: Option<Template>,
    /// `continuousSettings`, when valid.
    pub continuous_settings: Option<ContinuousSettings>,
    /// The valid fields of `mediaLayout`, when it has one.
    pub media_layout: Option<MediaLayout>,
    /// The valid fonts, when `fonts` is an array.
    pub fonts: Option<Vec<FontResource>>,
    /// The string names, when `resourceNames` is an object.
    pub resource_names: Option<BTreeMap<String, String>>,
    /// The valid origins, when `resourceOrigins` is an object.
    pub resource_origins: Option<BTreeMap<String, ResourceOrigin>>,
    /// The element entries that are objects, when `elements` is an object.
    pub elements: Option<BTreeMap<String, ElementState>>,
    /// What the state was when the file has one that is not an object, such
    /// as "a string": the editor ignores it, and the converter reports it.
    pub ignored: Option<&'static str>,
    /// The fields the decoder dropped or clamped.
    pub issues: Vec<Issue>,
}

/// `mediaLayout`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct MediaLayout {
    pub bleed_mm: Option<f64>,
    pub safe_area: Option<Bounds>,
    pub show_cut_line: Option<bool>,
    pub registration_marks: Option<bool>,
    pub paper_color: Option<String>,
}

/// An entry of `elements`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ElementState {
    pub name: String,
    pub visible: Option<bool>,
    pub locked: Option<bool>,
    pub font_family: Option<String>,
    pub font_weight: Option<f64>,
    pub letter_spacing: Option<f64>,
    pub line_height: Option<f64>,
    pub text_path_id: Option<String>,
    pub text_path_offset: Option<f64>,
    pub runs: Option<Vec<TextRun>>,
    pub fit: Option<ImageFit>,
    pub fit_to_box: bool,
    pub dither: Option<Dither>,
    pub invert: Option<bool>,
    pub fill_gradient: Option<FillGradient>,
    pub fill_pattern: Option<FillPattern>,
    pub paint: Option<ShapePaint>,
    pub opacity: Option<f64>,
    pub constraints: Option<Vec<Constraint>>,
    pub fallback: Option<Fallback>,
}

/// `ShapePaint`: the paint of rectangles, ellipses, triangles and lines,
/// which the file holds only in part.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ShapePaint {
    pub fill_color: Option<String>,
    pub stroke_color: Option<String>,
    pub stroke_dash: Option<StrokeDash>,
    pub stroke_cap: Option<StrokeCap>,
    pub stroke_join: Option<StrokeJoin>,
    pub corner_radius: Option<f64>,
}

/// The editable shape saved behind an SVG drawing, with the base fields
/// that survive `{ ...fallback, ...base }` where the file has none.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Fallback {
    pub kind: ElementKind,
    pub opacity: Option<f64>,
    pub group_id: Option<String>,
    pub constraints: Option<Vec<Constraint>>,
}

/// A field of the editor state that the decoder dropped or clamped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Issue {
    /// The id of the element entry it is in, if any.
    pub element: Option<String>,
    /// The resource id of the `resourceNames` or `resourceOrigins` entry it
    /// is, if any.
    pub resource: Option<String>,
    /// Where it is, such as `elements["logo"].opacity`.
    pub path: String,
    /// What the decoder did.
    pub effect: Effect,
    /// Whether it is in a `fallback`, which only an SVG element uses.
    pub scope: Scope,
}

/// Where in the state an issue is, for what the editor does with it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Anywhere but in a `fallback`.
    #[default]
    Plain,
    /// A `fallback` that `fallbackElement` itself refuses.
    Fallback,
    /// A `fallback` field, or a whole `fallback`, that only the port's
    /// stricter check refuses.
    FallbackField,
}

/// What the decoder did with a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Dropped.
    Ignored,
    /// Dropped, with what follows from it.
    IgnoredThen(&'static str),
    /// A gradient dropped because fewer than two of its stops are valid.
    TooFewStops,
    /// Clamped into this range.
    Clamped(&'static str),
}

/// Collects issues while decoding, with the path so far.
struct Issues<'a> {
    list: &'a mut Vec<Issue>,
    element: Option<String>,
    resource: Option<String>,
    path: String,
    scope: Scope,
}

impl<'a> Issues<'a> {
    fn new(list: &'a mut Vec<Issue>) -> Self {
        Issues {
            list,
            element: None,
            resource: None,
            path: String::new(),
            scope: Scope::Plain,
        }
    }

    fn at(&mut self, segment: &str) -> Issues<'_> {
        Issues {
            list: self.list,
            element: self.element.clone(),
            resource: self.resource.clone(),
            path: format!("{}{segment}", self.path),
            scope: self.scope,
        }
    }

    /// The same place, in `scope`.
    fn scoped(&mut self, scope: Scope) -> Issues<'_> {
        let mut issues = self.at("");
        issues.scope = scope;
        issues
    }

    /// The entry of resource `id` in a map of resources.
    fn resource(&mut self, id: &str) -> Issues<'_> {
        let mut issues = self.key(id);
        issues.resource = Some(id.to_owned());
        issues
    }

    fn field(&mut self, name: &str) -> Issues<'_> {
        let segment = if self.path.is_empty() {
            name.to_owned()
        } else {
            format!(".{name}")
        };
        self.at(&segment)
    }

    fn index(&mut self, index: usize) -> Issues<'_> {
        self.at(&format!("[{index}]"))
    }

    fn key(&mut self, key: &str) -> Issues<'_> {
        self.at(&format!("[{}]", quoted(key)))
    }

    fn push(&mut self, effect: Effect) {
        self.list.push(Issue {
            element: self.element.clone(),
            resource: self.resource.clone(),
            path: self.path.clone(),
            effect,
            scope: self.scope,
        });
    }

    fn ignored(&mut self) {
        self.push(Effect::Ignored);
    }
}

impl EditorState {
    /// Reads the state as `decodeEditorMetadata` does. Anything but an
    /// object is no state at all.
    pub(crate) fn decode(value: Option<&Json>) -> Self {
        let state = match value {
            None => return Self::default(),
            Some(Json::Object(state)) => state,
            Some(other) => {
                return Self {
                    ignored: Some(other.kind()),
                    ..Self::default()
                };
            }
        };
        let mut list = Vec::new();
        let mut issues = Issues::new(&mut list);
        let mut string = |key: &str| match state.get(key) {
            None => None,
            Some(Json::String(text)) => Some(text.clone()),
            Some(_) => {
                issues.field(key).ignored();
                None
            }
        };
        let id = string("id");
        let created_at = string("createdAt");
        let modified_at = string("modifiedAt");
        let template = state.get("template").and_then(|value| {
            let template = template(value);
            if template.is_none() {
                issues.field("template").ignored();
            }
            template
        });
        let continuous_settings = state.get("continuousSettings").and_then(|value| {
            let settings = continuous_settings(value);
            if settings.is_none() {
                issues.field("continuousSettings").ignored();
            }
            settings
        });
        let media_layout = state
            .get("mediaLayout")
            .and_then(|value| media_layout(value, &mut issues.field("mediaLayout")));
        let fonts = state.get("fonts").and_then(|value| match value {
            Json::Array(items) => Some(fonts(items, &mut issues.field("fonts"))),
            _ => {
                issues.field("fonts").ignored();
                None
            }
        });
        let resource_names = state.get("resourceNames").and_then(|value| match value {
            Json::Object(names) => {
                let mut issues = issues.field("resourceNames");
                Some(
                    names
                        .iter()
                        .filter_map(|(id, name)| match name {
                            Json::String(name) => Some((id.to_owned(), name.clone())),
                            _ => {
                                issues.resource(id).ignored();
                                None
                            }
                        })
                        .collect(),
                )
            }
            _ => {
                issues.field("resourceNames").ignored();
                None
            }
        });
        let resource_origins = state.get("resourceOrigins").and_then(|value| match value {
            Json::Object(origins) => {
                let mut issues = issues.field("resourceOrigins");
                Some(
                    origins
                        .iter()
                        .filter_map(|(id, origin)| match resource_origin(origin) {
                            Some(origin) => Some((id.to_owned(), origin)),
                            None => {
                                issues.resource(id).ignored();
                                None
                            }
                        })
                        .collect(),
                )
            }
            _ => {
                issues.field("resourceOrigins").ignored();
                None
            }
        });
        let elements = state.get("elements").and_then(|value| match value {
            Json::Object(entries) => Some(elements(entries, &mut issues.field("elements"))),
            _ => {
                issues.field("elements").ignored();
                None
            }
        });
        Self {
            id,
            created_at,
            modified_at,
            template,
            continuous_settings,
            media_layout,
            fonts,
            resource_names,
            resource_origins,
            elements,
            ignored: None,
            issues: list,
        }
    }

    /// The notices: `editor_state.ignored` for a state that is not an
    /// object, naming the JSON type found and nothing of its content, and
    /// `editor_state.field_invalid` for each field dropped or clamped, of
    /// the fields the editor goes on to use. The editor decodes every entry
    /// of `elements`, `resourceNames` and `resourceOrigins`, and reads each
    /// only for an element or resource of the file, by id: an entry no
    /// element or resource has is not reported. A field of an element entry
    /// is reported on the first element with that id. A `fallback` is read
    /// only for an SVG element: on any other, a fallback the editor's
    /// `fallbackElement` refuses is reported as ignored, with no more said,
    /// and what only the port's stricter check refuses is not reported.
    pub(crate) fn report(&self, document: &Document, report: &mut Report) {
        if let Some(kind) = self.ignored {
            report.push(Notice::document(
                NoticeCode::EditorStateIgnored,
                format!(
                    "The editor state (extension {KEY}) is {kind}, not an object; it is \
                     ignored, as the editor ignores it."
                ),
            ));
        }
        for issue in &self.issues {
            if let Some(id) = &issue.resource
                && !document.resources.iter().any(|resource| resource.id == *id)
            {
                continue;
            }
            let place = match &issue.element {
                None => None,
                Some(id) => {
                    let found = document
                        .elements
                        .iter()
                        .enumerate()
                        .find(|(_, element)| common_of(element).id == *id);
                    match found {
                        Some(found) => Some(found),
                        None => continue,
                    }
                }
            };
            let mut effect = issue.effect;
            if let Some((_, element)) = place
                && !matches!(element, CoreElement::Svg { .. })
            {
                match issue.scope {
                    Scope::Plain => {}
                    Scope::Fallback => effect = Effect::Ignored,
                    Scope::FallbackField => continue,
                }
            }
            let message = match effect {
                Effect::Ignored => format!(
                    "The editor state's {} is not valid; it is ignored, as the editor ignores it.",
                    issue.path
                ),
                Effect::IgnoredThen(then) => format!(
                    "The editor state's {} is not valid; it is ignored, as the editor ignores it, \
                     so {then}.",
                    issue.path
                ),
                Effect::TooFewStops => format!(
                    "The editor state's {} has fewer than two valid stops; it is ignored, as the \
                     editor ignores it.",
                    issue.path
                ),
                Effect::Clamped(range) => format!(
                    "The editor state's {} is out of range ({range}); it is read as the nearest \
                     value in range, as the editor reads it.",
                    issue.path
                ),
            };
            let notice = match place {
                None => Notice::document(NoticeCode::EditorStateFieldInvalid, message),
                Some((index, _)) => {
                    Notice::element(NoticeCode::EditorStateFieldInvalid, 0, index, message)
                }
            };
            report.push(notice);
        }
    }
}

/// A string of at most 64 UTF-16 code units: the editor's `colour`.
fn colour(value: &Json) -> Option<String> {
    value
        .as_str()
        .filter(|text| js::length(text) <= 64)
        .map(str::to_owned)
}

/// One of `words`, by strict equality.
fn pick<T: Copy>(value: &Json, words: &[(&str, T)]) -> Option<T> {
    let text = value.as_str()?;
    words
        .iter()
        .find(|(word, _)| *word == text)
        .map(|(_, item)| *item)
}

/// The value of `key` when `accept` takes it; a value it refuses is
/// reported and dropped, an absent one is not.
fn accepted<'a>(
    object: &'a Object,
    key: &str,
    accept: impl Fn(&Json) -> bool,
    issues: &mut Issues<'_>,
) -> Option<&'a Json> {
    match object.get(key) {
        Some(value) if accept(value) => Some(value),
        Some(_) => {
            issues.field(key).ignored();
            None
        }
        None => None,
    }
}

fn is_string(value: &Json) -> bool {
    value.as_str().is_some()
}

fn is_bool(value: &Json) -> bool {
    value.as_bool().is_some()
}

fn is_finite(value: &Json) -> bool {
    value.as_finite().is_some()
}

/// A string as an owned value.
fn owned(value: &Json) -> Option<String> {
    value.as_str().map(str::to_owned)
}

const STROKE_DASHES: &[(&str, StrokeDash)] = &[
    ("solid", StrokeDash::Solid),
    ("dashed", StrokeDash::Dashed),
    ("dotted", StrokeDash::Dotted),
];
const STROKE_CAPS: &[(&str, StrokeCap)] = &[
    ("butt", StrokeCap::Butt),
    ("round", StrokeCap::Round),
    ("square", StrokeCap::Square),
];
const STROKE_JOINS: &[(&str, StrokeJoin)] = &[
    ("miter", StrokeJoin::Miter),
    ("round", StrokeJoin::Round),
    ("bevel", StrokeJoin::Bevel),
];
const FONT_STYLES: &[(&str, FontStyle)] =
    &[("normal", FontStyle::Normal), ("italic", FontStyle::Italic)];

/// `isTemplate` (`editor-metadata.ts:319-346`) and the template it accepts.
fn template(value: &Json) -> Option<Template> {
    let value = value.as_object()?;
    let fields: Vec<String> = value
        .get("fields")?
        .as_array()?
        .iter()
        .map(|field| field.as_str().map(str::to_owned))
        .collect::<Option<_>>()?;
    let quantity_field = match value.get("quantityField") {
        None => None,
        Some(field) => {
            let field = field.as_str()?;
            if !fields.iter().any(|name| name == field) {
                return None;
            }
            Some(field.to_owned())
        }
    };
    let records = value.get("records")?.as_array()?;
    let current_record = value
        .get("currentRecord")?
        .as_f64()
        .filter(|record| js::is_safe_integer(*record))?;
    let derived = match value.get("derived") {
        None => None,
        Some(derived) => Some(
            derived
                .as_array()?
                .iter()
                .map(|item| {
                    let item = item.as_object()?;
                    Some(DerivedField {
                        name: item.get("name")?.as_str()?.to_owned(),
                        expression: item.get("expression")?.as_str()?.to_owned(),
                    })
                })
                .collect::<Option<Vec<_>>>()?,
        ),
    };
    let field_labels = match value.get("fieldLabels") {
        None => None,
        Some(labels) => Some(string_map(labels)?),
    };
    let records = records.iter().map(string_map).collect::<Option<Vec<_>>>()?;
    // A safe integer fits an i64.
    #[allow(clippy::cast_possible_truncation)]
    let current_record = current_record as i64;
    Some(Template {
        fields,
        quantity_field,
        field_labels,
        records,
        current_record,
        derived,
    })
}

/// An object whose values are all strings.
fn string_map(value: &Json) -> Option<BTreeMap<String, String>> {
    value
        .as_object()?
        .iter()
        .map(|(key, value)| Some((key.to_owned(), value.as_str()?.to_owned())))
        .collect()
}

/// `continuousMediaSettings` (`editor-metadata.ts:347-373`).
fn continuous_settings(value: &Json) -> Option<ContinuousSettings> {
    let value = value.as_object()?;
    if value.get("version")?.as_f64()? != 1.0 {
        return None;
    }
    let length_mode = pick(
        value.get("lengthMode")?,
        &[
            ("fixed", LengthMode::Fixed),
            ("fit-content", LengthMode::FitContent),
        ],
    )?;
    let batch_length_mode = pick(
        value.get("batchLengthMode")?,
        &[
            ("per-record", BatchLengthMode::PerRecord),
            ("uniform-longest", BatchLengthMode::UniformLongest),
        ],
    )?;
    let length = |key: &str| {
        value
            .get(key)
            .and_then(Json::as_finite)
            .filter(|length| *length >= 0.0)
    };
    let preferred = |key: &str| match value.get(key) {
        None => Some(None),
        Some(length) => length.as_finite().filter(|length| *length > 0.0).map(Some),
    };
    Some(ContinuousSettings {
        version: 1,
        length_mode,
        fixed_length_mm: length("fixedLengthMm")?,
        leading_margin_mm: length("leadingMarginMm")?,
        trailing_margin_mm: length("trailingMarginMm")?,
        preferred_minimum_length_mm: preferred("preferredMinimumLengthMm")?,
        preferred_maximum_length_mm: preferred("preferredMaximumLengthMm")?,
        batch_length_mode,
    })
}

/// `mediaLayoutSettings` (`editor-metadata.ts:285-318`): each field on its
/// own, nothing when no field is valid.
fn media_layout(value: &Json, issues: &mut Issues<'_>) -> Option<MediaLayout> {
    let Some(value) = value.as_object() else {
        issues.ignored();
        return None;
    };
    let bleed_mm = value
        .get("bleedMm")
        .and_then(|bleed| match bleed.as_finite() {
            Some(bleed) if bleed < 0.0 => {
                issues.field("bleedMm").push(Effect::Clamped("0 or more"));
                Some(0.0)
            }
            // Math.max(0, -0) is 0.
            Some(bleed) => Some(if bleed == 0.0 { 0.0 } else { bleed }),
            None => {
                issues.field("bleedMm").ignored();
                None
            }
        });
    let safe_area = value.get("safeArea").and_then(|area| {
        let bounds = area.as_object().and_then(|area| {
            let number = |key: &str| area.get(key).and_then(Json::as_finite);
            let bounds = Bounds {
                x: number("x")?,
                y: number("y")?,
                width: number("width")?,
                height: number("height")?,
            };
            (bounds.width > 0.0 && bounds.height > 0.0).then_some(bounds)
        });
        if bounds.is_none() {
            issues.field("safeArea").ignored();
        }
        bounds
    });
    let mut boolean = |key: &str| {
        value.get(key).and_then(|flag| {
            let flag = flag.as_bool();
            if flag.is_none() {
                issues.field(key).ignored();
            }
            flag
        })
    };
    let show_cut_line = boolean("showCutLine");
    let registration_marks = boolean("registrationMarks");
    // An empty string is no colour (`paperColor ? ...`).
    let paper_color = value.get("paperColor").and_then(|paper| {
        let paper = colour(paper).filter(|paper| !paper.is_empty());
        if paper.is_none() {
            issues.field("paperColor").ignored();
        }
        paper
    });
    let layout = MediaLayout {
        bleed_mm,
        safe_area,
        show_cut_line,
        registration_marks,
        paper_color,
    };
    (layout != MediaLayout::default()).then_some(layout)
}

/// `fontResources` (`editor-metadata.ts:380-399`).
fn fonts(items: &[Json], issues: &mut Issues<'_>) -> Vec<FontResource> {
    items
        .iter()
        .enumerate()
        .filter_map(|(index, font)| {
            let parsed = font.as_object().and_then(|font| {
                let text = |key: &str| font.get(key).and_then(Json::as_str).map(str::to_owned);
                Some(FontResource {
                    id: text("id")?,
                    name: text("name")?,
                    mime_type: text("mimeType")?,
                    sha256: text("sha256")?,
                    data: text("data")?,
                    origin: None,
                    family: text("family")?,
                    weight: font.get("weight").and_then(Json::as_finite)?,
                    style: pick(font.get("style")?, FONT_STYLES)?,
                })
            });
            let Some(mut parsed) = parsed else {
                issues.index(index).ignored();
                return None;
            };
            if let Some(origin) = font.as_object().and_then(|font| font.get("origin")) {
                parsed.origin = resource_origin(origin);
                if parsed.origin.is_none() {
                    issues.index(index).field("origin").ignored();
                }
            }
            Some(parsed)
        })
        .collect()
}

/// `resourceOrigin` (`core/resources.ts:41-45`): a key of 1 to 2048 UTF-16
/// code units and a source matching `^[a-z][a-z0-9-]*$`.
fn resource_origin(value: &Json) -> Option<ResourceOrigin> {
    let value = value.as_object()?;
    let key = value.get("key")?.as_str()?;
    let source = value.get("source")?.as_str()?;
    let mut letters = source.bytes();
    let valid_source = letters.next().is_some_and(|b| b.is_ascii_lowercase())
        && letters.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    (!key.is_empty() && js::length(key) <= 2048 && valid_source).then(|| ResourceOrigin {
        key: key.to_owned(),
        source: source.to_owned(),
    })
}

/// `ditherSetting` (`core/document-settings.ts:52-64`).
pub(crate) fn dither_setting(value: &Json) -> Option<Dither> {
    let value = value.as_object()?;
    let algorithm = DitherAlgorithm::named(value.get("algorithm")?.as_str()?)?;
    let threshold = value
        .get("threshold")?
        .as_f64()
        .filter(|threshold| js::is_integer(*threshold) && (0.0..=255.0).contains(threshold))?;
    // A whole number from 0 to 255.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let threshold = threshold as u8;
    Some(Dither {
        algorithm,
        threshold,
    })
}

/// `x` clamped to `low..=high`, reporting a change.
fn clamp(value: f64, low: f64, high: f64, range: &'static str, issues: &mut Issues<'_>) -> f64 {
    let clamped = value.max(low).min(high);
    if clamped != value {
        issues.push(Effect::Clamped(range));
    }
    clamped
}

/// `gradientSetting` (`core/document-settings.ts:66-82`).
fn gradient(value: &Json, issues: &mut Issues<'_>) -> Option<FillGradient> {
    let parsed = value.as_object().and_then(|object| {
        let kind = pick(
            object.get("type")?,
            &[
                ("linear", GradientKind::Linear),
                ("radial", GradientKind::Radial),
            ],
        )?;
        let stops = object.get("stops")?.as_array()?;
        Some((object, kind, stops))
    });
    let Some((object, kind, stops)) = parsed else {
        issues.ignored();
        return None;
    };
    let mut kept = Vec::new();
    for (index, stop) in stops.iter().enumerate() {
        let mut issues = issues.field("stops");
        let mut issues = issues.index(index);
        let parsed = stop.as_object().and_then(|stop| {
            Some((
                stop,
                stop.get("offset")?.as_finite()?,
                stop.get("color")?.as_str()?,
            ))
        });
        let Some((stop, offset, color)) = parsed else {
            issues.ignored();
            continue;
        };
        let offset = clamp(offset, 0.0, 1.0, "0 to 1", &mut issues.field("offset"));
        let opacity = stop
            .get("opacity")
            .and_then(|opacity| match opacity.as_finite() {
                Some(opacity) => Some(clamp(
                    opacity,
                    0.0,
                    1.0,
                    "0 to 1",
                    &mut issues.field("opacity"),
                )),
                None => {
                    issues.field("opacity").ignored();
                    None
                }
            });
        kept.push(GradientStop {
            offset,
            color: color.to_owned(),
            opacity,
        });
    }
    if kept.len() < 2 {
        issues.push(Effect::TooFewStops);
        return None;
    }
    let angle = match object.get("angle") {
        None => 0.0,
        Some(angle) => angle.as_finite().unwrap_or_else(|| {
            issues.field("angle").ignored();
            0.0
        }),
    };
    Some(FillGradient {
        kind,
        angle,
        stops: kept,
    })
}

/// `patternSetting` (`core/document-settings.ts:83-98`).
fn pattern(value: &Json, issues: &mut Issues<'_>) -> Option<FillPattern> {
    let parsed = value.as_object().and_then(|object| {
        Some((
            pick(
                object.get("type")?,
                &[
                    ("dots", PatternKind::Dots),
                    ("diagonal", PatternKind::Diagonal),
                    ("grid", PatternKind::Grid),
                ],
            )?,
            object.get("foreground")?.as_str()?,
            object.get("background")?.as_str()?,
            object.get("scale")?.as_finite()?,
        ))
    });
    let Some((kind, foreground, background, scale)) = parsed else {
        issues.ignored();
        return None;
    };
    Some(FillPattern {
        kind,
        foreground: foreground.to_owned(),
        background: background.to_owned(),
        scale: clamp(scale, 0.5, 20.0, "0.5 to 20", &mut issues.field("scale")),
    })
}

/// `paintSetting` (`editor-metadata.ts:105-120`).
fn paint(value: &Json, issues: &mut Issues<'_>) -> Option<ShapePaint> {
    let Some(value) = value.as_object() else {
        issues.ignored();
        return None;
    };
    let paint = ShapePaint {
        fill_color: accepted(value, "fillColor", |item| colour(item).is_some(), issues)
            .and_then(colour),
        stroke_color: accepted(value, "strokeColor", |item| colour(item).is_some(), issues)
            .and_then(colour),
        stroke_dash: accepted(
            value,
            "strokeDash",
            |item| pick(item, STROKE_DASHES).is_some(),
            issues,
        )
        .and_then(|item| pick(item, STROKE_DASHES)),
        stroke_cap: accepted(
            value,
            "strokeCap",
            |item| pick(item, STROKE_CAPS).is_some(),
            issues,
        )
        .and_then(|item| pick(item, STROKE_CAPS)),
        stroke_join: accepted(
            value,
            "strokeJoin",
            |item| pick(item, STROKE_JOINS).is_some(),
            issues,
        )
        .and_then(|item| pick(item, STROKE_JOINS)),
        corner_radius: accepted(
            value,
            "cornerRadius",
            |item| item.as_finite().is_some_and(|radius| radius >= 0.0),
            issues,
        )
        .and_then(Json::as_finite),
    };
    (paint != ShapePaint::default()).then_some(paint)
}

/// `textRuns` (`editor-metadata.ts:441-459`): every run or none.
fn runs(value: &Json, issues: &mut Issues<'_>) -> Option<Vec<TextRun>> {
    let Some(items) = value.as_array() else {
        issues.ignored();
        return None;
    };
    if items.is_empty() {
        return None;
    }
    let mut runs = Vec::new();
    // Field issues count only when every run is valid.
    let mut found = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let Some((item, text)) = item
            .as_object()
            .and_then(|item| Some((item, item.get("text")?.as_str()?)))
        else {
            issues.index(index).push(Effect::IgnoredThen(
                "all the element's saved runs are ignored and the file's own runs are read",
            ));
            return None;
        };
        let mut run_issues = Issues {
            list: &mut found,
            element: issues.element.clone(),
            resource: None,
            path: format!("{}[{index}]", issues.path),
            scope: issues.scope,
        };
        let issues = &mut run_issues;
        runs.push(TextRun {
            text: text.to_owned(),
            font_family: accepted(item, "fontFamily", is_string, issues).and_then(owned),
            font_weight: accepted(item, "fontWeight", is_finite, issues).and_then(Json::as_finite),
            font_resource_id: accepted(item, "fontResourceId", is_string, issues).and_then(owned),
            font_size: accepted(
                item,
                "fontSize",
                |value| value.as_finite().is_some_and(|size| size > 0.0),
                issues,
            )
            .and_then(Json::as_finite),
            color: accepted(item, "color", is_string, issues).and_then(owned),
            font_style: accepted(
                item,
                "fontStyle",
                |value| pick(value, FONT_STYLES).is_some(),
                issues,
            )
            .and_then(|value| pick(value, FONT_STYLES)),
            underline: accepted(item, "underline", is_bool, issues).and_then(Json::as_bool),
            letter_spacing: accepted(item, "letterSpacing", is_finite, issues)
                .and_then(Json::as_finite),
        });
    }
    issues.list.append(&mut found);
    Some(runs)
}

/// `editorConstraints` (`editor-metadata.ts:469-480`): entries that are not
/// valid constraints are skipped.
fn constraints(value: &Json, issues: &mut Issues<'_>) -> Option<Vec<Constraint>> {
    let Some(items) = value.as_array() else {
        issues.ignored();
        return None;
    };
    let mut list = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let parsed = item.as_object().and_then(|item| {
            let kind = pick(
                item.get("kind")?,
                &[
                    ("inside-media", ConstraintKind::InsideMedia),
                    ("aspect", ConstraintKind::Aspect),
                    ("min-size", ConstraintKind::MinSize),
                    ("zone", ConstraintKind::Zone),
                ],
            )?;
            Some((item, kind))
        });
        let Some((item, kind)) = parsed else {
            issues.index(index).ignored();
            continue;
        };
        let value = match item.get("value") {
            None => None,
            Some(Json::Number(number)) => Some(ConstraintValue::Number(*number)),
            Some(Json::String(text)) => Some(ConstraintValue::String(text.clone())),
            Some(_) => {
                issues.index(index).field("value").ignored();
                None
            }
        };
        list.push(Constraint { kind, value });
    }
    Some(list)
}

/// `elementMetadata` (`editor-metadata.ts:400-439`).
fn elements(entries: &Object, issues: &mut Issues<'_>) -> BTreeMap<String, ElementState> {
    let mut result = BTreeMap::new();
    for (id, item) in entries.iter() {
        let mut issues = issues.key(id);
        issues.element = Some(id.to_owned());
        let Some(item) = item.as_object() else {
            issues.ignored();
            continue;
        };
        result.insert(id.to_owned(), element(id, item, &mut issues));
    }
    result
}

/// One entry of `elements`.
fn element(id: &str, item: &Object, issues: &mut Issues<'_>) -> ElementState {
    let positive = |value: &Json| value.as_finite().is_some_and(|number| number > 0.0);
    ElementState {
        name: accepted(item, "name", is_string, issues)
            .and_then(owned)
            .unwrap_or_else(|| id.to_owned()),
        visible: accepted(item, "visible", is_bool, issues).and_then(Json::as_bool),
        locked: accepted(item, "locked", is_bool, issues).and_then(Json::as_bool),
        font_family: accepted(item, "fontFamily", is_string, issues).and_then(owned),
        font_weight: accepted(item, "fontWeight", is_finite, issues).and_then(Json::as_finite),
        letter_spacing: accepted(item, "letterSpacing", is_finite, issues)
            .and_then(Json::as_finite),
        line_height: accepted(item, "lineHeight", positive, issues).and_then(Json::as_finite),
        text_path_id: accepted(item, "textPathId", is_string, issues).and_then(owned),
        text_path_offset: accepted(item, "textPathOffset", is_finite, issues)
            .and_then(Json::as_finite)
            .map(|offset| {
                clamp(
                    offset,
                    0.0,
                    100.0,
                    "0 to 100",
                    &mut issues.field("textPathOffset"),
                )
            }),
        runs: item
            .get("runs")
            .and_then(|value| runs(value, &mut issues.field("runs"))),
        // ['contain', 'cover', 'stretch'].includes(String(item.fit)), then String(item.fit).
        fit: accepted(item, "fit", |value| image_fit(value).is_some(), issues).and_then(image_fit),
        // Only true counts; false is valid and means the same as absent.
        fit_to_box: accepted(item, "fitToBox", is_bool, issues) == Some(&Json::Bool(true)),
        dither: accepted(
            item,
            "dither",
            |value| dither_setting(value).is_some(),
            issues,
        )
        .and_then(dither_setting),
        invert: accepted(item, "invert", is_bool, issues).and_then(Json::as_bool),
        fill_gradient: item
            .get("fillGradient")
            .and_then(|value| gradient(value, &mut issues.field("fillGradient"))),
        fill_pattern: item
            .get("fillPattern")
            .and_then(|value| pattern(value, &mut issues.field("fillPattern"))),
        paint: item
            .get("paint")
            .and_then(|value| paint(value, &mut issues.field("paint"))),
        opacity: accepted(item, "opacity", is_finite, issues)
            .and_then(Json::as_finite)
            .map(|opacity| clamp(opacity, 0.0, 1.0, "0 to 1", &mut issues.field("opacity"))),
        constraints: item
            .get("constraints")
            .and_then(|value| constraints(value, &mut issues.field("constraints"))),
        fallback: item
            .get("fallback")
            .and_then(|value| fallback(value, &mut issues.field("fallback"))),
    }
}

/// An image fit, as the editor reads it: `String(value)` among the fits.
fn image_fit(value: &Json) -> Option<ImageFit> {
    match js::string(value).as_str() {
        "contain" => Some(ImageFit::Contain),
        "cover" => Some(ImageFit::Cover),
        "stretch" => Some(ImageFit::Stretch),
        _ => None,
    }
}

/// What follows when a fallback is ignored.
const FALLBACK_IGNORED: &str = "the element stays the SVG drawing the file prints";

/// `fallbackElement` (`editor-metadata.ts:460-468`), checked field by field
/// against the editor's `ShapeElement` and `PathElement`.
fn fallback(value: &Json, issues: &mut Issues<'_>) -> Option<Fallback> {
    const KINDS: [&str; 7] = [
        "polygon",
        "star",
        "path",
        "rectangle",
        "ellipse",
        "triangle",
        "line",
    ];
    let Some(object) = value.as_object() else {
        issues
            .scoped(Scope::Fallback)
            .push(Effect::IgnoredThen(FALLBACK_IGNORED));
        return None;
    };
    // The editor's own check, with `String(type)`.
    let editor_accepts = object
        .get("type")
        .is_some_and(|kind| KINDS.contains(&js::string(kind).as_str()))
        && object.get("id").and_then(Json::as_str).is_some()
        && object.get("name").and_then(Json::as_str).is_some()
        && object.get("transform").and_then(Json::as_object).is_some();
    if !editor_accepts {
        issues
            .scoped(Scope::Fallback)
            .push(Effect::IgnoredThen(FALLBACK_IGNORED));
        return None;
    }
    // From here on, what only the port refuses.
    let mut strict = issues.scoped(Scope::FallbackField);
    let issues = &mut strict;
    let Some(kind) = object
        .get("type")
        .and_then(Json::as_str)
        .filter(|kind| KINDS.contains(kind))
    else {
        issues.push(Effect::IgnoredThen(FALLBACK_IGNORED));
        return None;
    };
    // The fields every drawn shape needs.
    let stroke_width = object.get("strokeWidth").and_then(Json::as_finite);
    let filled = object.get("filled").and_then(Json::as_bool);
    let commands = if kind == "path" {
        object.get("commands").and_then(path_commands)
    } else {
        Some(Vec::new())
    };
    let (Some(stroke_width), Some(filled), Some(commands)) = (stroke_width, filled, commands)
    else {
        issues.push(Effect::IgnoredThen(FALLBACK_IGNORED));
        return None;
    };

    let number = |key: &str, issues: &mut Issues<'_>| {
        accepted(object, key, is_finite, issues).and_then(Json::as_finite)
    };
    let text = |key: &str, issues: &mut Issues<'_>| {
        accepted(object, key, is_string, issues).and_then(owned)
    };
    let opacity = number("opacity", issues);
    let group_id = text("groupId", issues);
    let fill_color = text("fillColor", issues);
    let stroke_color = text("strokeColor", issues);
    let stroke_dash = accepted(
        object,
        "strokeDash",
        |value| pick(value, STROKE_DASHES).is_some(),
        issues,
    )
    .and_then(|value| pick(value, STROKE_DASHES));
    let stroke_cap = accepted(
        object,
        "strokeCap",
        |value| pick(value, STROKE_CAPS).is_some(),
        issues,
    )
    .and_then(|value| pick(value, STROKE_CAPS));
    let stroke_join = accepted(
        object,
        "strokeJoin",
        |value| pick(value, STROKE_JOINS).is_some(),
        issues,
    )
    .and_then(|value| pick(value, STROKE_JOINS));
    let kind = if kind == "path" {
        ElementKind::Path(PathElement {
            commands,
            stroke_width,
            filled,
            fill_color,
            stroke_color,
            stroke_dash,
            stroke_cap,
            stroke_join,
            fill_rule: accepted(
                object,
                "fillRule",
                |value| fill_rule(value).is_some(),
                issues,
            )
            .and_then(fill_rule),
            source_text: text("sourceText", issues),
            source_font_resource_id: text("sourceFontResourceId", issues),
            fill_gradient: None,
            fill_pattern: None,
            generator: None,
        })
    } else {
        let shape = Shape {
            stroke_width,
            filled,
            fill_color,
            stroke_color,
            stroke_dash,
            stroke_cap,
            stroke_join,
            corner_radius: number("cornerRadius", issues),
            sides: number("sides", issues),
            inner_radius: number("innerRadius", issues),
            rounded: number("rounded", issues),
            random_amount: number("randomAmount", issues),
            random_seed: number("randomSeed", issues),
            fill_gradient: None,
            fill_pattern: None,
        };
        match kind {
            "polygon" => ElementKind::Polygon(shape),
            "star" => ElementKind::Star(shape),
            "rectangle" => ElementKind::Rectangle(shape),
            "ellipse" => ElementKind::Ellipse(shape),
            "triangle" => ElementKind::Triangle(shape),
            _ => ElementKind::Line(shape),
        }
    };
    let fill_gradient = object
        .get("fillGradient")
        .and_then(|value| gradient(value, &mut issues.field("fillGradient")));
    let fill_pattern = object
        .get("fillPattern")
        .and_then(|value| pattern(value, &mut issues.field("fillPattern")));
    let constraints = object
        .get("constraints")
        .and_then(|value| constraints(value, &mut issues.field("constraints")));
    let generator = match &kind {
        ElementKind::Path(_) => object
            .get("generator")
            .and_then(|value| generator(value, &mut issues.field("generator"))),
        _ => None,
    };
    let kind = match kind {
        ElementKind::Path(mut path) => {
            path.fill_gradient = fill_gradient;
            path.fill_pattern = fill_pattern;
            path.generator = generator;
            ElementKind::Path(path)
        }
        ElementKind::Polygon(shape) => ElementKind::Polygon(Shape {
            fill_gradient,
            fill_pattern,
            ..shape
        }),
        ElementKind::Star(shape) => ElementKind::Star(Shape {
            fill_gradient,
            fill_pattern,
            ..shape
        }),
        ElementKind::Rectangle(shape) => ElementKind::Rectangle(Shape {
            fill_gradient,
            fill_pattern,
            ..shape
        }),
        ElementKind::Ellipse(shape) => ElementKind::Ellipse(Shape {
            fill_gradient,
            fill_pattern,
            ..shape
        }),
        ElementKind::Triangle(shape) => ElementKind::Triangle(Shape {
            fill_gradient,
            fill_pattern,
            ..shape
        }),
        ElementKind::Line(shape) => ElementKind::Line(Shape {
            fill_gradient,
            fill_pattern,
            ..shape
        }),
        other => other,
    };
    Some(Fallback {
        kind,
        opacity,
        group_id,
        constraints,
    })
}

/// A fill rule.
fn fill_rule(value: &Json) -> Option<FillRule> {
    pick(
        value,
        &[
            ("nonzero", FillRule::Nonzero),
            ("evenodd", FillRule::Evenodd),
        ],
    )
}

/// Path commands, each with the values its kind takes, all finite.
fn path_commands(value: &Json) -> Option<Vec<PathCommand>> {
    value
        .as_array()?
        .iter()
        .map(|command| {
            let command = command.as_object()?;
            let kind = pick(
                command.get("kind")?,
                &[
                    ("M", PathCommandKind::M),
                    ("L", PathCommandKind::L),
                    ("C", PathCommandKind::C),
                    ("Q", PathCommandKind::Q),
                    ("Z", PathCommandKind::Z),
                ],
            )?;
            let values: Vec<f64> = command
                .get("values")?
                .as_array()?
                .iter()
                .map(Json::as_finite)
                .collect::<Option<_>>()?;
            (values.len() == kind.arity()).then_some(PathCommand { kind, values })
        })
        .collect()
}

/// A path generator of the editor's `PathElement`.
fn generator(value: &Json, issues: &mut Issues<'_>) -> Option<Generator> {
    let parsed = value.as_object().and_then(|object| {
        let number = |key: &str| object.get(key).and_then(Json::as_finite);
        match object.get("kind")?.as_str()? {
            "spiral" => Some(Generator::Spiral {
                turns: number("turns")?,
                divergence: number("divergence")?,
                inner_radius: number("innerRadius")?,
                reverse: object.get("reverse")?.as_bool()?,
            }),
            "box3d" => Some(Generator::Box3d {
                perspective: pick(
                    object.get("perspective")?,
                    &[
                        ("one-point", Perspective::OnePoint),
                        ("two-point", Perspective::TwoPoint),
                    ],
                )?,
                vanishing_x: number("vanishingX")?,
                vanishing_y: number("vanishingY")?,
                depth: number("depth")?,
                second_vanishing_x: number("secondVanishingX")?,
                second_vanishing_y: number("secondVanishingY")?,
                face_fills: None,
            }),
            "dipPen" => Some(Generator::DipPen {
                width_mm: number("widthMm")?,
                thinning: number("thinning")?,
                angle: number("angle")?,
                mass: number("mass")?,
                fixation: number("fixation")?,
                pressure_sensitive: None,
                min_width: None,
                max_width: None,
            }),
            _ => None,
        }
        .map(|generator| (object, generator))
    });
    let Some((object, mut generator)) = parsed else {
        issues.ignored();
        return None;
    };
    match &mut generator {
        Generator::Box3d { face_fills, .. } => {
            *face_fills = accepted(
                object,
                "faceFills",
                |value| {
                    value
                        .as_array()
                        .is_some_and(|fills| fills.iter().all(|fill| fill.as_str().is_some()))
                },
                issues,
            )
            .and_then(|value| {
                value.as_array().map(|fills| {
                    fills
                        .iter()
                        .filter_map(|fill| fill.as_str().map(str::to_owned))
                        .collect()
                })
            });
        }
        Generator::DipPen {
            pressure_sensitive,
            min_width,
            max_width,
            ..
        } => {
            *pressure_sensitive =
                accepted(object, "pressureSensitive", is_bool, issues).and_then(Json::as_bool);
            *min_width = accepted(object, "minWidth", is_finite, issues).and_then(Json::as_finite);
            *max_width = accepted(object, "maxWidth", is_finite, issues).and_then(Json::as_finite);
        }
        Generator::Spiral { .. } => {}
    }
    Some(generator)
}
