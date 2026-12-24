// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rows M11, M12, M16 to M18, M20 and O7 of Appendix C: fills, strokes,
//! colours, images, resources by hash, ids and extensions. Story E1-15.
//!
//! Everything is read from the [`EditorView`](crate::EditorView) and written
//! as it printed: the label's thermal output is the truth the conversion
//! keeps (labels unchanged), so where the editor's canvas and the print
//! disagree, the print wins. The editor printed a shape in one of two ways:
//!
//! - **Drawn**: polygons, stars, paths, and the shapes whose paint the SDK
//!   cannot draw (a gradient or pattern fill, a dash, a rounded corner, a line
//!   cap) went to the printer as an SVG drawing that resvg rendered
//!   (`printsAsSvg` and `thermalSvgResource`, `engine/thermal-svg.ts:13-72`),
//!   with the editor's CSS colours. Their colours are read as resvg read
//!   them, with svgtypes at resvg's version, and keep their alpha (W4). The
//!   fill is the pattern, else the gradient, else `fillColor`, black when
//!   there is none; the stroke is `strokeColor`, black when there is none,
//!   and is drawn whenever its width is not 0. A colour svgtypes cannot read
//!   is reported with `colour.unparsed` and is what resvg made of it: black
//!   for a fill, a stop or a face, no stroke for a stroke (usvg 0.45
//!   `parser/style.rs:127-150` and `parser/paint_server.rs:275-300`). `none`
//!   is no paint and `transparent` is `#00000000`, as resvg reads them.
//! - **Native**: other rectangles, ellipses, triangles and lines went to the
//!   SDK as v5 fields (`sdk-document.ts:267-284`), their colours through
//!   `sdkColour`, which drops the alpha, and the SDK printed them opaque. So
//!   their colours are opaque here too, though the canvas showed the alpha.
//!   A colour `sdkColour` cannot read was left out of the SDK's fields, which
//!   then printed the default: a fill in black; an outline in black on an
//!   unfilled shape, and none on a filled one, because the SDK outlines a
//!   filled shape only when it names a stroke colour (`render.rs:928-935`,
//!   while the canvas strokes it in black). Each is reported with
//!   `colour.unparsed`. Their dash is solid and their cap butt, or they would
//!   have been drawn. A rectangle's join is `miter`: the SDK outlines it as a
//!   band with square outer corners (`rect`, `render.rs:1370-1385`), whatever
//!   join the editor showed. An ellipse's or triangle's join is the editor's.
//!
//! In both, a stroke whose width is 0 and that has no colour is no stroke
//! (M12), and so is a stroke the print did not draw; a line always has one,
//! as v6 requires, transparent where the print drew nothing. Barcode and QR
//! colours (M20) are the file's own `#rrggbb`, which v5 already required.
//! Gradient stops (M11) are in permille, made non-decreasing as SVG reads
//! them, with their opacity in the colour's alpha; pattern scales are in
//! permille. A gradient or pattern that never painted, on a shape that is
//! not filled or a gradient beside a pattern, is dropped with
//! `paint.unused_dropped`. A 3D box's `faceFills` go to its generator, as
//! the drawing fills each face, and its stroke is solid, as the drawing
//! stroked the faces without a dash.
//!
//! Images (M16, O7): `crop` in permille of the source (question 4), with
//! `image.crop_output_changes` when that prints other pixels than v5's
//! reading of the numbers as pixels did; `rasterHint.invert`; and the
//! image's dither as `rasterHint` only when it is the dither the editor
//! prints the whole label with ([`EditorView::print_dither`](crate::EditorView::print_dither),
//! which E1-17 writes as the profile's `raster`), otherwise dropped with
//! `image.dither_unused`.
//!
//! [`map`] writes the document's `resources` (M17) and `extensions` (M18).

use std::collections::{BTreeMap, BTreeSet};

use std::str::FromStr as _;

use base64::Engine as _;
use mb_studio_render::model::{Resource as V6Resource, StudioDocument};
use mb_studio_render::v5::limits::ProcessingLimits;
use mb_studio_render::v5::resources::normalize_with_limits;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::editor_state;
use crate::editor_view::{
    Bounds, Dither, DitherAlgorithm, Element as ViewElement, ElementKind, FillGradient,
    FillPattern, FontResource, Generator, GradientKind, ImageElement, PathCommandKind, PathElement,
    PatternKind, Shape, StrokeCap, StrokeDash, StrokeJoin,
};
use crate::js::{self, sdk_colour};
use crate::read::{Refusal, Source};
use crate::report::{Notice, NoticeCode, Report, quoted};

/// The largest length v6 allows, in micrometres.
const MAX_UM: i64 = 100_000_000;

/// The most gradient stops v6 holds.
const MAX_STOPS: usize = 32;

/// The most face fills v6 holds.
const MAX_FACES: usize = 6;

/// The longest resource name v6 allows, in characters.
const NAME_CHARACTERS: usize = 256;

/// The longest origin key v6 allows, in characters.
const ORIGIN_KEY_CHARACTERS: usize = 512;

/// The largest resource v6 allows, in bytes.
const MAX_RESOURCE_BYTES: usize = 52_428_800;

/// The origin sources v6 knows.
const ORIGIN_SOURCES: &[&str] = &["browser", "drive", "library", "external", "team"];

/// The three extensions the editor writes, which become ordinary fields
/// (W14): the editor state, the print dither and the image inversion.
const MAPPED_EXTENSIONS: &[&str] = &[
    editor_state::KEY,
    "makersbrain.render:dither",
    "makersbrain.render:images",
];

/// Opaque black, the default colour of v5 and of SVG fills.
const BLACK: &str = "#000000";

/// No colour at all: what prints where the print drew nothing.
const TRANSPARENT: &str = "#00000000";

/// The notices of one element.
struct Notices<'r> {
    report: &'r mut Report,
    element: usize,
}

impl Notices<'_> {
    fn push(&mut self, code: NoticeCode, message: String) {
        self.report
            .push(Notice::element(code, 0, self.element, message));
    }

    /// `colour.unparsed` for the colour `value` of `field`, which `reader`
    /// (`sdkColour` for a shape the SDK printed, resvg for a drawing) could
    /// not read, with what it is now.
    fn unparsed(&mut self, field: &str, value: &str, reader: &str, outcome: &str) {
        self.push(
            NoticeCode::ColourUnparsed,
            format!(
                "The {field} {} is not a colour {reader} reads; {outcome}.",
                quoted(value)
            ),
        );
    }
}

/// Who read a drawing's colours.
const RESVG: &str = "resvg";

/// Who read the colours of a shape the SDK printed.
const SDK_COLOUR: &str = "sdkColour";

/// Whether a drawing's paint fills or strokes, which decides what resvg
/// does with a paint it cannot read or one that inherits.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    Fill,
    Stroke,
}

/// A drawing's paint as resvg read it.
enum SvgPaint {
    /// A colour, `#rrggbb` or `#rrggbbaa`.
    Colour(String),
    /// No paint.
    Nothing,
    /// A value svgtypes cannot read: black for a fill, nothing for a stroke.
    Unparsed,
}

/// A paint of the drawing as usvg reads its `fill` or `stroke` attribute
/// (`convert_paint`, `parser/style.rs:127-150`): a colour with its alpha;
/// `none`, a context paint, or an `inherit` the drawing's root does not set
/// for a stroke, as nothing; `currentColor`, with no `color` in the
/// drawing, or an `inherit` for a fill, as black; a `url()`, which names
/// nothing in the drawing, as its fallback. Only an attribute that is
/// exactly `inherit` inherits (`parser/svgtree/parse.rs:429`); one that
/// svgtypes reads as `inherit` only after trimming it, such as ` inherit`,
/// reaches `convert_paint`, which draws nothing for it.
fn svg_paint(text: &str, usage: Use) -> SvgPaint {
    match svgtypes::Paint::from_str(text) {
        Ok(svgtypes::Paint::Color(colour)) => SvgPaint::Colour(svg_colour(colour, 1.0)),
        Ok(svgtypes::Paint::CurrentColor) => SvgPaint::Colour(BLACK.to_owned()),
        Ok(svgtypes::Paint::Inherit) => match usage {
            Use::Fill if text == "inherit" => SvgPaint::Colour(BLACK.to_owned()),
            Use::Fill | Use::Stroke => SvgPaint::Nothing,
        },
        Ok(svgtypes::Paint::FuncIRI(_, fallback)) => match fallback {
            Some(svgtypes::PaintFallback::Color(colour)) => {
                SvgPaint::Colour(svg_colour(colour, 1.0))
            }
            Some(svgtypes::PaintFallback::CurrentColor) => SvgPaint::Colour(BLACK.to_owned()),
            Some(svgtypes::PaintFallback::None) | None => SvgPaint::Nothing,
        },
        Ok(
            svgtypes::Paint::None | svgtypes::Paint::ContextFill | svgtypes::Paint::ContextStroke,
        ) => SvgPaint::Nothing,
        Err(_) => SvgPaint::Unparsed,
    }
}

/// An svgtypes colour as v6 writes it, its alpha times `opacity`: `#rrggbb`
/// when opaque, `#rrggbbaa` otherwise.
fn svg_colour(colour: svgtypes::Color, opacity: f64) -> String {
    // 0 to 255 after the clamp.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let alpha = (f64::from(colour.alpha) * opacity.clamp(0.0, 1.0)).round() as u8;
    let rgb = format!("#{:02x}{:02x}{:02x}", colour.red, colour.green, colour.blue);
    if alpha == 255 {
        rgb
    } else {
        format!("{rgb}{alpha:02x}")
    }
}

/// Whether `text` is `#rrggbb`.
fn is_hex(text: &str) -> bool {
    text.len() == 7
        && text.starts_with('#')
        && text[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// A whole number as an `i64`, saturating far outside every v6 range.
fn whole(value: f64) -> i64 {
    // Saturating: every v6 range lies well inside i64.
    #[allow(clippy::cast_possible_truncation)]
    let whole = value as i64;
    whole
}

/// The paint fields of a shape or path, as the editor holds them.
struct Painted<'a> {
    filled: bool,
    fill_color: Option<&'a str>,
    stroke_color: Option<&'a str>,
    stroke_width: f64,
    dash: Option<StrokeDash>,
    cap: Option<StrokeCap>,
    join: Option<StrokeJoin>,
    gradient: Option<&'a FillGradient>,
    pattern: Option<&'a FillPattern>,
}

impl<'a> Painted<'a> {
    fn shape(shape: &'a Shape) -> Self {
        Self {
            filled: shape.filled,
            fill_color: shape.fill_color.as_deref(),
            stroke_color: shape.stroke_color.as_deref(),
            stroke_width: shape.stroke_width,
            dash: shape.stroke_dash,
            cap: shape.stroke_cap,
            join: shape.stroke_join,
            gradient: shape.fill_gradient.as_ref(),
            pattern: shape.fill_pattern.as_ref(),
        }
    }

    fn path(path: &'a PathElement) -> Self {
        Self {
            filled: path.filled,
            fill_color: path.fill_color.as_deref(),
            stroke_color: path.stroke_color.as_deref(),
            stroke_width: path.stroke_width,
            dash: path.stroke_dash,
            cap: path.stroke_cap,
            join: path.stroke_join,
            gradient: path.fill_gradient.as_ref(),
            pattern: path.fill_pattern.as_ref(),
        }
    }

    /// A gradient the drawing uses: one with at least two stops.
    fn gradient(&self) -> Option<&'a FillGradient> {
        self.gradient.filter(|gradient| gradient.stops.len() >= 2)
    }
}

/// The editor's `printsAsSvg` (`engine/thermal-svg.ts:13-23`): whether the
/// element printed as an SVG drawing rather than as an SDK shape.
fn drawn(element: &ViewElement) -> bool {
    let (shape, rectangle, line) = match &element.kind {
        ElementKind::Polygon(_) | ElementKind::Star(_) | ElementKind::Path(_) => return true,
        ElementKind::Rectangle(shape) => (shape, true, false),
        ElementKind::Line(shape) => (shape, false, true),
        ElementKind::Ellipse(shape) | ElementKind::Triangle(shape) => (shape, false, false),
        _ => return false,
    };
    let painted = Painted::shape(shape);
    (shape.filled && (shape.fill_pattern.is_some() || painted.gradient().is_some()))
        || shape
            .stroke_dash
            .is_some_and(|dash| dash != StrokeDash::Solid)
        || (rectangle && shape.corner_radius.unwrap_or(0.0) > 0.0)
        || (line && shape.stroke_cap.is_some_and(|cap| cap != StrokeCap::Butt))
}

/// Writes the paint fields of one element into its v6 `value`, as `pages`
/// builds it: `fill`, `stroke`, `color`, a 3D box's `faceFills`, and an
/// image's `crop` and `rasterHint`. `index` is the element's index in the v5
/// file, for the report.
///
/// # Errors
///
/// [`Refusal::NotRepresentable`] for a gradient with more stops than v6
/// holds, or a 3D box with more filled faces than v6 holds: either prints
/// differently with fewer.
pub(crate) fn element(
    source: &Source<'_>,
    element: &ViewElement,
    index: usize,
    value: &mut Value,
    report: &mut Report,
) -> Result<(), Refusal> {
    let value = value
        .as_object_mut()
        .expect("pages writes each element as an object");
    let mut notices = Notices {
        report,
        element: index,
    };
    let drawn = drawn(element);
    match &element.kind {
        ElementKind::Line(shape) => {
            let painted = Painted::shape(shape);
            unused_paint(&painted, &mut notices);
            let stroke = if drawn {
                drawn_stroke(&painted, true, &mut notices)
            } else {
                native_stroke(&painted, Outline::Line, &mut notices)
            };
            value.insert("stroke".into(), stroke.expect("a line always has a stroke"));
        }
        ElementKind::Rectangle(shape) => shape_paint(
            &Painted::shape(shape),
            (!drawn).then_some(Outline::Rectangle),
            &element.id,
            value,
            &mut notices,
        )?,
        ElementKind::Ellipse(shape)
        | ElementKind::Triangle(shape)
        | ElementKind::Polygon(shape)
        | ElementKind::Star(shape) => shape_paint(
            &Painted::shape(shape),
            (!drawn).then_some(Outline::Shape),
            &element.id,
            value,
            &mut notices,
        )?,
        ElementKind::Path(path) => {
            let painted = Painted::path(path);
            shape_paint(&painted, None, &element.id, value, &mut notices)?;
            face_fills(path, &element.id, value, &mut notices)?;
        }
        ElementKind::Barcode(barcode) => code_colour(barcode.color.as_deref(), value, &mut notices),
        ElementKind::Qr(qr) => code_colour(qr.color.as_deref(), value, &mut notices),
        ElementKind::Image(image) => {
            if let Some(crop) = &image.crop {
                value.insert("crop".into(), image_crop(source, image, crop, &mut notices));
            }
            if let Some(hint) = raster_hint(image, source.view.print_dither, &mut notices) {
                value.insert("rasterHint".into(), hint);
            }
        }
        ElementKind::Text(_) | ElementKind::Svg(_) | ElementKind::Group(_) => {}
    }
    Ok(())
}

/// How the SDK outlined a shape it printed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Outline {
    /// A line, always stroked.
    Line,
    /// A rectangle, outlined as a band with square outer corners.
    Rectangle,
    /// An ellipse or triangle.
    Shape,
}

/// `paint.unused_dropped` for a gradient or pattern that never painted: on
/// a shape that is not filled, or a gradient beside the pattern that fills
/// the shape (`thermalSvgResource`, `thermal-svg.ts:27-33`). A gradient of
/// fewer than two stops paints nothing anywhere and is dropped silently, as
/// are settings no paint has (a radial gradient's angle, an unfilled
/// shape's `fillColor`).
fn unused_paint(painted: &Painted<'_>, notices: &mut Notices<'_>) {
    let gradient = painted.gradient().is_some();
    let pattern = painted.pattern.is_some();
    if !painted.filled {
        for (unused, what) in [(pattern, "pattern"), (gradient, "gradient")] {
            if unused {
                notices.push(
                    NoticeCode::PaintUnusedDropped,
                    format!(
                        "The fill {what} never printed, as the shape is not filled; it is \
                         dropped."
                    ),
                );
            }
        }
    } else if pattern && gradient {
        notices.push(
            NoticeCode::PaintUnusedDropped,
            "The fill gradient never printed, as the shape's pattern fills it; it is dropped."
                .to_owned(),
        );
    }
}

/// `fill` and `stroke` of a shape or path: native, as the SDK outlined it,
/// or drawn when `native` is `None`.
fn shape_paint(
    painted: &Painted<'_>,
    native: Option<Outline>,
    id: &str,
    value: &mut Map<String, Value>,
    notices: &mut Notices<'_>,
) -> Result<(), Refusal> {
    unused_paint(painted, notices);
    let (fill, stroke) = match native {
        Some(outline) => (
            native_fill(painted, notices),
            native_stroke(painted, outline, notices),
        ),
        None => (
            drawn_fill(painted, id, notices)?,
            drawn_stroke(painted, false, notices),
        ),
    };
    if let Some(fill) = fill {
        value.insert("fill".into(), fill);
    }
    if let Some(stroke) = stroke {
        value.insert("stroke".into(), stroke);
    }
    Ok(())
}

/// A solid paint.
fn solid(colour: &str) -> Value {
    json!({"type": "solid", "color": colour})
}

/// The fill of a shape the SDK printed: `fillColor` through `sdkColour`
/// when it is filled, black when it names no colour v5 reads.
fn native_fill(painted: &Painted<'_>, notices: &mut Notices<'_>) -> Option<Value> {
    if !painted.filled {
        return None;
    }
    let colour = match painted.fill_color {
        None => BLACK.to_owned(),
        Some(text) => sdk_colour(text)
            .filter(|hex| is_hex(hex))
            .unwrap_or_else(|| {
                notices.unparsed(
                    "fill colour",
                    text,
                    SDK_COLOUR,
                    "the shape is filled in black, as v5 printed it",
                );
                BLACK.to_owned()
            }),
    };
    Some(solid(&colour))
}

/// A colour of the drawing used as a fill: what resvg filled with, black
/// for a value it cannot read (reported for `field`), transparent for no
/// paint.
fn drawn_fill_colour(text: &str, field: &str, notices: &mut Notices<'_>) -> String {
    match svg_paint(text, Use::Fill) {
        SvgPaint::Colour(colour) => colour,
        SvgPaint::Nothing => TRANSPARENT.to_owned(),
        SvgPaint::Unparsed => {
            notices.unparsed(
                field,
                text,
                RESVG,
                "it is black, as the printed drawing filled it",
            );
            BLACK.to_owned()
        }
    }
}

/// The fill of a shape the editor drew: the pattern, else the gradient,
/// else `fillColor` (`fillColor ?? 'black'`) as resvg read it.
fn drawn_fill(
    painted: &Painted<'_>,
    id: &str,
    notices: &mut Notices<'_>,
) -> Result<Option<Value>, Refusal> {
    if !painted.filled {
        return Ok(None);
    }
    if let Some(pattern) = painted.pattern {
        return Ok(Some(pattern_paint(pattern, notices)));
    }
    if let Some(gradient) = painted.gradient() {
        return gradient_paint(gradient, id, notices).map(Some);
    }
    let text = painted.fill_color.unwrap_or("black");
    Ok(match svg_paint(text, Use::Fill) {
        SvgPaint::Colour(colour) => Some(solid(&colour)),
        SvgPaint::Nothing => None,
        SvgPaint::Unparsed => {
            notices.unparsed(
                "fill colour",
                text,
                RESVG,
                "the shape is filled in black, as the printed drawing filled it",
            );
            Some(solid(BLACK))
        }
    })
}

/// A gradient: stops in permille, non-decreasing as SVG reads them, each
/// colour as usvg reads `stop-color` (`convert_stops`,
/// `parser/paint_server.rs:275-300`) with the stop's opacity in its alpha;
/// a linear gradient's angle in millidegrees, as the drawing rotates it
/// (`thermal-svg.ts:62-67`).
fn gradient_paint(
    gradient: &FillGradient,
    id: &str,
    notices: &mut Notices<'_>,
) -> Result<Value, Refusal> {
    if gradient.stops.len() > MAX_STOPS {
        return Err(Refusal::NotRepresentable(format!(
            "the gradient of the element {} has {} stops, more than the {MAX_STOPS} v6 holds",
            quoted(id),
            gradient.stops.len()
        )));
    }
    let mut previous = 0;
    let stops: Vec<Value> = gradient
        .stops
        .iter()
        .enumerate()
        .map(|(number, stop)| {
            let offset = whole(js::mm(stop.offset.clamp(0.0, 1.0))).max(previous);
            previous = offset;
            // `currentColor`, with no `color` in the drawing, is black.
            let colour = if stop.color == "currentColor" {
                svgtypes::Color::black()
            } else {
                svgtypes::Color::from_str(&stop.color).unwrap_or_else(|_| {
                    notices.unparsed(
                        &format!("colour of gradient stop {number}"),
                        &stop.color,
                        RESVG,
                        "the stop is black, as the printed drawing made it",
                    );
                    svgtypes::Color::black()
                })
            };
            json!({
                "offset": offset,
                "color": svg_colour(colour, stop.opacity.unwrap_or(1.0)),
            })
        })
        .collect();
    Ok(match gradient.kind {
        GradientKind::Linear => {
            // One turn more or less draws the same: kept inside the v6 range.
            let angle = whole(js::round(gradient.angle * 1000.0)) % 360_000;
            json!({"type": "linear", "angle": angle, "stops": stops})
        }
        GradientKind::Radial => json!({"type": "radial", "stops": stops}),
    })
}

/// A pattern: its colours as resvg read them, the scale in permille of the
/// pattern's size, clamped from 0.5 to 20 as the drawing clamps it
/// (`thermal-svg.ts:121-133`). The background and the dots are filled; the
/// lines of a diagonal or grid pattern are stroked with the foreground, so a
/// foreground resvg cannot read leaves them out.
fn pattern_paint(pattern: &FillPattern, notices: &mut Notices<'_>) -> Value {
    let background = drawn_fill_colour(&pattern.background, "pattern background", notices);
    let foreground = match pattern.kind {
        PatternKind::Dots => drawn_fill_colour(&pattern.foreground, "pattern foreground", notices),
        PatternKind::Diagonal | PatternKind::Grid => {
            match svg_paint(&pattern.foreground, Use::Stroke) {
                SvgPaint::Colour(colour) => colour,
                SvgPaint::Nothing => TRANSPARENT.to_owned(),
                SvgPaint::Unparsed => {
                    notices.unparsed(
                        "pattern foreground",
                        &pattern.foreground,
                        RESVG,
                        "it is transparent, as the printed drawing left the lines out",
                    );
                    TRANSPARENT.to_owned()
                }
            }
        }
    };
    json!({
        "type": "pattern",
        "pattern": match pattern.kind {
            PatternKind::Dots => "dots",
            PatternKind::Diagonal => "diagonal",
            PatternKind::Grid => "grid",
        },
        "foreground": foreground,
        "background": background,
        "scale": whole(js::mm(pattern.scale.clamp(0.5, 20.0))),
    })
}

/// The stroke width in micrometres, at least 0, and clamped to the v6 range
/// with `generator.clamped` as `pages` clamps decorative lengths.
fn stroke_width(painted: &Painted<'_>, notices: &mut Notices<'_>) -> i64 {
    let width = whole(js::mm(painted.stroke_width.max(0.0)));
    if width > MAX_UM {
        notices.push(
            NoticeCode::GeneratorClamped,
            format!(
                "The strokeWidth is {width} micrometres, outside the v6 range 0 to {MAX_UM}; it is \
                 clamped to {MAX_UM}."
            ),
        );
    }
    width.min(MAX_UM)
}

/// A stroke with this width and colour and the editor's dash, cap and join.
fn stroke_value(painted: &Painted<'_>, width: i64, colour: &str) -> Value {
    json!({
        "width": width,
        "paint": solid(colour),
        "dash": match painted.dash.unwrap_or(StrokeDash::Solid) {
            StrokeDash::Solid => "solid",
            StrokeDash::Dashed => "dashed",
            StrokeDash::Dotted => "dotted",
        },
        "cap": match painted.cap.unwrap_or(StrokeCap::Butt) {
            StrokeCap::Butt => "butt",
            StrokeCap::Round => "round",
            StrokeCap::Square => "square",
        },
        "join": match painted.join.unwrap_or(StrokeJoin::Miter) {
            StrokeJoin::Miter => "miter",
            StrokeJoin::Round => "round",
            StrokeJoin::Bevel => "bevel",
        },
    })
}

/// The stroke of a shape the SDK printed (`render.rs:928-939`): a line's
/// always; another shape's when its width is not 0 or it names a colour,
/// and, when it is filled, only when it names a colour v5 reads, as the SDK
/// outlines a filled shape only then. A rectangle's join is `miter`, the
/// square corners of the SDK's band (`rect`, `render.rs:1370-1385`).
fn native_stroke(
    painted: &Painted<'_>,
    outline: Outline,
    notices: &mut Notices<'_>,
) -> Option<Value> {
    let line = outline == Outline::Line;
    let width = stroke_width(painted, notices);
    let colour = painted
        .stroke_color
        .map(|text| (text, sdk_colour(text).filter(|hex| is_hex(hex))));
    let named = matches!(colour, Some((_, Some(_))));
    if let Some((text, None)) = colour {
        let outcome = if line || !painted.filled {
            "it is black, as v5 printed it"
        } else {
            "the shape is filled, so v5 printed it without an outline, and it has no stroke"
        };
        notices.unparsed("stroke colour", text, SDK_COLOUR, outcome);
    }
    if !line && ((painted.filled && !named) || (width == 0 && !named)) {
        return None;
    }
    let colour = match colour {
        Some((_, Some(hex))) => hex,
        _ => BLACK.to_owned(),
    };
    let mut stroke = stroke_value(painted, width, &colour);
    if outline == Outline::Rectangle {
        stroke["join"] = json!("miter");
    }
    Some(stroke)
}

/// The stroke of a shape the editor drew: `strokeColor ?? 'black'` as resvg
/// read it, drawn when its width is not 0 or it names a colour. A line
/// keeps a transparent stroke where the drawing had none.
fn drawn_stroke(painted: &Painted<'_>, line: bool, notices: &mut Notices<'_>) -> Option<Value> {
    let width = stroke_width(painted, notices);
    let text = painted.stroke_color.unwrap_or("black");
    let colour = match svg_paint(text, Use::Stroke) {
        SvgPaint::Colour(colour) => Some(colour),
        SvgPaint::Nothing => None,
        SvgPaint::Unparsed => {
            notices.unparsed(
                "stroke colour",
                text,
                RESVG,
                if line {
                    "the line is transparent, as the printed drawing left it out"
                } else {
                    "it has no stroke, as the printed drawing had none"
                },
            );
            None
        }
    };
    match colour {
        None if line => Some(stroke_value(painted, width, TRANSPARENT)),
        None => None,
        Some(_) if !line && width == 0 && painted.stroke_color.is_none() => None,
        Some(colour) => Some(stroke_value(painted, width, &colour)),
    }
}

/// A 3D box's `faceFills`, which the drawing fills each subpath with
/// (`thermal-svg.ts:37-57`): each colour as resvg read it, `none` as
/// transparent. Entries past the path's subpaths never printed; past the
/// six v6 holds, they are left out when the path has no more than six
/// subpaths, and the file is refused otherwise. The drawing stroked the
/// faces without a dash, so the stroke is solid.
fn face_fills(
    path: &PathElement,
    id: &str,
    value: &mut Map<String, Value>,
    notices: &mut Notices<'_>,
) -> Result<(), Refusal> {
    let Some(Generator::Box3d {
        face_fills: Some(fills),
        ..
    }) = &path.generator
    else {
        return Ok(());
    };
    if fills.is_empty() {
        return Ok(());
    }
    // `pathSubpaths` (`canvas-geometry.ts:86-98`): a new one at each M but a
    // first.
    let mut subpaths = 0;
    for (number, command) in path.commands.iter().enumerate() {
        if number == 0 || command.kind == PathCommandKind::M {
            subpaths += 1;
        }
    }
    let used = fills.len().min(subpaths.max(MAX_FACES));
    if used > MAX_FACES {
        return Err(Refusal::NotRepresentable(format!(
            "the 3D box {} fills {used} faces, more than the {MAX_FACES} v6 holds",
            quoted(id)
        )));
    }
    let colours: Vec<Value> = fills[..used]
        .iter()
        .enumerate()
        .map(|(number, text)| {
            json!(drawn_fill_colour(
                text,
                &format!("fill of face {number}"),
                notices
            ))
        })
        .collect();
    if let Some(Value::Object(generator)) = value.get_mut("generator") {
        generator.insert("faceFills".into(), Value::Array(colours));
    }
    if let Some(Value::Object(stroke)) = value.get_mut("stroke") {
        stroke.insert("dash".into(), json!("solid"));
    }
    Ok(())
}

/// A barcode's or QR code's `color` (M20): the file's `#rrggbb`, which the
/// SDK printed black when dark and not at all when light, as the editor's
/// drawing of a fitted QR code did too.
fn code_colour(colour: Option<&str>, value: &mut Map<String, Value>, notices: &mut Notices<'_>) {
    let Some(colour) = colour else {
        return;
    };
    if is_hex(colour) {
        value.insert("color".into(), json!(colour.to_ascii_lowercase()));
    } else {
        // v5's `validate` refuses such a colour, so no file the converter
        // reads has one.
        notices.unparsed(
            "colour",
            colour,
            SDK_COLOUR,
            "it is left out, so the code prints black",
        );
    }
}

/// An image's crop in permille of the source (question 4), with
/// `image.crop_output_changes` when that shows other pixels than v5 showed:
/// v5 read the same numbers as pixels (`crop_source`, `render.rs:1278-1294`).
fn image_crop(
    source: &Source<'_>,
    image: &ImageElement,
    crop: &Bounds,
    notices: &mut Notices<'_>,
) -> Value {
    // The file's own numbers: the view holds them divided by 1000.
    let file = [crop.x, crop.y, crop.width, crop.height].map(|value| whole(js::mm(value)));
    let v6 = [
        file[0].clamp(0, 1000),
        file[1].clamp(0, 1000),
        file[2].clamp(1, 1000),
        file[3].clamp(1, 1000),
    ];
    let size = source
        .document
        .resources
        .iter()
        .find(|resource| resource.id == image.resource_id)
        .and_then(|resource| normalize_with_limits(resource, &ProcessingLimits::default()).ok())
        .map(|raster| (raster.width, raster.height));
    let crop_text = format!(
        "x {}, y {}, width {}, height {}",
        file[0], file[1], file[2], file[3]
    );
    match size {
        Some((width, height)) => {
            let changes = axis_changes(file[0], file[2], v6[0], v6[2], width)
                || axis_changes(file[1], file[3], v6[1], v6[3], height);
            if changes {
                notices.push(
                    NoticeCode::ImageCropOutputChanges,
                    format!(
                        "The crop is {crop_text}, which v6 reads as permille of the image, as the \
                         editor shows it, and v5 printed as pixels; the image is {width} by \
                         {height} pixels, so it now prints another part of it (question 4)."
                    ),
                );
            }
        }
        None => notices.push(
            NoticeCode::ImageCropOutputChanges,
            format!(
                "The crop is {crop_text}, which v6 reads as permille of the image, as the editor \
                 shows it; the SDK cannot decode the image, so v5 did not print it (question 4)."
            ),
        ),
    }
    json!({"x": v6[0], "y": v6[1], "width": v6[2], "height": v6[3]})
}

/// Whether one axis of a crop shows other source pixels in v6 than in v5:
/// v5 took `start` and `size` as pixels, clamped to the image as
/// `crop_source` clamps them; v6 takes them as permille of `pixels`.
fn axis_changes(start: i64, size: i64, start6: i64, size6: i64, pixels: u32) -> bool {
    let pixels = i64::from(pixels);
    let from = start.clamp(0, pixels);
    let length = size.max(1).min(pixels - from);
    if length <= 0 {
        // v5 refused to print it.
        return true;
    }
    // In thousandths of a pixel, to compare exactly.
    let from6 = start6 * pixels;
    let to6 = ((start6 + size6) * pixels).min(pixels * 1000);
    from * 1000 != from6 || (from + length) * 1000 != to6
}

/// `rasterHint`: `invert` when the image is inverted, and its dither when it
/// is the one the label printed with (O7); any other dither never printed in
/// v5, which dithered the whole label with one setting, and is dropped with
/// `image.dither_unused`.
fn raster_hint(image: &ImageElement, printed: Dither, notices: &mut Notices<'_>) -> Option<Value> {
    let mut hint = Map::new();
    match image.dither {
        Some(dither) if dither == printed => {
            hint.insert("dither".into(), json!(algorithm_name(dither.algorithm)));
            hint.insert("threshold".into(), json!(dither.threshold));
        }
        Some(dither) => notices.push(
            NoticeCode::ImageDitherUnused,
            format!(
                "The image's dither, {} with threshold {}, never printed: v5 prints the whole \
                 label with one dither, {} with threshold {} here, which the output profile \
                 keeps. It is dropped.",
                algorithm_name(dither.algorithm),
                dither.threshold,
                algorithm_name(printed.algorithm),
                printed.threshold
            ),
        ),
        None => {}
    }
    if image.invert {
        hint.insert("invert".into(), json!(true));
    }
    (!hint.is_empty()).then_some(Value::Object(hint))
}

/// A dither algorithm as v6 names it.
fn algorithm_name(algorithm: DitherAlgorithm) -> &'static str {
    match algorithm {
        DitherAlgorithm::Auto => "auto",
        DitherAlgorithm::Threshold => "threshold",
        DitherAlgorithm::Bayer => "bayer",
        DitherAlgorithm::FloydSteinberg => "floyd-steinberg",
        DitherAlgorithm::Atkinson => "atkinson",
    }
}

/// One resource the editor holds, before resources with the same bytes are
/// merged.
struct Held<'a> {
    /// Its v5 id.
    id: &'a str,
    name: &'a str,
    /// The media types it may be written with, the first that v6 can hold.
    media_types: Vec<&'a str>,
    origin: Option<(&'a str, &'a str)>,
    bytes: Vec<u8>,
}

/// The bytes the editor prints a font of its state with: its `data`, as the
/// SDK decodes a resource (`Resource::decoded_bytes`); `None` when they do
/// not decode or are empty. `text` names the font by their SHA-256.
pub(crate) fn state_font_bytes(font: &FontResource) -> Option<Vec<u8>> {
    mb_studio_render::v5::document::Resource {
        id: font.id.clone(),
        media_type: font.mime_type.clone(),
        sha256: String::new(),
        data_base64: font.data.clone(),
    }
    .decoded_bytes()
    .filter(|bytes| !bytes.is_empty())
}

/// Maps the document's `resources` (M17) and `extensions` (M18) from
/// `source` into `document`, reporting to `report`.
///
/// # Errors
///
/// [`Refusal::NotRepresentable`] for a resource v6 cannot hold: an empty
/// one, or a media type outside the schema's pattern.
pub(crate) fn map(
    source: &Source<'_>,
    document: &mut StudioDocument,
    report: &mut Report,
) -> Result<(), Refusal> {
    document.resources = resources(source, report)?;
    document.extensions = serde_json::from_value(Value::Object(extensions(source, report)))
        .expect("v5 extension keys match the v6 pattern");
    Ok(())
}

/// The resources, keyed by the SHA-256 of their bytes (W6): every resource
/// the editor holds, in the order it writes them (`sdk-document.ts:213-217`),
/// its resources then its fonts, and every other resource of the file that
/// an element names. A font of the editor state is the bytes the state
/// holds, which the editor printed and saved (`sdk-document.ts:215` and
/// `:597-599`), or the file's when those do not decode. Resources with the
/// same bytes are one, with the name, media type and origin of the first
/// (`resource.merged`); an origin v6 cannot hold is dropped
/// (`resource.origin_dropped`).
fn resources(source: &Source<'_>, report: &mut Report) -> Result<Vec<V6Resource>, Refusal> {
    let view = &source.view;
    let file: BTreeMap<&str, &mb_studio_render::v5::document::Resource> = source
        .document
        .resources
        .iter()
        .map(|resource| (resource.id.as_str(), resource))
        .collect();
    let decoded = |id: &str| file.get(id).and_then(|resource| resource.decoded_bytes());
    let mut held: Vec<Held<'_>> = Vec::new();
    for resource in &view.resources {
        if let Some(bytes) = decoded(&resource.id) {
            held.push(Held {
                id: &resource.id,
                name: &resource.name,
                media_types: vec![&resource.mime_type],
                origin: resource
                    .origin
                    .as_ref()
                    .map(|origin| (origin.key.as_str(), origin.source.as_str())),
                bytes,
            });
        }
    }
    for font in &view.fonts {
        let origin = font
            .origin
            .as_ref()
            .map(|origin| (origin.key.as_str(), origin.source.as_str()));
        // The state's media type, or the file's when v6 cannot hold it.
        let mut media_types = vec![font.mime_type.as_str()];
        media_types.extend(
            file.get(font.id.as_str())
                .map(|item| item.media_type.as_str()),
        );
        if let Some(bytes) = state_font_bytes(font).or_else(|| decoded(&font.id)) {
            held.push(Held {
                id: &font.id,
                name: &font.name,
                media_types,
                origin,
                bytes,
            });
        }
    }
    // A resource the view leaves out but an element still shows, such as the
    // drawing of a shape read back from its fallback that an SVG element
    // also shows.
    for element in &view.elements {
        let id = match &element.kind {
            ElementKind::Image(image) => &image.resource_id,
            ElementKind::Svg(svg) => &svg.resource_id,
            _ => continue,
        };
        if held.iter().all(|item| item.id != id.as_str())
            && let (Some(resource), Some(bytes)) = (file.get(id.as_str()), decoded(id))
        {
            held.push(Held {
                id: &resource.id,
                name: &resource.id,
                media_types: vec![&resource.media_type],
                origin: None,
                bytes,
            });
        }
    }

    let mut written: Vec<V6Resource> = Vec::new();
    // The v5 ids each hash holds so far, and the first of them.
    let mut ids: BTreeMap<String, (String, BTreeSet<String>)> = BTreeMap::new();
    for item in held {
        let sha256 = hex(&Sha256::digest(&item.bytes));
        if let Some((first, merged)) = ids.get_mut(&sha256) {
            if merged.insert(item.id.to_owned()) {
                report.push(Notice::document(
                    NoticeCode::ResourceMerged,
                    format!(
                        "The resources {} and {} hold the same bytes; they are one resource, \
                         {sha256}, with the name and origin of {}.",
                        quoted(first),
                        quoted(item.id),
                        quoted(first)
                    ),
                ));
            }
            continue;
        }
        ids.insert(
            sha256.clone(),
            (item.id.to_owned(), BTreeSet::from([item.id.to_owned()])),
        );
        written.push(resource(&item, sha256, report)?);
    }
    Ok(written)
}

/// One v6 resource.
fn resource(item: &Held<'_>, sha256: String, report: &mut Report) -> Result<V6Resource, Refusal> {
    if item.bytes.is_empty() || item.bytes.len() > MAX_RESOURCE_BYTES {
        return Err(Refusal::NotRepresentable(format!(
            "the resource {} holds {} bytes, and a v6 resource holds 1 to {MAX_RESOURCE_BYTES}",
            quoted(item.id),
            item.bytes.len()
        )));
    }
    let Some(media_type) = item
        .media_types
        .iter()
        .map(|media_type| media_type.to_ascii_lowercase())
        .find(|media_type| is_media_type(media_type))
    else {
        return Err(Refusal::NotRepresentable(format!(
            "the resource {} has the media type {}, which v6 cannot hold",
            quoted(item.id),
            quoted(item.media_types[0])
        )));
    };
    let mut value = Map::new();
    value.insert("sha256".into(), json!(sha256));
    value.insert("mediaType".into(), json!(media_type));
    value.insert("byteLength".into(), json!(item.bytes.len()));
    // Characters are code points, as the schema's maxLength counts them.
    let characters = item.name.chars().count();
    if characters > NAME_CHARACTERS {
        report.push(Notice::document(
            NoticeCode::ResourceNameCut,
            format!(
                "The name of the resource {} has {characters} characters; the first \
                 {NAME_CHARACTERS} are kept.",
                quoted(item.id)
            ),
        ));
    }
    let name: String = item.name.chars().take(NAME_CHARACTERS).collect();
    value.insert("name".into(), json!(name));
    if let Some((key, source)) = item.origin {
        let key = portable_key(key);
        let key = key.as_str();
        let reason = if !ORIGIN_SOURCES.contains(&source) {
            Some(format!(
                "its source {} is not one v6 knows (browser, drive, library, external or team)",
                quoted(source)
            ))
        } else if key.chars().count() > ORIGIN_KEY_CHARACTERS {
            Some(format!(
                "its key has {} characters, more than the {ORIGIN_KEY_CHARACTERS} v6 holds",
                key.chars().count()
            ))
        } else {
            None
        };
        match reason {
            Some(reason) => report.push(Notice::document(
                NoticeCode::ResourceOriginDropped,
                format!(
                    "The origin of the resource {} is dropped: {reason}.",
                    quoted(item.id)
                ),
            )),
            None => {
                value.insert("origin".into(), json!({"key": key, "source": source}));
            }
        }
    }
    value.insert(
        "dataBase64".into(),
        json!(base64::engine::general_purpose::STANDARD.encode(&item.bytes)),
    );
    Ok(serde_json::from_value(Value::Object(value))
        .expect("the converter writes a resource the generated types read"))
}

/// An origin key as the editor saves it (`portableOrigin`,
/// `core/resources.ts:13-20`): the account part of `source:account:item`
/// left empty, so a key that names an account reads `source::item`.
fn portable_key(key: &str) -> String {
    if let Some(first) = key.find(':')
        && let Some(second) = key[first + 1..].find(':').map(|at| first + 1 + at)
        && second != first + 1
    {
        return format!("{}{}", &key[..=first], &key[second..]);
    }
    key.to_owned()
}

/// Whether `text` matches the schema's media type pattern
/// `^[a-z0-9.+-]+/[a-z0-9.+-]+$`.
fn is_media_type(text: &str) -> bool {
    let part = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'+' | b'-'))
    };
    text.split_once('/')
        .is_some_and(|(kind, subtype)| part(kind) && part(subtype))
}

/// Lower-case hex of `bytes`.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The extensions (M18, W14): other programs' kept as the file holds them,
/// the editor's three dropped now that their content is mapped, and any
/// other key of the reserved `makersbrain` namespace dropped with
/// `extension.dropped`. v5's `validate` already required every key to match
/// the v6 pattern `namespace:name`, so no key needs replacing.
fn extensions(source: &Source<'_>, report: &mut Report) -> Map<String, Value> {
    let mut kept = Map::new();
    for (key, value) in source
        .view
        .extensions
        .iter()
        .flat_map(|object| object.iter())
    {
        if MAPPED_EXTENSIONS.contains(&key) {
            continue;
        }
        if key.starts_with("makersbrain.") || key.starts_with("makersbrain:") {
            report.push(Notice::document(
                NoticeCode::ExtensionDropped,
                format!(
                    "The extension {} is in the makersbrain namespace, which v6 reserves for \
                     Studio's own fields; Studio has no field for it, so it is dropped.",
                    quoted(key)
                ),
            ));
            continue;
        }
        kept.insert(key.to_owned(), value.to_value());
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::{axis_changes, is_media_type, portable_key};

    #[test]
    fn a_crop_axis_changes_unless_the_same_pixels_show() {
        // An image 1000 pixels wide shows the same part.
        assert!(!axis_changes(200, 500, 200, 500, 1000));
        // A whole crop of an image up to 1000 pixels shows all of it in both.
        assert!(!axis_changes(0, 1000, 0, 1000, 64));
        assert!(!axis_changes(0, 1000, 0, 1000, 1000));
        // Larger, v5 showed its first 1000 pixels.
        assert!(axis_changes(0, 1000, 0, 1000, 1200));
        // A partial crop of any other size changes.
        assert!(axis_changes(200, 500, 200, 500, 1200));
        assert!(axis_changes(0, 500, 0, 500, 64));
        // Past the image, v5 refused to print it.
        assert!(axis_changes(250, 500, 250, 500, 64));
    }

    #[test]
    fn origin_keys_leave_the_account_out() {
        assert_eq!(portable_key("drive:me@example.org:file-1"), "drive::file-1");
        assert_eq!(portable_key("drive::file-1"), "drive::file-1");
        assert_eq!(portable_key("library:item"), "library:item");
        assert_eq!(portable_key("plain"), "plain");
        assert_eq!(portable_key("a:b:c:d"), "a::c:d");
    }

    #[test]
    fn media_types_follow_the_schema_pattern() {
        assert!(is_media_type("image/svg+xml"));
        assert!(is_media_type("font/ttf"));
        assert!(!is_media_type("font"));
        assert!(!is_media_type("Font/TTF"));
        assert!(!is_media_type("font/"));
    }
}
