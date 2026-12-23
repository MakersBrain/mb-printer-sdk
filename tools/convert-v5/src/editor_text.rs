// SPDX-License-Identifier: AGPL-3.0-or-later
//! Text runs as the editor reads them back: `textWithRuns`
//! (mb-studio `packages/studio-editor/src/engine/sdk-document.ts:403-413`)
//! with what it uses, `sdkRuns` (`:171-188`), `editorRuns` (`:190-208`),
//! `normalizeRuns` (`core/text/text-runs.ts:96-142`) and the font matching
//! of `textFontId` and `runFontId` (`core/document-settings.ts:18-50`).
//!
//! The saved runs of the editor state win while they still print as the
//! file's runs, compared as `JSON.stringify` compares them: the same keys in
//! the same order with the same values. Otherwise another program changed
//! them, and the file's runs are read.

use crate::editor_view::{FontResource, FontStyle, TextElement, TextRun};
use crate::js::{from_mm, from_sdk_colour, mm, sdk_colour};
use crate::json::{Json, Object};

/// The text element with its runs, as `textWithRuns` reads them.
pub(crate) fn with_runs(
    mut element: TextElement,
    saved: Option<&[TextRun]>,
    raw: Option<&Json>,
    fonts: &[FontResource],
) -> TextElement {
    let same = saved.is_some_and(|saved| {
        let printed = sdk_runs(fonts, &element, saved);
        // JSON.stringify(undefined) === JSON.stringify(undefined).
        match (printed, raw) {
            (None, None) => true,
            (Some(printed), Some(raw)) => stringify_equal(&Json::Array(printed), raw),
            _ => false,
        }
    });
    let runs = if same {
        saved.map(<[TextRun]>::to_vec)
    } else {
        editor_runs(raw, fonts)
    };
    element.runs = runs.and_then(|runs| normalize(&element, &runs));
    element
}

/// Whether two values have the same `JSON.stringify`: objects with the same
/// keys in the same order, equal numbers (minus zero is zero), equal strings.
fn stringify_equal(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Null, Json::Null) => true,
        (Json::Bool(a), Json::Bool(b)) => a == b,
        (Json::Number(a), Json::Number(b)) => {
            // A number that is not finite is written as null.
            if a.is_finite() && b.is_finite() {
                a == b
            } else {
                !a.is_finite() && !b.is_finite()
            }
        }
        (Json::Number(a), Json::Null) | (Json::Null, Json::Number(a)) => !a.is_finite(),
        (Json::String(a), Json::String(b)) => a == b,
        (Json::Array(a), Json::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| stringify_equal(a, b))
        }
        (Json::Object(a), Json::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b.iter())
                    .all(|((ka, va), (kb, vb))| ka == kb && stringify_equal(va, vb))
        }
        _ => false,
    }
}

/// The face the editor prints a text element in: `textFontId`.
fn text_font_id(
    fonts: &[FontResource],
    family: &str,
    weight: f64,
    resource: Option<&str>,
    style: Option<FontStyle>,
) -> Option<String> {
    if let Some(resource) = resource {
        return Some(resource.to_owned());
    }
    let style = style.unwrap_or(FontStyle::Normal);
    fonts
        .iter()
        .find(|font| font.family == family && font.weight == weight && font.style == style)
        .or_else(|| {
            fonts
                .iter()
                .find(|font| font.family == family && font.weight == weight)
        })
        .map(|font| font.id.clone())
}

/// The element's own face: the font resource the editor prints the element
/// in (`textFontId`), `None` for the SDK's built-in face.
pub(crate) fn own_font(fonts: &[FontResource], element: &TextElement) -> Option<String> {
    text_font_id(
        fonts,
        &element.font_family,
        element.font_weight,
        element.font_resource_id.as_deref(),
        element.font_style,
    )
}

/// The face a run prints in: `runFontId`, `None` for the SDK's built-in face.
pub(crate) fn run_font_id(
    fonts: &[FontResource],
    element: &TextElement,
    run: &TextRun,
) -> Option<String> {
    match &run.font_family {
        None => {
            let style = run
                .font_style
                .or(element.font_style)
                .unwrap_or(FontStyle::Normal);
            let own = own_font(fonts, element);
            let own_style = own
                .as_ref()
                .and_then(|own| fonts.iter().find(|font| font.id == *own))
                .map(|font| font.style)
                .or(element.font_style)
                .unwrap_or(FontStyle::Normal);
            if style == own_style {
                return own;
            }
            fonts
                .iter()
                .find(|font| {
                    font.family == element.font_family
                        && font.weight == element.font_weight
                        && font.style == style
                })
                .map(|font| font.id.clone())
                .or(own)
        }
        Some(family) => text_font_id(
            fonts,
            family,
            run.font_weight.unwrap_or(400.0),
            run.font_resource_id.as_deref(),
            run.font_style.or(element.font_style),
        ),
    }
}

fn style_name(style: FontStyle) -> &'static str {
    match style {
        FontStyle::Normal => "normal",
        FontStyle::Italic => "italic",
    }
}

/// `sdkRuns`: the runs as the editor writes them to the file, `None` when
/// they normalise to nothing.
fn sdk_runs(fonts: &[FontResource], element: &TextElement, saved: &[TextRun]) -> Option<Vec<Json>> {
    let runs = normalize(element, saved)?;
    let own = own_font(fonts, element);
    Some(
        runs.iter()
            .map(|run| {
                let mut object = Object::default();
                object.insert("text".to_owned(), Json::String(run.text.clone()));
                let face = run_font_id(fonts, element, run);
                if face != own {
                    object.insert(
                        "fontResource".to_owned(),
                        face.map_or(Json::Null, Json::String),
                    );
                }
                if let Some(size) = run.font_size {
                    object.insert("fontSize".to_owned(), Json::Number(mm(size)));
                }
                if let Some(colour) = run.color.as_deref().and_then(sdk_colour) {
                    object.insert("color".to_owned(), Json::String(colour));
                }
                if let Some(style) = run.font_style {
                    object.insert(
                        "fontStyle".to_owned(),
                        Json::String(style_name(style).to_owned()),
                    );
                }
                if let Some(underline) = run.underline {
                    object.insert("underline".to_owned(), Json::Bool(underline));
                }
                if let Some(spacing) = run.letter_spacing {
                    object.insert("letterSpacing".to_owned(), Json::Number(mm(spacing)));
                }
                Json::Object(object)
            })
            .collect(),
    )
}

/// `editorRuns`: the file's runs, faces from the label's fonts.
fn editor_runs(raw: Option<&Json>, fonts: &[FontResource]) -> Option<Vec<TextRun>> {
    let items = raw?.as_array()?;
    if items.is_empty() {
        return None;
    }
    Some(
        items
            .iter()
            .map(|item| {
                let item = item.as_object();
                let get = |key: &str| item.and_then(|item| item.get(key));
                let resource = get("fontResource");
                let font = resource
                    .and_then(Json::as_str)
                    .and_then(|id| fonts.iter().find(|font| font.id == id));
                let mut run = TextRun {
                    // String(raw.text ?? ''): v5 runs always have a string text.
                    text: get("text")
                        .and_then(Json::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    ..TextRun::default()
                };
                if let Some(font) = font {
                    run.font_family = Some(font.family.clone());
                    run.font_weight = Some(font.weight);
                    run.font_resource_id = Some(font.id.clone());
                }
                if resource == Some(&Json::Null) {
                    run.font_family = Some("sans-serif".to_owned());
                    run.font_weight = Some(400.0);
                }
                run.font_size = get("fontSize").and_then(Json::as_finite).map(from_mm);
                run.color = from_sdk_colour(get("color").and_then(Json::as_str));
                run.font_style = match get("fontStyle").and_then(Json::as_str) {
                    Some("italic") => Some(FontStyle::Italic),
                    Some("normal") => Some(FontStyle::Normal),
                    _ => None,
                };
                run.underline = get("underline").and_then(Json::as_bool);
                run.letter_spacing = get("letterSpacing").and_then(Json::as_finite).map(from_mm);
                run
            })
            .collect(),
    )
}

/// `normalizeRuns`: runs that join to the text, none empty, each setting
/// only what differs from the element, neighbours of one style merged;
/// `None` when the runs no longer join to the text or none sets anything.
fn normalize(element: &TextElement, runs: &[TextRun]) -> Option<Vec<TextRun>> {
    if runs.is_empty() {
        return None;
    }
    let joined: String = runs.iter().map(|run| run.text.as_str()).collect();
    if joined != element.text {
        return None;
    }
    let mut merged: Vec<TextRun> = Vec::new();
    for run in runs {
        if run.text.is_empty() {
            continue;
        }
        let style = own_style(run, element);
        match merged.last_mut() {
            Some(last) if same_style(last, &style) => last.text.push_str(&run.text),
            _ => merged.push(TextRun {
                text: run.text.clone(),
                ..style
            }),
        }
    }
    merged
        .iter()
        .any(|run| {
            *run != TextRun {
                text: run.text.clone(),
                ..TextRun::default()
            }
        })
        .then_some(merged)
}

/// `ownStyle`: only what the run sets differently from the element.
fn own_style(run: &TextRun, element: &TextElement) -> TextRun {
    let mut style = TextRun::default();
    if let Some(family) = &run.font_family {
        let same_face = *family == element.font_family
            && run.font_weight.unwrap_or(400.0) == element.font_weight
            && run.font_resource_id == element.font_resource_id;
        if !same_face {
            style.font_family = Some(family.clone());
            style.font_weight = Some(run.font_weight.unwrap_or(400.0));
            style.font_resource_id = run.font_resource_id.clone();
        }
    }
    if let Some(size) = run.font_size
        && size != element.font_size
    {
        style.font_size = Some(size);
    }
    if let Some(colour) = &run.color
        && Some(colour) != element.color.as_ref()
    {
        style.color = Some(colour.clone());
    }
    if let Some(font_style) = run.font_style
        && font_style != element.font_style.unwrap_or(FontStyle::Normal)
    {
        style.font_style = Some(font_style);
    }
    if let Some(underline) = run.underline
        && underline != element.underline.unwrap_or(false)
    {
        style.underline = Some(underline);
    }
    if let Some(spacing) = run.letter_spacing
        && spacing != element.letter_spacing.unwrap_or(0.0)
    {
        style.letter_spacing = Some(spacing);
    }
    style
}

/// `styleKey(a) === styleKey(b)`: the same character settings.
fn same_style(a: &TextRun, b: &TextRun) -> bool {
    a.font_family == b.font_family
        && a.font_weight == b.font_weight
        && a.font_resource_id == b.font_resource_id
        && a.font_size == b.font_size
        && a.color == b.color
        && a.font_style == b.font_style
        && a.underline == b.underline
        && a.letter_spacing == b.letter_spacing
}
