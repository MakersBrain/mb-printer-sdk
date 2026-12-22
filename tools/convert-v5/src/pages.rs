// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rows M1 to M10, M13 to M15 and M19 of Appendix C: one page from `media`,
//! the elements in paint order, groups, geometry, names, visibility and
//! locking, and the shape, path, barcode and QR code fields. Story E1-14.
//!
//! Everything is read from the [`EditorView`](crate::EditorView), the file as
//! the editor reads it, and converted with the editor's own arithmetic:
//!
//! - Lengths from millimetres to micrometres half away from zero (the
//!   editor's `mm`, `sdk-document.ts:67`), so each canonical length comes
//!   back exactly; angles to millidegrees and opacities to permille as the
//!   editor writes them (`Math.round`, `sdk-document.ts:84-85`, `:93`).
//! - Paint order: a stable sort by `zIndex` (`render.rs:152`,
//!   `ElementLayer.svelte:149`). `pages[0].elements` is flat, as in v5, so a
//!   group's children keep their place in paint order wherever they are.
//! - Groups keep their `childIds` as `children`. A group without children,
//!   or whose children are all dropped groups, is dropped
//!   (`group.empty_dropped`). Group boxes are recomputed from the children as
//!   `fitGroupsToChildren` does (`commands.ts:73-93`): v5 writes them at 0, 0
//!   (`sdk-document.ts:90`). The editor counts a child group without
//!   children as a box of 0 by 0 at its stale position; such a group is
//!   dropped here, and does not count. A group's own visibility, locking,
//!   opacity and zone are copied as they are; S8 says in the schema that
//!   they apply to its children, so nothing is pushed down.
//! - Names come from the editor state, cut to 256 characters
//!   (`element.name_cut`), and are left out for an element the editor state
//!   has no entry for: the editor shows its v5 type then
//!   (`sdk-document.ts:444`), a default, not a name anyone gave it.
//!   Visibility and locking are the element's own values.
//! - Constraints: `aspect` becomes `preserveAspect`, the first `zone` the
//!   zone; `min-size` and `inside-media` are dropped (W8), and so is a zone
//!   the page does not have (`constraint.dropped`). The editor places an
//!   element with such a zone relative to the page, as it stops at the first
//!   zone named (`zones.ts:16`); where v6 then gives the element a group's
//!   zone (S8), its position is moved into that zone, so it stays in place.
//! - Shape fields in their v6 units, each rounded half away from zero.
//!   Polygon and star values are clamped to what the editor draws and
//!   prints (`shapeVertices`, `shape-geometry.ts:7-22`): 3 to 24 sides,
//!   `rounded` and `randomAmount` at most 0.45, a star's `innerRadius` 0.1
//!   to 0.9, and the seed as `(randomSeed ?? 1) >>> 0`; without `sides` or
//!   `innerRadius`, 6 sides, 5 points and 0.45. Generator values, whose
//!   drawing is the path's commands (W5), and decorative lengths that the
//!   drawing bounds anyway (a rectangle's `cornerRadius`, drawn at most half
//!   the shorter side, and dip pen widths) are clamped to the schema's range.
//!   Each clamp is reported with `generator.clamped`, the code of M13.
//!   Positions, sizes and code data v6 cannot hold refuse the file instead
//!   ([`Refusal::NotRepresentable`]), as does a path without commands.
//! - A QR code's quiet zone above 16 is written as 16, the most v6 holds,
//!   with `qr.quiet_zone_clamped`: the SDK printed an unfitted code with 16
//!   (`render.rs:1985`), and the editor a fitted code with the whole quiet
//!   zone (`thermal-qr.ts:17`), which then prints larger in its box.
//!
//! Ids that do not match the v6 pattern (row M18) are replaced here, for
//! elements and zones, with every reference, because the generated types
//! cannot hold such an id (`id.replaced`): see [`replacement_id`].
//!
//! The fields other stories map are left to them, and where the schema
//! requires one, the element gets the least that does not invent data:
//!
//! - A text frame shows the story whose id is its own id, which E1-16
//!   creates; its `overflow` and `verticalAlign` (row T7) are copied here,
//!   because a frame cannot be written without `overflow`.
//! - An image or SVG names its resource by the SHA-256 the file gives it
//!   (row M16); E1-15 writes `resources`. An image's `fit` is copied here,
//!   because the schema default would otherwise be written in its place;
//!   `crop` and `rasterHint` are E1-15's.
//! - A line's required `stroke` has the file's width, dash, cap and join,
//!   and a paint that refers to the swatch [`UNMAPPED_PAINT`], which no
//!   document has, until E1-15 maps the stroke (row M12).
//! - A path made from text keeps `outlinedText.text`; its `font` is E1-16's,
//!   from the font resource [`Placement`] records for the element.
//! - Fills, strokes of other shapes, barcode and QR colours and a 3D box's
//!   `faceFills` (rows M11, M12, M20) are left out for E1-15.

use std::collections::{BTreeMap, BTreeSet};

use mb_studio_render::model::{Page, StudioDocument};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::canonical::ecmascript_number;
use crate::editor_view::{
    Bounds, Constraint, ConstraintKind, ConstraintValue, Element as ViewElement, ElementKind,
    ErrorCorrection, FillRule, Generator, ImageFit, LabelShape, Overflow, PathCommandKind,
    PathElement, Perspective, Shape, StrokeCap, StrokeDash, StrokeJoin, Symbology, Transform,
    VerticalAlign, Zone,
};
use crate::header::is_v6_id;
use crate::js::{self, number_string, sdk_colour};
use crate::read::{Refusal, Source};
use crate::report::{Notice, NoticeCode, Report, quoted};

/// The id of the one page a v5 file becomes.
pub(crate) const PAGE_ID: &str = "page-1";

/// The swatch a line's stroke paint refers to until story E1-15 maps strokes
/// (row M12): a line must have a stroke, and its colour is E1-15's. No
/// document has this swatch, so `model::validate` refuses the reference
/// rather than accept a colour the file does not hold. E1-15 removes it.
pub const UNMAPPED_PAINT: &str = "convert-v5.unmapped-paint";

/// The longest element name v6 allows, in characters (code points).
const NAME_CHARACTERS: usize = 256;

/// The longest barcode or QR code data v6 allows, in characters.
const DATA_CHARACTERS: usize = 4096;

/// The largest length v6 allows, in micrometres.
const MAX_UM: i64 = 100_000_000;

/// Where each v5 element and zone went, for the stories that map the rest
/// of them (E1-15 and E1-16).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Placement {
    /// For each element of the v5 file, by its index there: its place in
    /// `pages[page].elements` and its v6 id; `None` for a dropped group.
    pub elements: Vec<Option<Placed>>,
    /// The v6 id of each v5 element id.
    pub element_ids: BTreeMap<String, String>,
    /// The v6 id of each v5 zone id.
    pub zone_ids: BTreeMap<String, String>,
    /// For each path made from text whose font resource the file names, by
    /// the element's index in the v5 file: that resource's v5 id. E1-16
    /// writes `outlinedText.font` from it.
    pub outlined_fonts: BTreeMap<usize, String>,
}

/// Where one v5 element went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Placed {
    /// The page's index in `pages`.
    pub page: usize,
    /// The element's index in that page's `elements`.
    pub index: usize,
    /// Its v6 id.
    pub id: String,
}

/// `value` times `scale`, rounded half away from zero: the editor's `mm`
/// (`sdk-document.ts:67`) for a scale of 1000.
fn scaled(value: f64, scale: f64) -> f64 {
    let magnitude = (value.abs() * scale + 0.5).floor();
    if value < 0.0 { -magnitude } else { magnitude }
}

/// A whole number as an `i64`, saturating far outside every v6 range.
fn whole(value: f64) -> i64 {
    // Saturating: every v6 range lies well inside i64.
    #[allow(clippy::cast_possible_truncation)]
    let whole = value as i64;
    whole
}

/// Millimetres in micrometres, half away from zero.
fn um(mm: f64) -> i64 {
    whole(scaled(mm, 1000.0))
}

/// The kinds of v6 length, by the range the schema gives them.
#[derive(Clone, Copy)]
enum Length {
    /// A position, `um`: -100 m to 100 m.
    Position,
    /// A size, `umPositive`: 1 micrometre to 100 m. A size the editor holds
    /// as more than 0 but less than half a micrometre is 1.
    Size,
    /// A bleed, `umNonNegative`: 0 to 100 m.
    Bleed,
}

/// Millimetres in micrometres, refused when outside the range of `kind`:
/// a length v6 cannot hold cannot be changed without moving or resizing what
/// prints. `what` names it in the refusal.
fn length(what: &dyn std::fmt::Display, mm: f64, kind: Length) -> Result<i64, Refusal> {
    let value = um(mm);
    let (value, min) = match kind {
        Length::Position => (value, -MAX_UM),
        Length::Size => (if mm > 0.0 { value.max(1) } else { value }, 1),
        Length::Bleed => (value, 0),
    };
    if (min..=MAX_UM).contains(&value) {
        Ok(value)
    } else {
        Err(Refusal::NotRepresentable(format!(
            "{what} is {value} micrometres, outside the v6 range {min} to {MAX_UM}"
        )))
    }
}

/// A box in millimetres as v6 `bounds` in micrometres.
fn bounds(what: &str, value: &Bounds) -> Result<Value, Refusal> {
    Ok(json!({
        "x": length(&format_args!("the x of {what}"), value.x, Length::Position)?,
        "y": length(&format_args!("the y of {what}"), value.y, Length::Position)?,
        "width": length(&format_args!("the width of {what}"), value.width, Length::Size)?,
        "height": length(&format_args!("the height of {what}"), value.height, Length::Size)?,
    }))
}

/// The id a v5 id that does not match the v6 pattern gets: `v5-` and the
/// first 32 hex digits, lower case, of the SHA-256 of its UTF-8 bytes, as
/// the document id of row H1 is derived, then `-2`, `-3` and so on while
/// that is taken. 35 characters or a few more, inside the pattern.
pub(crate) fn replacement_id(old: &str, taken: &BTreeSet<String>) -> String {
    let digest = Sha256::digest(old.as_bytes());
    let mut base = String::from("v5-");
    for byte in &digest[..16] {
        base.push_str(&format!("{byte:02x}"));
    }
    let mut candidate = base.clone();
    let mut suffix = 2;
    while taken.contains(&candidate) {
        candidate = format!("{base}-{suffix}");
        suffix += 1;
    }
    candidate
}

/// The v6 id of each of `ids`, in order: the id itself when it matches the
/// pattern, else a replacement that no id of the same kind has.
fn v6_ids<'a>(ids: impl Iterator<Item = &'a str> + Clone) -> BTreeMap<String, String> {
    let mut taken: BTreeSet<String> = ids
        .clone()
        .filter(|id| is_v6_id(id))
        .map(str::to_owned)
        .collect();
    let mut map = BTreeMap::new();
    for id in ids {
        let new = if is_v6_id(id) {
            id.to_owned()
        } else {
            let new = replacement_id(id, &taken);
            taken.insert(new.clone());
            new
        };
        map.insert(id.to_owned(), new);
    }
    map
}

/// The report of one element.
struct Notices<'r> {
    report: &'r mut Report,
    element: usize,
}

impl Notices<'_> {
    fn push(&mut self, code: NoticeCode, message: String) {
        self.report
            .push(Notice::element(code, 0, self.element, message));
    }

    /// `value`, already in its v6 unit, clamped to `min..=max`, with a
    /// `generator.clamped` notice when it is not inside.
    fn bounded(&mut self, field: &str, editor: f64, value: f64, min: i64, max: i64) -> i64 {
        let rounded = whole(value);
        let clamped = rounded.clamp(min, max);
        if clamped != rounded {
            self.push(
                NoticeCode::GeneratorClamped,
                format!(
                    "The {field}, {} in the editor, is {} in v6 units, outside the v6 range \
                     {min} to {max}; it is clamped to {clamped}.",
                    ecmascript_number(editor),
                    ecmascript_number(value),
                ),
            );
        }
        clamped
    }

    /// A polygon or star value, already in its v6 unit, clamped to the range
    /// the editor draws and prints (`shapeVertices`, `shape-geometry.ts:7-22`,
    /// which the canvas and thermal printing both use), with a
    /// `generator.clamped` notice when it is not inside.
    fn drawn(&mut self, field: &str, editor: f64, value: f64, min: i64, max: i64) -> i64 {
        let rounded = whole(value);
        let clamped = rounded.clamp(min, max);
        if clamped != rounded {
            self.push(
                NoticeCode::GeneratorClamped,
                format!(
                    "The {field}, {} in the editor, is {} in v6 units, outside the range the \
                     editor draws and prints, {min} to {max}; it is clamped to {clamped}, as \
                     the editor drew it.",
                    ecmascript_number(editor),
                    ecmascript_number(value),
                ),
            );
        }
        clamped
    }
}

/// Maps the page and its elements of `source` into `document`, reporting to
/// `report`.
///
/// # Errors
///
/// [`Refusal::NotRepresentable`] for a barcode or QR code whose data is
/// longer than v6 allows: shortening it would print another code.
pub(crate) fn map(
    source: &Source<'_>,
    document: &mut StudioDocument,
    report: &mut Report,
) -> Result<Placement, Refusal> {
    let view = &source.view;
    let media = &view.media;

    let element_ids = v6_ids(view.elements.iter().map(|element| element.id.as_str()));
    let zones = media.zones.as_deref().unwrap_or_default();
    let zone_ids = v6_ids(zones.iter().map(|zone| zone.id.as_str()));
    for (index, element) in view.elements.iter().enumerate() {
        let new = &element_ids[&element.id];
        if *new != element.id {
            report.push(Notice::element(
                NoticeCode::IdReplaced,
                0,
                index,
                format!(
                    "The element id {} does not match the v6 id pattern; it is {new}, in every \
                     reference to it too.",
                    quoted(&element.id)
                ),
            ));
        }
    }
    for zone in zones {
        let new = &zone_ids[&zone.id];
        if *new != zone.id {
            report.push(Notice::page(
                NoticeCode::IdReplaced,
                0,
                format!(
                    "The zone id {} does not match the v6 id pattern; it is {new}, in every \
                     reference to it too.",
                    quoted(&zone.id)
                ),
            ));
        }
    }

    // M1 to M5: the page.
    let mut page = Map::new();
    page.insert("id".into(), json!(PAGE_ID));
    page.insert(
        "size".into(),
        json!({
            "width": length(&"the media width", media.width, Length::Size)?,
            "height": length(&"the media height", media.height, Length::Size)?,
        }),
    );
    // M2: continuous media is a rectangle here; its settings go to the
    // output profile (O3, E1-17).
    if media.shape == LabelShape::Round {
        page.insert("trim".into(), json!({"shape": "round"}));
    }
    if let Some(bleed) = media.bleed_mm {
        page.insert(
            "bleed".into(),
            json!(length(&"the bleed", bleed, Length::Bleed)?),
        );
    }
    if let Some(area) = media.safe_area {
        page.insert("safeArea".into(), bounds("the safe area", &area)?);
    }
    if let Some(background) = &media.background {
        page.insert(
            "background".into(),
            json!({"type": "solid", "color": background}),
        );
    }
    if let Some(paper) = &media.paper_color {
        match sdk_colour(paper).filter(|hex| is_hex(hex)) {
            Some(hex) => {
                page.insert("paperColor".into(), json!(hex));
            }
            None => report.push(Notice::page(
                NoticeCode::ColourUnparsed,
                0,
                format!(
                    "The paper colour {} is not a colour sdkColour reads; it is left out, so \
                     the page shows white paper.",
                    quoted(paper)
                ),
            )),
        }
    }
    if !zones.is_empty() {
        let mut values = Vec::with_capacity(zones.len());
        for zone in zones {
            let mut value = Map::new();
            value.insert("id".into(), json!(zone_ids[&zone.id]));
            value.insert(
                "bounds".into(),
                bounds(
                    &format!("the zone {}", quoted(&zone.id)),
                    &Bounds {
                        x: zone.x,
                        y: zone.y,
                        width: zone.width,
                        height: zone.height,
                    },
                )?,
            );
            if let Some(parent) = zone.clone_of.as_ref().and_then(|id| zone_ids.get(id)) {
                value.insert("cloneOf".into(), json!(parent));
            }
            values.push(Value::Object(value));
        }
        page.insert("zones".into(), Value::Array(values));
    }
    // M5: orientation and the coordinate system are implied by v6; the cut
    // line is view state. Its default is off (`MediaPanel.svelte:370`), so
    // only a cut line shown is reported.
    if media.show_cut_line == Some(true) {
        report.push(Notice::page(
            NoticeCode::ViewDropped,
            0,
            "showCutLine, whether the editor shows the cut line, is view state, which v6 does \
             not keep; it is dropped."
                .to_owned(),
        ));
    }

    // M7: groups without children left, then the group boxes.
    let kept = kept_elements(&view.elements, report);
    let placing = Zoning::new(&view.elements, zones);
    let boxes = fitted_groups(&view.elements, &placing.editor, &kept);

    // M6: paint order.
    let mut order: Vec<usize> = (0..view.elements.len())
        .filter(|index| kept[*index])
        .collect();
    order.sort_by_key(|index| view.elements[*index].z_index);

    let zone_set: BTreeSet<&str> = zones.iter().map(|zone| zone.id.as_str()).collect();
    let named: BTreeSet<&str> = source
        .editor
        .elements
        .iter()
        .flat_map(|elements| elements.keys().map(String::as_str))
        .collect();
    let resources: BTreeMap<&str, &str> = source
        .document
        .resources
        .iter()
        .map(|resource| (resource.id.as_str(), resource.sha256.as_str()))
        .collect();
    let context = Context {
        element_ids: &element_ids,
        zone_ids: &zone_ids,
        zones: &zone_set,
        named: &named,
        resources: &resources,
        kept: &kept,
        inherited: &placing.inherited,
        index_of: view
            .elements
            .iter()
            .enumerate()
            .map(|(index, element)| (element.id.as_str(), index))
            .collect(),
    };
    let mut placement = Placement {
        elements: vec![None; view.elements.len()],
        element_ids: element_ids.clone(),
        zone_ids: zone_ids.clone(),
        outlined_fonts: view
            .elements
            .iter()
            .enumerate()
            .filter(|(index, _)| kept[*index])
            .filter_map(|(index, element)| match &element.kind {
                ElementKind::Path(path) if path.source_text.is_some() => path
                    .source_font_resource_id
                    .clone()
                    .map(|font| (index, font)),
                _ => None,
            })
            .collect(),
    };
    let mut elements = Vec::with_capacity(order.len());
    for (position, index) in order.into_iter().enumerate() {
        let element = &view.elements[index];
        let mut notices = Notices {
            report,
            element: index,
        };
        let mut transform = boxes.get(&index).copied().unwrap_or(element.transform);
        // Where the editor's zone and v6's differ (a zone the page does not
        // have, dropped), the element keeps its place on the page.
        let (ex, ey) = placing.editor[index];
        let (vx, vy) = placing.v6[index];
        if (ex, ey) != (vx, vy) {
            transform.x += ex - vx;
            transform.y += ey - vy;
        }
        elements.push(context.element(element, &transform, &mut notices)?);
        placement.elements[index] = Some(Placed {
            page: 0,
            index: position,
            id: element_ids[&element.id].clone(),
        });
    }
    page.insert("elements".into(), Value::Array(elements));

    let page: Page = serde_json::from_value(Value::Object(page))
        .expect("the converter writes a page the generated types read");
    document.pages = vec![page];
    Ok(placement)
}

/// Whether `text` is `#rrggbb`, as the schema's `hex` pattern says.
fn is_hex(text: &str) -> bool {
    text.len() == 7
        && text.starts_with('#')
        && text[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Which elements are kept: all but the groups with no kept child, each
/// reported as `group.empty_dropped`.
fn kept_elements(elements: &[ViewElement], report: &mut Report) -> Vec<bool> {
    let index_of: BTreeMap<&str, usize> = elements
        .iter()
        .enumerate()
        .map(|(index, element)| (element.id.as_str(), index))
        .collect();
    let mut kept = vec![true; elements.len()];
    // A group dropped can empty the group around it, so repeat until stable;
    // v5 has no group cycles (`Document::validate`).
    loop {
        let mut changed = false;
        for (index, element) in elements.iter().enumerate() {
            let ElementKind::Group(group) = &element.kind else {
                continue;
            };
            if !kept[index] {
                continue;
            }
            let has_child = group
                .child_ids
                .iter()
                .any(|id| index_of.get(id.as_str()).is_some_and(|child| kept[*child]));
            if !has_child {
                kept[index] = false;
                changed = true;
                let message = if group.child_ids.is_empty() {
                    format!(
                        "The group {} has no children; it is dropped, because a v6 group has \
                         at least one.",
                        quoted(&element.id)
                    )
                } else {
                    format!(
                        "The group {} holds only groups that are dropped because they are \
                         empty; it is dropped too.",
                        quoted(&element.id)
                    )
                };
                report.push(Notice::element(
                    NoticeCode::GroupEmptyDropped,
                    0,
                    index,
                    message,
                ));
            }
        }
        if !changed {
            return kept;
        }
    }
}

/// The zones that place each element, in the editor and in v6.
struct Zoning {
    /// The origin of the zone the editor places each element in
    /// (`effectiveElementZone`, `zones.ts:16`, and the SDK's
    /// `effective_zone`, `render.rs:484-503`): the first non-empty zone
    /// constraint of the element and its groups, the page's origin when that
    /// names a zone the page does not have.
    editor: Vec<(f64, f64)>,
    /// The origin of the zone v6 places it in: the first zone of the element
    /// and its groups that is kept, as a zone the page does not have is
    /// dropped (S8).
    v6: Vec<(f64, f64)>,
    /// The v6 id of the zone each element takes from its groups, if any.
    inherited: Vec<Option<String>>,
}

impl Zoning {
    fn new(elements: &[ViewElement], zones: &[Zone]) -> Self {
        let index_of: BTreeMap<&str, usize> = elements
            .iter()
            .enumerate()
            .map(|(index, element)| (element.id.as_str(), index))
            .collect();
        let origin = |id: &str| {
            zones
                .iter()
                .find(|zone| zone.id == id)
                .map(|zone| (zone.x, zone.y))
        };
        let mut editor = Vec::with_capacity(elements.len());
        let mut v6 = Vec::with_capacity(elements.len());
        let mut inherited = Vec::with_capacity(elements.len());
        for index in 0..elements.len() {
            let names: Vec<String> = ancestry(elements, &index_of, index)
                .into_iter()
                .map(|item| element_zone(&elements[item]))
                .collect();
            let first = names.iter().find(|zone| !zone.is_empty());
            editor.push(first.and_then(|id| origin(id)).unwrap_or((0.0, 0.0)));
            v6.push(names.iter().find_map(|id| origin(id)).unwrap_or((0.0, 0.0)));
            inherited.push(names[1..].iter().find(|id| origin(id).is_some()).cloned());
        }
        Self {
            editor,
            v6,
            inherited,
        }
    }
}

/// The element and its enclosing groups, as `elementAncestry` walks them.
fn ancestry(
    elements: &[ViewElement],
    index_of: &BTreeMap<&str, usize>,
    index: usize,
) -> Vec<usize> {
    let parent = |index: usize| {
        elements[index]
            .group_id
            .as_deref()
            .and_then(|id| index_of.get(id).copied())
    };
    let mut chain = vec![index];
    let mut seen = BTreeSet::from([index]);
    let mut current = parent(index);
    while let Some(next) = current {
        if !seen.insert(next) {
            break;
        }
        chain.push(next);
        current = parent(next);
    }
    chain
}

/// The boxes of the kept groups, recomputed from their kept children in
/// millimetres as `fitGroupsToChildren` does (`commands.ts:60-94`): deepest
/// groups first, each the union of its children's boxes on the page (the
/// box plus `offsets`, the origin of the zone the editor places it in), less
/// the offset of the group's own zone. The rotation stays.
///
/// One difference: the editor counts a child group without children as a
/// box of 0 by 0 at its stale position (0, 0 in a v5 file); such groups are
/// dropped here (`group.empty_dropped`), so they do not count.
fn fitted_groups(
    elements: &[ViewElement],
    offsets: &[(f64, f64)],
    kept: &[bool],
) -> BTreeMap<usize, Transform> {
    let index_of: BTreeMap<&str, usize> = elements
        .iter()
        .enumerate()
        .map(|(index, element)| (element.id.as_str(), index))
        .collect();
    let mut groups: Vec<(usize, usize)> = elements
        .iter()
        .enumerate()
        .filter(|(index, element)| kept[*index] && matches!(element.kind, ElementKind::Group(_)))
        .map(|(index, _)| (index, ancestry(elements, &index_of, index).len() - 1))
        .collect();
    // Deepest first, document order within a depth (a stable sort).
    groups.sort_by_key(|(_, depth)| std::cmp::Reverse(*depth));

    let mut boxes: BTreeMap<usize, Transform> = BTreeMap::new();
    for (index, _) in groups {
        let ElementKind::Group(group) = &elements[index].kind else {
            continue;
        };
        let children: Vec<usize> = group
            .child_ids
            .iter()
            .filter_map(|id| index_of.get(id.as_str()).copied())
            .filter(|child| kept[*child])
            .collect();
        let mut left = f64::INFINITY;
        let mut top = f64::INFINITY;
        let mut right = f64::NEG_INFINITY;
        let mut bottom = f64::NEG_INFINITY;
        for child in children {
            let transform = boxes
                .get(&child)
                .copied()
                .unwrap_or(elements[child].transform);
            let (dx, dy) = offsets[child];
            let x = transform.x + dx;
            let y = transform.y + dy;
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + transform.width);
            bottom = bottom.max(y + transform.height);
        }
        let (dx, dy) = offsets[index];
        boxes.insert(
            index,
            Transform {
                x: left - dx,
                y: top - dy,
                width: right - left,
                height: bottom - top,
                rotation: elements[index].transform.rotation,
            },
        );
    }
    boxes
}

/// The editor's `elementZone`: `String(value ?? '')` of the first zone
/// constraint (`zones.ts:13-14`).
fn element_zone(element: &ViewElement) -> String {
    element
        .constraints
        .iter()
        .flatten()
        .find(|constraint| constraint.kind == ConstraintKind::Zone)
        .and_then(|constraint| constraint.value.as_ref())
        .map(|value| match value {
            ConstraintValue::String(text) => text.clone(),
            ConstraintValue::Number(number) => number_string(*number),
        })
        .unwrap_or_default()
}

/// What mapping an element needs from the rest of the document.
struct Context<'a> {
    element_ids: &'a BTreeMap<String, String>,
    zone_ids: &'a BTreeMap<String, String>,
    zones: &'a BTreeSet<&'a str>,
    named: &'a BTreeSet<&'a str>,
    resources: &'a BTreeMap<&'a str, &'a str>,
    kept: &'a [bool],
    inherited: &'a [Option<String>],
    index_of: BTreeMap<&'a str, usize>,
}

impl Context<'_> {
    /// One element, with `transform` (its own, or its recomputed group box).
    fn element(
        &self,
        element: &ViewElement,
        transform: &Transform,
        notices: &mut Notices<'_>,
    ) -> Result<Value, Refusal> {
        let id = &self.element_ids[&element.id];
        let mut value = Map::new();
        value.insert("id".into(), json!(id));
        // M8: micrometres and millidegrees. v5 rotations are inside the v6
        // range (`Document::validate`); its lengths have no limit.
        let what = |field: &str| format!("the {field} of the element {}", quoted(&element.id));
        value.insert(
            "transform".into(),
            json!({
                "x": length(&what("x"), transform.x, Length::Position)?,
                "y": length(&what("y"), transform.y, Length::Position)?,
                "width": length(&what("width"), transform.width, Length::Size)?,
                "height": length(&what("height"), transform.height, Length::Size)?,
                "rotation": whole(js::round(transform.rotation * 1000.0)),
            }),
        );
        // M19: the editor's name, cut, and the element's own visibility and
        // locking.
        if self.named.contains(element.id.as_str()) {
            let characters = element.name.chars().count();
            if characters > NAME_CHARACTERS {
                notices.push(
                    NoticeCode::ElementNameCut,
                    format!(
                        "The element's name has {characters} characters; the first \
                         {NAME_CHARACTERS} are kept."
                    ),
                );
            }
            let name: String = element.name.chars().take(NAME_CHARACTERS).collect();
            value.insert("name".into(), json!(name));
        }
        value.insert("visible".into(), json!(element.visible));
        value.insert("locked".into(), json!(element.locked));
        // M9: permille, as the editor's `opacityPermille` writes it.
        let opacity = element
            .opacity
            .filter(|opacity| *opacity < 1.0)
            .map_or(1000, |opacity| whole(js::round(opacity.max(0.0) * 1000.0)));
        value.insert("opacity".into(), json!(opacity));
        let inherited = self
            .index_of
            .get(element.id.as_str())
            .and_then(|index| self.inherited[*index].as_deref());
        if let Some(constraints) =
            self.constraints(element.constraints.as_deref(), inherited, notices)
        {
            value.insert("constraints".into(), constraints);
        }
        self.kind(element, &mut value, notices)?;
        Ok(Value::Object(value))
    }

    /// M10: `preserveAspect` and `zone`, or nothing.
    fn constraints(
        &self,
        constraints: Option<&[Constraint]>,
        inherited: Option<&str>,
        notices: &mut Notices<'_>,
    ) -> Option<Value> {
        let constraints = constraints?;
        let mut value = Map::new();
        if constraints
            .iter()
            .any(|constraint| constraint.kind == ConstraintKind::Aspect)
        {
            value.insert("preserveAspect".into(), json!(true));
        }
        let mut dropped: Vec<&str> = Vec::new();
        for constraint in constraints {
            let kind = match constraint.kind {
                ConstraintKind::MinSize => "min-size",
                ConstraintKind::InsideMedia => "inside-media",
                ConstraintKind::Aspect | ConstraintKind::Zone => continue,
            };
            if !dropped.contains(&kind) {
                dropped.push(kind);
            }
        }
        if !dropped.is_empty() {
            notices.push(
                NoticeCode::ConstraintDropped,
                format!(
                    "The element's {} constraint{} dropped: v6 keeps only aspect and zone (W8).",
                    dropped.join(" and "),
                    if dropped.len() == 1 { " is" } else { "s are" }
                ),
            );
        }
        // The editor reads the first zone constraint (`elementZone`).
        let zone = constraints
            .iter()
            .find(|constraint| constraint.kind == ConstraintKind::Zone)
            .and_then(|constraint| constraint.value.as_ref())
            .map(|value| match value {
                ConstraintValue::String(text) => text.clone(),
                ConstraintValue::Number(number) => number_string(*number),
            })
            .filter(|zone| !zone.is_empty());
        if let Some(zone) = zone {
            if self.zones.contains(zone.as_str()) {
                value.insert("zone".into(), json!(self.zone_ids[&zone]));
            } else {
                let placed = match inherited {
                    None => "it stays where the editor placed it, relative to the page".to_owned(),
                    Some(group) => format!(
                        "the element now takes the zone {} from its group, and its position \
                         is moved into that zone so that it stays where the editor placed it, \
                         relative to the page",
                        quoted(group)
                    ),
                };
                notices.push(
                    NoticeCode::ConstraintDropped,
                    format!(
                        "The element's zone constraint names {}, which is not a zone of the \
                         page; it is dropped, and {placed}.",
                        quoted(&zone)
                    ),
                );
            }
        }
        (!value.is_empty()).then_some(Value::Object(value))
    }

    /// The type and its own fields.
    fn kind(
        &self,
        element: &ViewElement,
        value: &mut Map<String, Value>,
        notices: &mut Notices<'_>,
    ) -> Result<(), Refusal> {
        let id = &self.element_ids[&element.id];
        let mut set = |key: &str, field: Value| {
            value.insert(key.into(), field);
        };
        match &element.kind {
            ElementKind::Text(text) => {
                set("type", json!("text"));
                // E1-16 creates the story, with the frame's id.
                set("story", json!(id));
                set("overflow", json!(overflow(text.overflow)));
                set("verticalAlign", json!(vertical_align(text.vertical_align)));
            }
            ElementKind::Image(image) => {
                set("type", json!("image"));
                set(
                    "resource",
                    json!(self.resources[image.resource_id.as_str()]),
                );
                set(
                    "fit",
                    json!(match image.fit {
                        ImageFit::Contain => "contain",
                        ImageFit::Cover => "cover",
                        ImageFit::Stretch => "stretch",
                    }),
                );
            }
            ElementKind::Svg(svg) => {
                set("type", json!("svg"));
                set("resource", json!(self.resources[svg.resource_id.as_str()]));
            }
            ElementKind::Line(shape) => {
                set("type", json!("line"));
                set(
                    "stroke",
                    unmapped_stroke(shape.stroke_width, shape, notices),
                );
            }
            ElementKind::Rectangle(shape) => {
                set("type", json!("rectangle"));
                let radius = shape.corner_radius.unwrap_or(0.0);
                set(
                    "cornerRadius",
                    json!(notices.bounded(
                        "rectangle's cornerRadius",
                        radius,
                        scaled(radius, 1000.0),
                        0,
                        MAX_UM
                    )),
                );
            }
            ElementKind::Ellipse(_) => set("type", json!("ellipse")),
            ElementKind::Triangle(_) => set("type", json!("triangle")),
            ElementKind::Polygon(shape) => {
                set("type", json!("polygon"));
                let sides = shape.sides.unwrap_or(6.0);
                set(
                    "sides",
                    json!(notices.drawn("polygon's sides", sides, js::round(sides), 3, 24)),
                );
                randomness(shape, &mut set, notices, "polygon");
            }
            ElementKind::Star(shape) => {
                set("type", json!("star"));
                let points = shape.sides.unwrap_or(5.0);
                set(
                    "points",
                    json!(notices.drawn("star's points (sides)", points, js::round(points), 3, 24)),
                );
                let inner = shape.inner_radius.unwrap_or(0.45);
                set(
                    "innerRadius",
                    json!(notices.drawn(
                        "star's innerRadius",
                        inner,
                        scaled(inner, 1000.0),
                        100,
                        900
                    )),
                );
                randomness(shape, &mut set, notices, "star");
            }
            ElementKind::Path(path) => {
                set("type", json!("path"));
                if path.commands.is_empty() {
                    // The editor never makes such a path, and v6 has no
                    // path without commands.
                    return Err(Refusal::NotRepresentable(format!(
                        "the path {} has no commands, and a v6 path has at least one",
                        quoted(&element.id)
                    )));
                }
                path_fields(path, &mut set, notices);
            }
            ElementKind::Barcode(barcode) => {
                set("type", json!("barcode"));
                set("data", json!(data(&barcode.value, "barcode", &element.id)?));
                set(
                    "symbology",
                    json!(match barcode.symbology {
                        Symbology::Code128 => "code128",
                        Symbology::Ean13 => "ean13",
                        Symbology::Upca => "upc-a",
                        Symbology::Code39 => "code39",
                    }),
                );
                // v5 defaults to false and v6 to true: always written (M14).
                set("humanReadable", json!(barcode.show_text));
            }
            ElementKind::Qr(qr) => {
                set("type", json!("qr-code"));
                set("data", json!(data(&qr.value, "QR code", &element.id)?));
                set(
                    "errorCorrection",
                    json!(match qr.error_correction {
                        ErrorCorrection::L => "L",
                        ErrorCorrection::M => "M",
                        ErrorCorrection::Q => "Q",
                        ErrorCorrection::H => "H",
                    }),
                );
                // Absent, mb-printer-core reads 4, v6's default. v6 holds at
                // most 16 modules.
                let fitted = qr.fit_to_box == Some(true);
                let quiet = qr.quiet_zone.unwrap_or(4);
                if quiet > 16 {
                    notices.push(
                        NoticeCode::QrQuietZoneClamped,
                        if fitted {
                            // The editor prints a fitted code itself, with
                            // the whole quiet zone (`thermal-qr.ts:17`).
                            format!(
                                "The QR code's quiet zone is {quiet} modules, more than the 16 \
                                 v6 holds; it is 16, so the fitted code prints larger in its \
                                 box than the editor printed it."
                            )
                        } else {
                            // The SDK prints at most 16 (`render.rs:1985`).
                            format!(
                                "The QR code's quiet zone is {quiet} modules, more than the 16 \
                                 v6 holds; it is 16, which is what the SDK printed for it."
                            )
                        },
                    );
                }
                set("quietZone", json!(quiet.min(16)));
                set("fitToBox", json!(fitted));
            }
            ElementKind::Group(group) => {
                set("type", json!("group"));
                let children: Vec<&String> = group
                    .child_ids
                    .iter()
                    .filter(|child| {
                        self.index_of
                            .get(child.as_str())
                            .is_some_and(|index| self.kept[*index])
                    })
                    .map(|child| &self.element_ids[child])
                    .collect();
                set("children", json!(children));
            }
        }
        Ok(())
    }
}

/// Barcode or QR code data, refused when v6 cannot hold it.
fn data<'a>(text: &'a str, what: &str, id: &str) -> Result<&'a str, Refusal> {
    let characters = text.chars().count();
    if characters > DATA_CHARACTERS {
        return Err(Refusal::NotRepresentable(format!(
            "the {what} {} holds {characters} characters, more than the {DATA_CHARACTERS} v6 \
             allows, and a shorter code would print differently",
            quoted(id)
        )));
    }
    Ok(text)
}

/// A line's stroke: its width, dash, cap and join, and the paint E1-15 maps
/// (row M12), meanwhile [`UNMAPPED_PAINT`].
fn unmapped_stroke(width: f64, shape: &Shape, notices: &mut Notices<'_>) -> Value {
    json!({
        "width": notices.bounded("line's strokeWidth", width, scaled(width, 1000.0), 0, MAX_UM),
        "paint": {"type": "solid", "color": {"swatch": UNMAPPED_PAINT}},
        "dash": match shape.stroke_dash.unwrap_or(StrokeDash::Solid) {
            StrokeDash::Solid => "solid",
            StrokeDash::Dashed => "dashed",
            StrokeDash::Dotted => "dotted",
        },
        "cap": match shape.stroke_cap.unwrap_or(StrokeCap::Butt) {
            StrokeCap::Butt => "butt",
            StrokeCap::Round => "round",
            StrokeCap::Square => "square",
        },
        "join": match shape.stroke_join.unwrap_or(StrokeJoin::Miter) {
            StrokeJoin::Miter => "miter",
            StrokeJoin::Round => "round",
            StrokeJoin::Bevel => "bevel",
        },
    })
}

/// `rounded`, `randomAmount` and `randomSeed` of a polygon or star, as the
/// editor draws them: the fractions at most 0.45, and the seed as its
/// `ToUint32` value, 1 when there is none (`(randomSeed ?? 1) >>> 0`).
fn randomness(
    shape: &Shape,
    set: &mut impl FnMut(&str, Value),
    notices: &mut Notices<'_>,
    kind: &str,
) {
    let rounded = shape.rounded.unwrap_or(0.0);
    set(
        "rounded",
        json!(notices.drawn(
            &format!("{kind}'s rounded"),
            rounded,
            scaled(rounded, 1000.0),
            0,
            450
        )),
    );
    let amount = shape.random_amount.unwrap_or(0.0);
    set(
        "randomAmount",
        json!(notices.drawn(
            &format!("{kind}'s randomAmount"),
            amount,
            scaled(amount, 1000.0),
            0,
            450
        )),
    );
    // v6 has no default seed, so the editor's is written.
    let seed = shape.random_seed.unwrap_or(1.0);
    let drawn = js::to_uint32(seed);
    if f64::from(drawn) != seed {
        notices.push(
            NoticeCode::GeneratorClamped,
            format!(
                "The {kind}'s randomSeed, {} in the editor, is drawn with the seed {drawn}, its \
                 ToUint32 value; it is written as {drawn}.",
                ecmascript_number(seed)
            ),
        );
    }
    set("randomSeed", json!(drawn));
}

/// M13 for a path: the commands unchanged (W5), the fill rule, the text it
/// was outlined from, and the generator in the units of S4.
fn path_fields(path: &PathElement, set: &mut impl FnMut(&str, Value), notices: &mut Notices<'_>) {
    let commands: Vec<Value> = path
        .commands
        .iter()
        .map(|command| {
            let kind = match command.kind {
                PathCommandKind::M => "M",
                PathCommandKind::L => "L",
                PathCommandKind::C => "C",
                PathCommandKind::Q => "Q",
                PathCommandKind::Z => "Z",
            };
            json!({"kind": kind, "values": command.values})
        })
        .collect();
    set("commands", Value::Array(commands));
    set(
        "fillRule",
        json!(match path.fill_rule {
            Some(FillRule::Evenodd) => "evenodd",
            _ => "nonzero",
        }),
    );
    // The font is E1-16's: `Placement::outlined_fonts` says which.
    if let Some(text) = &path.source_text {
        set("outlinedText", json!({"text": text}));
    }
    if let Some(generator) = &path.generator {
        set("generator", generator_value(generator, notices));
    }
}

/// A path generator in the units of S4.
fn generator_value(generator: &Generator, notices: &mut Notices<'_>) -> Value {
    let mut field = |name: &str, editor: f64, scale: f64, min: i64, max: i64| {
        notices.bounded(name, editor, scaled(editor, scale), min, max)
    };
    match generator {
        Generator::Spiral {
            turns,
            divergence,
            inner_radius,
            reverse,
        } => json!({
            "kind": "spiral",
            "turns": field("spiral generator's turns", *turns, 1000.0, 1, 1_000_000),
            "divergence": field("spiral generator's divergence", *divergence, 1000.0, 1, 100_000),
            "innerRadius": field("spiral generator's innerRadius", *inner_radius, 1000.0, 0, 1000),
            "reverse": reverse,
        }),
        Generator::Box3d {
            perspective,
            vanishing_x,
            vanishing_y,
            depth,
            second_vanishing_x,
            second_vanishing_y,
            face_fills: _,
        } => {
            // Both points, as the editor keeps both whatever the
            // perspective; a one-point box draws with the first.
            let mut point = |name: &str, x: f64, y: f64| {
                json!({
                    "x": field(&format!("box3d generator's {name}X"), x, 1000.0, -1000, 2000),
                    "y": field(&format!("box3d generator's {name}Y"), y, 1000.0, -1000, 2000),
                })
            };
            let vanishing = vec![
                point("vanishing", *vanishing_x, *vanishing_y),
                point("secondVanishing", *second_vanishing_x, *second_vanishing_y),
            ];
            json!({
                "kind": "box3d",
                "perspective": match perspective {
                    Perspective::OnePoint => "one-point",
                    Perspective::TwoPoint => "two-point",
                },
                "vanishing": vanishing,
                "depth": field("box3d generator's depth", *depth, 1000.0, 50, 2000),
            })
        }
        Generator::DipPen {
            width_mm,
            thinning,
            angle,
            mass,
            fixation,
            pressure_sensitive,
            min_width,
            max_width,
        } => {
            let mut value = Map::new();
            value.insert("kind".into(), json!("dipPen"));
            value.insert(
                "width".into(),
                json!(field(
                    "dipPen generator's widthMm",
                    *width_mm,
                    1000.0,
                    1,
                    MAX_UM
                )),
            );
            value.insert(
                "thinning".into(),
                json!(field(
                    "dipPen generator's thinning",
                    *thinning,
                    10.0,
                    0,
                    1000
                )),
            );
            value.insert(
                "angle".into(),
                json!(field(
                    "dipPen generator's angle",
                    *angle,
                    1000.0,
                    -360_000,
                    360_000
                )),
            );
            value.insert(
                "mass".into(),
                json!(field("dipPen generator's mass", *mass, 1000.0, 200, 10_000)),
            );
            value.insert(
                "fixation".into(),
                json!(field(
                    "dipPen generator's fixation",
                    *fixation,
                    1000.0,
                    -180_000,
                    180_000
                )),
            );
            value.insert(
                "pressureSensitive".into(),
                json!(*pressure_sensitive == Some(true)),
            );
            if let Some(min) = min_width {
                value.insert(
                    "minWidth".into(),
                    json!(field(
                        "dipPen generator's minWidth",
                        *min,
                        1000.0,
                        0,
                        MAX_UM
                    )),
                );
            }
            if let Some(max) = max_width {
                value.insert(
                    "maxWidth".into(),
                    json!(field(
                        "dipPen generator's maxWidth",
                        *max,
                        1000.0,
                        1,
                        MAX_UM
                    )),
                );
            }
            Value::Object(value)
        }
    }
}

/// The frame's `overflow` (row T7).
fn overflow(value: Overflow) -> &'static str {
    match value {
        Overflow::NoWrap => "no-wrap",
        Overflow::WordWrap => "word-wrap",
        Overflow::Clip => "clip",
        Overflow::ShrinkToFit => "shrink-to-fit",
        Overflow::AutoHeight => "auto-height",
    }
}

/// The frame's `verticalAlign` (row T7).
fn vertical_align(value: VerticalAlign) -> &'static str {
    match value {
        VerticalAlign::Top => "top",
        VerticalAlign::Middle => "middle",
        VerticalAlign::Bottom => "bottom",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{replacement_id, scaled, v6_ids};

    #[test]
    fn scaling_rounds_half_away_from_zero() {
        assert_eq!(scaled(1.0005, 1000.0), 1001.0);
        assert_eq!(scaled(-1.0005, 1000.0), -1001.0);
        assert_eq!(scaled(2.5, 1.0), 3.0);
        assert_eq!(scaled(-2.5, 1.0), -3.0);
        assert_eq!(scaled(12.5, 10.0), 125.0);
        assert_eq!(scaled(0.0, 1000.0), 0.0);
    }

    #[test]
    fn replacement_ids_are_unique_and_in_the_pattern() {
        let first = replacement_id("élément 1", &BTreeSet::new());
        assert_eq!(first.len(), 35);
        assert!(crate::header::is_v6_id(&first), "{first}");
        let taken = BTreeSet::from([first.clone()]);
        assert_eq!(replacement_id("élément 1", &taken), format!("{first}-2"));
        let map = v6_ids(["ok", "not ok", "ok-2"].into_iter());
        assert_eq!(map["ok"], "ok");
        assert_eq!(map["ok-2"], "ok-2");
        assert!(map["not ok"].starts_with("v5-"));
    }

    #[test]
    fn the_placement_says_where_each_element_went_and_its_outlined_font() {
        let bytes = include_bytes!("../fixtures/v5/shapes-drawn.mbs.json");
        let source = crate::read::read(bytes).unwrap();
        let mut report = crate::report::Report::default();
        let mut document =
            crate::header::map(&source, &crate::Options::default(), &mut report).unwrap();
        let placement = super::map(&source, &mut document, &mut report).unwrap();
        // Element 16, `outlined-text`, names the font resource `font-demo`;
        // E1-16 makes `outlinedText.font` from it.
        assert_eq!(
            placement.outlined_fonts,
            std::collections::BTreeMap::from([(16, "font-demo".to_owned())])
        );
        let placed = placement.elements[16].as_ref().unwrap();
        assert_eq!((placed.page, placed.id.as_str()), (0, "outlined-text"));
        let page = serde_json::to_value(&document.pages[0]).unwrap();
        assert_eq!(page["elements"][placed.index]["id"], "outlined-text");
        assert!(
            page["elements"][placed.index]["outlinedText"]
                .get("font")
                .is_none()
        );
        assert!(placement.elements.iter().all(Option::is_some));
    }
}
