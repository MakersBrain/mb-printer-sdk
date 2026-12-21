// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rules 1 to 9 and 11 of `schema/studio-v6.md`: what JSON Schema cannot
//! express. They run on a document that already matches the schema, and
//! keep at most [`MAX_ERRORS`] errors, so a document with a million broken
//! references costs time in proportion to its size but no more memory.

use std::collections::{BTreeMap, BTreeSet};

use base64::Engine as _;
use sha2::{Digest, Sha256};

use super::error::{ErrorCode, ModelError};
use super::expression::check_template;
use super::generated::{
    Bounds, ColorRef, Constraints, ContinuousLengthMode, Element, FontSource, OutputProfileMedia,
    Paint, PathGenerator, Sheet, Stroke,
};
use super::validate::{Container, MAX_ERRORS};
use super::{Page, StudioDocument};

/// The errors found so far; those after the first [`MAX_ERRORS`] are dropped.
#[derive(Default)]
struct Errors(Vec<ModelError>);

impl Errors {
    fn push(&mut self, error: ModelError) {
        if self.0.len() < MAX_ERRORS {
            self.0.push(error);
        }
    }
}

pub(crate) fn check(document: &StudioDocument, container: Container) -> Vec<ModelError> {
    let mut errors = Errors::default();
    unique_ids(document, &mut errors);
    references(document, &mut errors);
    groups(document, &mut errors);
    zone_clones(document, &mut errors);
    stories(document, &mut errors);
    lengths_and_gradients(document, &mut errors);
    resources(document, container, &mut errors);
    data(document, &mut errors);
    spots(document, &mut errors);
    geometry_and_outputs(document, &mut errors);
    errors.0
}

/// The id and constraints every element has.
fn common(element: &Element) -> (&str, Option<&Constraints>) {
    match element {
        Element::Text {
            id, constraints, ..
        }
        | Element::Image {
            id, constraints, ..
        }
        | Element::Svg {
            id, constraints, ..
        }
        | Element::Line {
            id, constraints, ..
        }
        | Element::Rectangle {
            id, constraints, ..
        }
        | Element::Ellipse {
            id, constraints, ..
        }
        | Element::Triangle {
            id, constraints, ..
        }
        | Element::Polygon {
            id, constraints, ..
        }
        | Element::Star {
            id, constraints, ..
        }
        | Element::Path {
            id, constraints, ..
        }
        | Element::Barcode {
            id, constraints, ..
        }
        | Element::QrCode {
            id, constraints, ..
        }
        | Element::Group {
            id, constraints, ..
        } => (id.as_str(), constraints.as_ref()),
    }
}

/// The fill and stroke of an element that has them.
fn paints(element: &Element) -> (Option<&Paint>, Option<&Stroke>) {
    match element {
        Element::Rectangle { fill, stroke, .. }
        | Element::Ellipse { fill, stroke, .. }
        | Element::Triangle { fill, stroke, .. }
        | Element::Polygon { fill, stroke, .. }
        | Element::Star { fill, stroke, .. }
        | Element::Path { fill, stroke, .. } => (fill.as_ref(), stroke.as_ref()),
        Element::Line { stroke, .. } => (None, Some(stroke)),
        Element::Text { .. }
        | Element::Image { .. }
        | Element::Svg { .. }
        | Element::Barcode { .. }
        | Element::QrCode { .. }
        | Element::Group { .. } => (None, None),
    }
}

/// Records `id` at `field`, or an error when its kind already has it.
fn first_use<'a>(seen: &mut BTreeSet<&'a str>, id: &'a str, field: String, errors: &mut Errors) {
    if !seen.insert(id) {
        errors.push(ModelError::at(
            ErrorCode::DuplicateId,
            "An id is used twice within its kind.",
            field,
        ));
    }
}

/// Rule 1.
fn unique_ids(document: &StudioDocument, errors: &mut Errors) {
    let mut pages = BTreeSet::new();
    let mut elements = BTreeSet::new();
    let mut zones = BTreeSet::new();
    for (p, page) in document.pages.iter().enumerate() {
        first_use(&mut pages, &page.id, format!("/pages/{p}/id"), errors);
        for (z, zone) in page.zones.iter().enumerate() {
            first_use(
                &mut zones,
                &zone.id,
                format!("/pages/{p}/zones/{z}/id"),
                errors,
            );
        }
        for (e, element) in page.elements.iter().enumerate() {
            let field = format!("/pages/{p}/elements/{e}/id");
            first_use(&mut elements, common(element).0, field, errors);
        }
    }
    let mut stories = BTreeSet::new();
    for (s, story) in document.stories.iter().enumerate() {
        first_use(&mut stories, &story.id, format!("/stories/{s}/id"), errors);
    }
    let mut fonts = BTreeSet::new();
    for (f, font) in document.fonts.iter().enumerate() {
        first_use(&mut fonts, &font.id, format!("/fonts/{f}/id"), errors);
    }
    let mut swatches = BTreeSet::new();
    for (w, swatch) in document.swatches.iter().enumerate() {
        first_use(
            &mut swatches,
            &swatch.id,
            format!("/swatches/{w}/id"),
            errors,
        );
    }
    let mut outputs = BTreeSet::new();
    for (o, output) in document.outputs.iter().enumerate() {
        first_use(&mut outputs, &output.id, format!("/outputs/{o}/id"), errors);
    }
    let mut hashes = BTreeSet::new();
    for (r, resource) in document.resources.iter().enumerate() {
        let field = format!("/resources/{r}/sha256");
        first_use(&mut hashes, &resource.sha256, field, errors);
    }
}

/// The ids each kind of reference may name.
struct Targets<'a> {
    stories: BTreeSet<&'a str>,
    fonts: BTreeSet<&'a str>,
    swatches: BTreeSet<&'a str>,
    resources: BTreeSet<&'a str>,
    outputs: BTreeSet<&'a str>,
    pages: BTreeSet<&'a str>,
    text_frames: BTreeSet<&'a str>,
    /// The media type of each resource, by hash.
    media: BTreeMap<&'a str, &'a str>,
}

impl<'a> Targets<'a> {
    fn new(document: &'a StudioDocument) -> Self {
        Self {
            stories: document.stories.iter().map(|s| s.id.as_str()).collect(),
            fonts: document.fonts.iter().map(|f| f.id.as_str()).collect(),
            swatches: document.swatches.iter().map(|w| w.id.as_str()).collect(),
            resources: document
                .resources
                .iter()
                .map(|r| r.sha256.as_str())
                .collect(),
            outputs: document.outputs.iter().map(|o| o.id.as_str()).collect(),
            pages: document.pages.iter().map(|p| p.id.as_str()).collect(),
            text_frames: document
                .pages
                .iter()
                .flat_map(|page| &page.elements)
                .filter(|element| matches!(element, Element::Text { .. }))
                .map(|element| common(element).0)
                .collect(),
            media: document
                .resources
                .iter()
                .map(|r| (r.sha256.as_str(), r.media_type.as_str()))
                .collect(),
        }
    }
}

/// The elements of one page by id; the first of a repeated id wins.
fn elements_by_id(page: &Page) -> BTreeMap<&str, &Element> {
    let mut by_id = BTreeMap::new();
    for element in &page.elements {
        by_id.entry(common(element).0).or_insert(element);
    }
    by_id
}

/// An error at `field` when the resource `hash` exists and its media type
/// does not fit its use.
fn media_fits(
    targets: &Targets<'_>,
    hash: &str,
    fits: impl Fn(&str) -> bool,
    field: String,
    errors: &mut Errors,
) {
    if let Some(media) = targets.media.get(hash)
        && !fits(media)
    {
        errors.push(ModelError::at(
            ErrorCode::ResourceMedia,
            "A resource's media type does not fit its use.",
            field,
        ));
    }
}

/// An error at `field` unless `set` holds `id`.
fn resolve(set: &BTreeSet<&str>, id: &str, field: String, errors: &mut Errors) {
    if !set.contains(id) {
        errors.push(unresolved(field));
    }
}

fn unresolved(field: String) -> ModelError {
    ModelError::at(
        ErrorCode::Reference,
        "A reference names nothing of the kind it must name.",
        field,
    )
}

/// Rule 2, except zone clones (see [`zone_clones`]).
fn references(document: &StudioDocument, errors: &mut Errors) {
    let targets = Targets::new(document);
    for (p, page) in document.pages.iter().enumerate() {
        let on_page = elements_by_id(page);
        let zones: BTreeSet<&str> = page.zones.iter().map(|z| z.id.as_str()).collect();
        for (e, element) in page.elements.iter().enumerate() {
            let at = format!("/pages/{p}/elements/{e}");
            if let Some(zone) = common(element).1.and_then(|c| c.zone.as_ref()) {
                resolve(&zones, zone, format!("{at}/constraints/zone"), errors);
            }
            match element {
                Element::Text { story, path, .. } => {
                    resolve(&targets.stories, story, format!("{at}/story"), errors);
                    if let Some(path) = path
                        && !matches!(
                            on_page.get(path.element.as_str()),
                            Some(Element::Path { .. })
                        )
                    {
                        errors.push(unresolved(format!("{at}/path/element")));
                    }
                }
                Element::Image { resource, .. } => {
                    let field = format!("{at}/resource");
                    resolve(&targets.resources, resource, field.clone(), errors);
                    let image = |media: &str| matches!(media, "image/png" | "image/jpeg");
                    media_fits(&targets, resource, image, field, errors);
                }
                Element::Svg { resource, .. } => {
                    let field = format!("{at}/resource");
                    resolve(&targets.resources, resource, field.clone(), errors);
                    let svg = |media: &str| media == "image/svg+xml";
                    media_fits(&targets, resource, svg, field, errors);
                }
                Element::Path {
                    outlined_text: Some(outlined),
                    ..
                } => {
                    if let Some(font) = &outlined.font {
                        resolve(
                            &targets.fonts,
                            font,
                            format!("{at}/outlinedText/font"),
                            errors,
                        );
                    }
                }
                Element::Group { children, .. } => {
                    for (c, child) in children.iter().enumerate() {
                        if !on_page.contains_key(child.as_str()) {
                            errors.push(unresolved(format!("{at}/children/{c}")));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    for (s, story) in document.stories.iter().enumerate() {
        let font = &story.defaults.font;
        resolve(
            &targets.fonts,
            font,
            format!("/stories/{s}/defaults/font"),
            errors,
        );
        for (r, run) in story.runs.iter().enumerate() {
            if let Some(font) = &run.font {
                resolve(
                    &targets.fonts,
                    font,
                    format!("/stories/{s}/runs/{r}/font"),
                    errors,
                );
            }
        }
        for (f, frame) in story.frames.iter().enumerate() {
            resolve(
                &targets.text_frames,
                frame,
                format!("/stories/{s}/frames/{f}"),
                errors,
            );
        }
    }
    for (f, font) in document.fonts.iter().enumerate() {
        if let FontSource::Resource(resource) = &font.source {
            let field = format!("/fonts/{f}/source/resource");
            resolve(&targets.resources, resource, field.clone(), errors);
            media_fits(
                &targets,
                resource,
                |m| m.starts_with("font/"),
                field,
                errors,
            );
        }
    }
    if let Some(output) = &document.default_output {
        resolve(&targets.outputs, output, "/defaultOutput".into(), errors);
    }
    for (o, output) in document.outputs.iter().enumerate() {
        for (i, page) in output.pages.iter().enumerate() {
            resolve(
                &targets.pages,
                page,
                format!("/outputs/{o}/pages/{i}"),
                errors,
            );
        }
    }
    for_each_colour(document, &mut |colour, field| {
        if let ColorRef::SwatchRef { swatch } = colour
            && !targets.swatches.contains(swatch.as_str())
        {
            errors.push(unresolved(format!("{field}/swatch")));
        }
    });
}

/// Calls `visit` with every colour of the document and its pointer.
fn for_each_colour(document: &StudioDocument, visit: &mut dyn FnMut(&ColorRef, String)) {
    for_each_paint(document, &mut |paint, at| match paint {
        Paint::Solid { color } => visit(color, format!("{at}/color")),
        Paint::Linear { stops, .. } | Paint::Radial { stops, .. } => {
            for (i, stop) in stops.iter().enumerate() {
                visit(&stop.color, format!("{at}/stops/{i}/color"));
            }
        }
        Paint::Pattern {
            foreground,
            background,
            ..
        } => {
            visit(foreground, format!("{at}/foreground"));
            visit(background, format!("{at}/background"));
        }
    });
    for (p, page) in document.pages.iter().enumerate() {
        for (e, element) in page.elements.iter().enumerate() {
            let at = format!("/pages/{p}/elements/{e}");
            match element {
                Element::Barcode {
                    color: Some(color), ..
                }
                | Element::QrCode {
                    color: Some(color), ..
                } => visit(color, format!("{at}/color")),
                Element::Path {
                    generator: Some(PathGenerator::Box3d { face_fills, .. }),
                    ..
                } => {
                    for (i, fill) in face_fills.iter().enumerate() {
                        visit(fill, format!("{at}/generator/faceFills/{i}"));
                    }
                }
                _ => {}
            }
        }
    }
    for (s, story) in document.stories.iter().enumerate() {
        if let Some(color) = &story.defaults.color {
            visit(color, format!("/stories/{s}/defaults/color"));
        }
        for (r, run) in story.runs.iter().enumerate() {
            if let Some(color) = &run.color {
                visit(color, format!("/stories/{s}/runs/{r}/color"));
            }
        }
    }
}

/// Calls `visit` with every paint of the document and its pointer: page
/// backgrounds, fills and the paints of strokes.
fn for_each_paint(document: &StudioDocument, visit: &mut dyn FnMut(&Paint, String)) {
    for (p, page) in document.pages.iter().enumerate() {
        if let Some(background) = &page.background {
            visit(background, format!("/pages/{p}/background"));
        }
        for (e, element) in page.elements.iter().enumerate() {
            let at = format!("/pages/{p}/elements/{e}");
            let (fill, stroke) = paints(element);
            if let Some(fill) = fill {
                visit(fill, format!("{at}/fill"));
            }
            if let Some(stroke) = stroke {
                visit(&stroke.paint, format!("{at}/stroke/paint"));
            }
        }
    }
}

/// Rule 3: each element in at most one group, and no group inside itself.
fn groups(document: &StudioDocument, errors: &mut Errors) {
    for (p, page) in document.pages.iter().enumerate() {
        let index: BTreeMap<&str, usize> = page
            .elements
            .iter()
            .enumerate()
            .rev()
            .map(|(e, element)| (common(element).0, e))
            .collect();
        // The groups' children, as element indices on this page.
        let mut children: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
        let mut parent: BTreeMap<usize, usize> = BTreeMap::new();
        for (e, element) in page.elements.iter().enumerate() {
            let Element::Group { children: ids, .. } = element else {
                continue;
            };
            for (c, id) in ids.iter().enumerate() {
                let Some(&child) = index.get(id.as_str()) else {
                    continue;
                };
                if parent.insert(child, e).is_some() {
                    errors.push(ModelError::at(
                        ErrorCode::GroupShared,
                        "An element is a child of more than one group.",
                        format!("/pages/{p}/elements/{e}/children/{c}"),
                    ));
                }
                children.entry(e).or_default().push((c, child));
            }
        }
        // Depth-first search over groups; an edge back to a group on the
        // current path closes a cycle, reported at that child.
        let mut state: BTreeMap<usize, bool> = BTreeMap::new(); // false: on the path
        for &start in children.keys() {
            if state.contains_key(&start) {
                continue;
            }
            let mut stack = vec![(start, 0usize)];
            state.insert(start, false);
            while let Some((group, next)) = stack.pop() {
                let edges = children.get(&group).map_or(&[][..], Vec::as_slice);
                let Some(&(c, child)) = edges.get(next) else {
                    state.insert(group, true);
                    continue;
                };
                stack.push((group, next + 1));
                match state.get(&child) {
                    Some(false) => errors.push(ModelError::at(
                        ErrorCode::GroupCycle,
                        "Groups contain each other.",
                        format!("/pages/{p}/elements/{group}/children/{c}"),
                    )),
                    Some(true) => {}
                    None if children.contains_key(&child) => {
                        state.insert(child, false);
                        stack.push((child, 0));
                    }
                    None => {}
                }
            }
        }
    }
}

/// Rule 2 for `cloneOf`: a zone clones another zone of its page, and clones
/// do not loop.
fn zone_clones(document: &StudioDocument, errors: &mut Errors) {
    for (p, page) in document.pages.iter().enumerate() {
        let index: BTreeMap<&str, usize> = page
            .zones
            .iter()
            .enumerate()
            .rev()
            .map(|(z, zone)| (zone.id.as_str(), z))
            .collect();
        let mut clones: Vec<Option<usize>> = Vec::with_capacity(page.zones.len());
        for (z, zone) in page.zones.iter().enumerate() {
            let target = zone.clone_of.as_ref().and_then(|id| {
                let target = index.get(id.as_str()).copied();
                if target.is_none() {
                    errors.push(unresolved(format!("/pages/{p}/zones/{z}/cloneOf")));
                }
                target
            });
            clones.push(target);
        }
        // Each zone clones at most one other, so a walk along the clones
        // either ends, reaches a zone an earlier walk finished, or comes back
        // to a zone of its own: a cycle, reported once, where it closes.
        let mut state = vec![Walk::New; clones.len()];
        for start in 0..clones.len() {
            let mut walk = Vec::new();
            let mut next = Some(start);
            while let Some(zone) = next {
                match state[zone] {
                    Walk::Done => break,
                    Walk::Open => {
                        let last = walk.last().copied().unwrap_or(zone);
                        errors.push(ModelError::at(
                            ErrorCode::ZoneCycle,
                            "Zones clone each other.",
                            format!("/pages/{p}/zones/{last}/cloneOf"),
                        ));
                        break;
                    }
                    Walk::New => {
                        state[zone] = Walk::Open;
                        walk.push(zone);
                        next = clones[zone];
                    }
                }
            }
            for zone in walk {
                state[zone] = Walk::Done;
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Walk {
    New,
    Open,
    Done,
}

/// Rules 4 and 5, and rule 8 for story texts.
fn stories(document: &StudioDocument, errors: &mut Errors) {
    let mut frames: BTreeMap<&str, usize> = BTreeMap::new();
    for element in document.pages.iter().flat_map(|page| &page.elements) {
        if let Element::Text { story, .. } = element {
            *frames.entry(story.as_str()).or_default() += 1;
        }
    }
    for (s, story) in document.stories.iter().enumerate() {
        let text = story.text.as_str();
        if !story.runs.is_empty() && !runs_join_to(story, text) {
            errors.push(ModelError::at(
                ErrorCode::StoryRuns,
                "A story's runs do not join to its text.",
                format!("/stories/{s}/runs"),
            ));
        }
        if story.paragraphs.len() > text.matches('\n').count() + 1 {
            errors.push(ModelError::at(
                ErrorCode::StoryParagraphs,
                "A story has more paragraph settings than paragraphs.",
                format!("/stories/{s}/paragraphs"),
            ));
        }
        if frames.get(story.id.as_str()).copied().unwrap_or(0) != 1 {
            errors.push(ModelError::at(
                ErrorCode::StoryFrame,
                "A story is not shown by exactly one text frame.",
                format!("/stories/{s}"),
            ));
        }
        if !story.frames.is_empty() {
            errors.push(ModelError::at(
                ErrorCode::StoryThreading,
                "Threaded frames are reserved for flow mode.",
                format!("/stories/{s}/frames"),
            ));
        }
        if check_template(text).is_err() {
            errors.push(bad_expression(format!("/stories/{s}/text")));
        }
    }
}

fn runs_join_to(story: &super::Story, text: &str) -> bool {
    let mut rest = text;
    for run in &story.runs {
        match rest.strip_prefix(run.text.as_str()) {
            Some(after) => rest = after,
            None => return false,
        }
    }
    rest.is_empty()
}

/// Rule 6.
fn lengths_and_gradients(document: &StudioDocument, errors: &mut Errors) {
    for_each_paint(document, &mut |paint, at| {
        if let Paint::Linear { stops, .. } | Paint::Radial { stops, .. } = paint {
            for (i, pair) in stops.windows(2).enumerate() {
                if pair[1].offset.0 < pair[0].offset.0 {
                    errors.push(ModelError::at(
                        ErrorCode::GradientOrder,
                        "The offsets of a gradient's stops decrease.",
                        format!("{at}/stops/{}/offset", i + 1),
                    ));
                }
            }
        }
    });
    for (o, output) in document.outputs.iter().enumerate() {
        let Some(OutputProfileMedia {
            continuous: Some(continuous),
            ..
        }) = &output.media
        else {
            continue;
        };
        let at = format!("/outputs/{o}/media/continuous");
        if continuous.length_mode == ContinuousLengthMode::Fixed
            && continuous.fixed_length.is_none()
        {
            errors.push(ModelError::at(
                ErrorCode::ContinuousLength,
                "Continuous media of fixed length has no fixedLength.",
                format!("{at}/fixedLength"),
            ));
        }
        if let (Some(min), Some(max)) = (&continuous.min_length, &continuous.max_length)
            && min.0 > max.0
        {
            errors.push(ModelError::at(
                ErrorCode::ContinuousRange,
                "Continuous media has a minLength above its maxLength.",
                format!("{at}/minLength"),
            ));
        }
    }
}

/// Rule 7, for the document itself. A package's entries are the package
/// reader's to check.
fn resources(document: &StudioDocument, container: Container, errors: &mut Errors) {
    for (r, resource) in document.resources.iter().enumerate() {
        let at = format!("/resources/{r}");
        let data = resource.data_base64.as_deref();
        let bytes = match (container, data) {
            (Container::Package, None) => continue,
            (Container::Package, Some(_)) => {
                errors.push(ModelError::at(
                    ErrorCode::ResourceData,
                    "A resource in a package carries dataBase64.",
                    format!("{at}/dataBase64"),
                ));
                continue;
            }
            (Container::Flat, None) => {
                errors.push(ModelError::at(
                    ErrorCode::ResourceData,
                    "A resource in a flat file has no dataBase64.",
                    format!("{at}/dataBase64"),
                ));
                continue;
            }
            (Container::Flat, Some(data)) => {
                match base64::engine::general_purpose::STANDARD.decode(data) {
                    Ok(bytes) => bytes,
                    Err(_) => {
                        errors.push(ModelError::at(
                            ErrorCode::ResourceData,
                            "A resource's dataBase64 is not base64.",
                            format!("{at}/dataBase64"),
                        ));
                        continue;
                    }
                }
            }
        };
        if u64::try_from(bytes.len()).ok() != Some(resource.byte_length.get()) {
            errors.push(ModelError::at(
                ErrorCode::ResourceLength,
                "A resource's bytes are not byteLength long.",
                format!("{at}/byteLength"),
            ));
        }
        if hex(&Sha256::digest(&bytes)) != resource.sha256.as_str() {
            errors.push(ModelError::at(
                ErrorCode::ResourceHash,
                "A resource's bytes do not have its sha256.",
                format!("{at}/sha256"),
            ));
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

fn bad_expression(field: String) -> ModelError {
    ModelError::at(
        ErrorCode::DataExpression,
        "A {{...}} expression does not parse.",
        field,
    )
}

/// Rule 8, except story texts (see [`stories`]).
fn data(document: &StudioDocument, errors: &mut Errors) {
    for (p, page) in document.pages.iter().enumerate() {
        for (e, element) in page.elements.iter().enumerate() {
            if let Element::Barcode { data, .. } | Element::QrCode { data, .. } = element
                && check_template(data).is_err()
            {
                errors.push(bad_expression(format!("/pages/{p}/elements/{e}/data")));
            }
        }
    }
    let Some(data) = &document.data else {
        return;
    };
    let mut names = BTreeSet::new();
    for (f, field) in data.fields.iter().enumerate() {
        if !names.insert(field.key.as_str()) {
            errors.push(ModelError::at(
                ErrorCode::DataDuplicate,
                "Two data fields have the same key.",
                format!("/data/fields/{f}/key"),
            ));
        }
    }
    for (d, derived) in data.derived.iter().enumerate() {
        if !names.insert(derived.name.as_str()) {
            errors.push(ModelError::at(
                ErrorCode::DataDuplicate,
                "A derived column repeats the name of a field or another derived column.",
                format!("/data/derived/{d}/name"),
            ));
        }
        if check_template(&derived.expression).is_err() {
            errors.push(bad_expression(format!("/data/derived/{d}/expression")));
        }
    }
    if let Some(quantity) = &data.quantity_field
        && !names.contains(quantity.as_str())
    {
        errors.push(ModelError::at(
            ErrorCode::DataQuantityField,
            "quantityField names no field and no derived column.",
            "/data/quantityField".into(),
        ));
    }
}

/// Rule 9.
fn spots(document: &StudioDocument, errors: &mut Errors) {
    let mut names = BTreeSet::new();
    for (w, swatch) in document.swatches.iter().enumerate() {
        if let Some(spot) = &swatch.spot
            && !names.insert(spot.name.as_str())
        {
            errors.push(ModelError::at(
                ErrorCode::SpotDuplicate,
                "Two swatches have the same spot name.",
                format!("/swatches/{w}/spot/name"),
            ));
        }
    }
}

/// Whether `bounds` starts at or right of and below the origin and ends
/// within `width` by `height`.
fn inside(bounds: &Bounds, width: u64, height: u64) -> bool {
    let right = u64::try_from(bounds.x.0)
        .ok()
        .and_then(|x| x.checked_add(bounds.width.0.get()));
    let bottom = u64::try_from(bounds.y.0)
        .ok()
        .and_then(|y| y.checked_add(bounds.height.0.get()));
    right.is_some_and(|right| right <= width) && bottom.is_some_and(|bottom| bottom <= height)
}

/// Rule 11: zones and printable bounds inside their pages, imposition grids
/// within 1,000 slots, and a printer model for every media preset.
fn geometry_and_outputs(document: &StudioDocument, errors: &mut Errors) {
    let size = |page: &Page| (page.size.width.0.get(), page.size.height.0.get());
    for (p, page) in document.pages.iter().enumerate() {
        let (width, height) = size(page);
        for (z, zone) in page.zones.iter().enumerate() {
            if !inside(&zone.bounds, width, height) {
                errors.push(ModelError::at(
                    ErrorCode::Bounds,
                    "A zone is not inside its page.",
                    format!("/pages/{p}/zones/{z}/bounds"),
                ));
            }
        }
    }
    for (o, output) in document.outputs.iter().enumerate() {
        let media = output.media.as_ref();
        if let Some(bounds) = media.and_then(|m| m.printable_bounds.as_ref()) {
            let fits_every_page = document
                .pages
                .iter()
                .filter(|page| {
                    output.pages.is_empty() || output.pages.iter().any(|id| id == &page.id)
                })
                .all(|page| {
                    let (width, height) = size(page);
                    inside(bounds, width, height)
                });
            if !fits_every_page {
                errors.push(ModelError::at(
                    ErrorCode::Bounds,
                    "A profile's printable bounds are not inside every page it outputs.",
                    format!("/outputs/{o}/media/printableBounds"),
                ));
            }
        }
        if let Some(Sheet::Grid(grid)) = output.imposition.as_ref().map(|i| &i.sheet)
            && grid.rows.get().saturating_mul(grid.columns.get()) > 1_000
        {
            errors.push(ModelError::at(
                ErrorCode::SheetSlots,
                "An imposition grid has more than 1,000 slots.",
                format!("/outputs/{o}/imposition/sheet"),
            ));
        }
        let model = output.printer.as_ref().and_then(|p| p.model.as_ref());
        if media.is_some_and(|m| m.preset.is_some()) && model.is_none() {
            errors.push(ModelError::at(
                ErrorCode::MediaPreset,
                "A profile names a media preset but no printer model.",
                format!("/outputs/{o}/media/preset"),
            ));
        }
    }
}
