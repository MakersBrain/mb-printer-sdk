// SPDX-License-Identifier: AGPL-3.0-or-later
//! The v5 file as the editor reads it: [`EditorView`], the Rust counterpart
//! of mb-studio's `LabelDocument` v4 (`packages/studio-editor/src/model/model.ts`),
//! which E1-14 to E1-17 map to v6.
//!
//! `EditorView::read` ports `fromSdkDocument`
//! (`packages/studio-editor/src/engine/sdk-document.ts:414-608`) over the
//! canonical read and the editor state that `editor_state` decodes:
//!
//! - The editor state's exact values win while they still encode to the
//!   file's own field (`lossless`, `:392-397`): opacity, letter spacing, line
//!   height, the fill and stroke colours of rectangles, ellipses, triangles
//!   and lines, and text runs (`textWithRuns`, `:403-413`). Otherwise another
//!   program changed the field, and the file's value is read.
//! - Visibility and locking are the element's own values from the editor
//!   state; the file holds them with the enclosing groups' applied.
//! - A shape the editor printed as an SVG drawing (polygons, stars, paths,
//!   and shapes with a gradient, pattern, dash or rounded corner) is the
//!   editable shape saved in its `fallback`, and the drawing's resource is
//!   left out of `resources`, as the editor leaves it out.
//! - `makersbrain.render:dither` gives an image without its own dither its
//!   dither, and `makersbrain.render:images` its `invert`. Both stay in
//!   `extensions` when the editor state has no `id` or no `elements`, as the
//!   editor keeps them then.
//!
//! The view also carries [`EditorView::print_dither`], the dither the editor
//! prints with: `mergeDither` (`:635-638`) of the file's
//! `makersbrain.render:dither` and the preferred image dither (`:223-229`),
//! `auto` with threshold 128 when the file has neither.
//!
//! Every number comes from the exact read (`json`), so path values are bit
//! for bit the editor's. The id and times the editor invents for a file
//! without them are absent here: the view never reads the clock.
//!
//! Where the port differs from the editor, only for editor states the
//! editor never writes (see `editor_state`): the view is typed, so a value
//! the editor would carry through unread in the wrong type, or a key no
//! editor type has, is not kept.

use std::collections::{BTreeMap, BTreeSet};

use mb_studio_render::v5::Document;
use mb_studio_render::v5::document::{
    BarcodeSymbology, Common, Element as CoreElement, FontStyle as CoreFontStyle,
    HorizontalAlign as CoreHorizontalAlign, MediaShape, Orientation as CoreOrientation,
    QrCorrection, TextOverflow, VerticalAlign as CoreVerticalAlign,
};
use serde::{Serialize, Serializer};

use crate::editor_state::{self, EditorState, Fallback};
use crate::editor_text;
use crate::js::{self, from_mm, from_sdk_colour, mm, sdk_colour};
use crate::json::{Json, Object};

/// The document as the editor reads a v5 file: `LabelDocument` v4.
///
/// Serialised with serde, it has the fields and names of the editor's
/// document, as `JSON.stringify` writes it, so tests compare it with the
/// corpus's `<name>.editor.json`. [`EditorView::print_dither`] and
/// [`EditorView::print_dither_extension`] are not serialised: the editor
/// works them out when it prints.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorView {
    /// Always 4.
    pub version: u8,
    /// The editor state's `id`, when it is a string. The editor invents one
    /// for a file without; the view does not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The file's `name`.
    pub title: String,
    /// The media, in millimetres.
    pub media: Media,
    /// The editor's fixed coordinate system.
    pub coordinate_system: CoordinateSystem,
    /// The elements, in the file's order.
    pub elements: Vec<Element>,
    /// The file's resources, without fonts and the drawings of shapes read
    /// back from their `fallback`.
    pub resources: Vec<Resource>,
    /// The fonts of the editor state.
    pub fonts: Vec<FontResource>,
    /// The template: the editor state's, with the file's fields, or one made
    /// from the file's fields alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<Template>,
    /// The file's extensions but the editor state, and but the two
    /// `makersbrain.render:*` extensions when the editor state has an `id`
    /// and `elements`; left out when none is left.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extensions: Option<Object>,
    /// The editor state's `createdAt`, when it is a string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The editor state's `modifiedAt`, when it is a string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified_at: Option<String>,
    /// The dither the editor prints the label with, as the SDK reads
    /// [`EditorView::print_dither_extension`] (`render.rs:70-91`): an
    /// unknown or missing algorithm reads as `threshold` 128, and a
    /// threshold that is not a whole number from 0 to 255 as 128.
    #[serde(skip)]
    pub print_dither: Dither,
    /// The `makersbrain.render:dither` the editor writes when it prints:
    /// `mergeDither` of `extensions["makersbrain.render:dither"]` and the
    /// preferred image dither.
    #[serde(skip)]
    pub print_dither_extension: Json,
}

/// `Media`, lengths in millimetres.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
    /// Always `mm`.
    pub unit: &'static str,
    /// Dots per inch.
    pub dpi: u16,
    /// Portrait or landscape.
    pub orientation: Orientation,
    /// The printable area.
    pub printable_bounds: Bounds,
    /// `continuous` when the file's media is continuous.
    pub shape: LabelShape,
    /// The bleed, from the editor state's `mediaLayout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bleed_mm: Option<f64>,
    /// The safe area, from `mediaLayout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub safe_area: Option<Bounds>,
    /// Whether the cut line shows, from `mediaLayout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_cut_line: Option<bool>,
    /// Whether exports draw registration marks, from `mediaLayout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registration_marks: Option<bool>,
    /// The zones, left out when the file has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zones: Option<Vec<Zone>>,
    /// The continuous media settings of the editor state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continuous_settings: Option<ContinuousSettings>,
    /// The file's background colour, in lower case.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The paper colour, from `mediaLayout`, any CSS colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paper_color: Option<String>,
}

/// Portrait or landscape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    /// Portrait.
    Portrait,
    /// Landscape.
    Landscape,
}

/// The label's shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LabelShape {
    /// A rectangle.
    Rectangle,
    /// Round.
    Round,
    /// Continuous media.
    Continuous,
}

/// The editor's coordinate system, the same for every document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CoordinateSystem {
    /// `top-left`.
    pub origin: &'static str,
    /// `right`.
    pub x: &'static str,
    /// `down`.
    pub y: &'static str,
    /// `half-away-from-zero`.
    pub rounding: &'static str,
    /// 1000.
    pub precision: u32,
}

impl Default for CoordinateSystem {
    fn default() -> Self {
        Self {
            origin: "top-left",
            x: "right",
            y: "down",
            rounding: "half-away-from-zero",
            precision: 1000,
        }
    }
}

/// A box in millimetres.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Bounds {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// A zone; its name is its id.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Zone {
    /// The id.
    pub id: String,
    /// The id again: v5 zones have no name.
    pub name: String,
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// The zone this one repeats.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clone_of: Option<String>,
}

/// `ContinuousMediaSettingsV1`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContinuousSettings {
    /// Always 1.
    pub version: u8,
    /// `fixed` or `fit-content`.
    pub length_mode: LengthMode,
    /// The fixed length.
    pub fixed_length_mm: f64,
    /// The leading margin.
    pub leading_margin_mm: f64,
    /// The trailing margin.
    pub trailing_margin_mm: f64,
    /// The shortest preferred length.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preferred_minimum_length_mm: Option<f64>,
    /// The longest preferred length.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preferred_maximum_length_mm: Option<f64>,
    /// `per-record` or `uniform-longest`.
    pub batch_length_mode: BatchLengthMode,
}

/// How a continuous label's length is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LengthMode {
    /// A fixed length.
    Fixed,
    /// The length of the content.
    FitContent,
}

/// How a batch of continuous labels gets its lengths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BatchLengthMode {
    /// Each record its own length.
    PerRecord,
    /// Every label as long as the longest.
    UniformLongest,
}

/// An element: the fields of `ElementBase` and those of its type.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Element {
    /// The id.
    pub id: String,
    /// The editor's name, or the v5 type when the editor state has none.
    pub name: String,
    /// The box and rotation.
    pub transform: Transform,
    /// The file's `zOrder`.
    pub z_index: i32,
    /// The element's own visibility.
    pub visible: bool,
    /// The element's own locking.
    pub locked: bool,
    /// Opacity from 0 to 1; absent means opaque.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f64>,
    /// The enclosing group.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    /// The constraints.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub constraints: Option<Vec<Constraint>>,
    /// The type and its fields.
    #[serde(flatten)]
    pub kind: ElementKind,
}

/// A box in millimetres with a rotation in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Transform {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// Degrees.
    pub rotation: f64,
}

/// A constraint.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Constraint {
    /// What it constrains.
    pub kind: ConstraintKind,
    /// Its value: a zone id, or a number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<ConstraintValue>,
}

/// The kinds of constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConstraintKind {
    /// Keep inside the media.
    InsideMedia,
    /// Keep the aspect ratio.
    Aspect,
    /// A minimum size.
    MinSize,
    /// Place in a zone.
    Zone,
}

/// A constraint's value.
#[derive(Debug, Clone, PartialEq)]
pub enum ConstraintValue {
    /// A number.
    Number(f64),
    /// A string, such as a zone id.
    String(String),
}

impl Serialize for ConstraintValue {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Number(value) => crate::json::serialize_number(*value, serializer),
            Self::String(text) => serializer.serialize_str(text),
        }
    }
}

/// The element types of `LabelElement`, with their own fields.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ElementKind {
    /// Text.
    Text(TextElement),
    /// An image.
    Image(ImageElement),
    /// An SVG.
    Svg(SvgElement),
    /// A line.
    Line(Shape),
    /// A rectangle.
    Rectangle(Shape),
    /// An ellipse.
    Ellipse(Shape),
    /// A triangle.
    Triangle(Shape),
    /// A polygon.
    Polygon(Shape),
    /// A star.
    Star(Shape),
    /// A path.
    Path(PathElement),
    /// A barcode.
    Barcode(BarcodeElement),
    /// A QR code.
    Qr(QrElement),
    /// A group.
    Group(GroupElement),
}

/// `TextElement`, lengths in millimetres.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextElement {
    /// The text.
    pub text: String,
    /// The family the editor shows; `sans-serif` without editor state.
    pub font_family: String,
    /// The file's `fontResource`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_resource_id: Option<String>,
    /// The size.
    pub font_size: f64,
    /// The weight the editor shows; 400 without editor state.
    pub font_weight: f64,
    /// Left, center or right.
    pub horizontal_align: HorizontalAlign,
    /// Top, middle or bottom.
    pub vertical_align: VerticalAlign,
    /// The overflow mode.
    pub overflow: Overflow,
    /// The file's colour, in lower case.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// `italic` when the file says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_style: Option<FontStyle>,
    /// `true` when the file says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    /// Extra space between glyphs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<f64>,
    /// The line height as a multiple of the size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f64>,
    /// The path the text follows in SVG export.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_path_id: Option<String>,
    /// The start along that path, in percent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_path_offset: Option<f64>,
    /// The styled runs, in the editor's normal form.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runs: Option<Vec<TextRun>>,
}

/// Horizontal alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HorizontalAlign {
    /// Left.
    Left,
    /// Centre.
    Center,
    /// Right.
    Right,
}

/// Vertical alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VerticalAlign {
    /// Top.
    Top,
    /// Middle.
    Middle,
    /// Bottom.
    Bottom,
}

/// Text overflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Overflow {
    /// One line.
    NoWrap,
    /// Wrapped at words.
    WordWrap,
    /// Clipped.
    Clip,
    /// Shrunk to fit.
    ShrinkToFit,
    /// The box grows.
    AutoHeight,
}

/// Upright or italic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FontStyle {
    /// Upright.
    Normal,
    /// Italic.
    Italic,
}

/// `TextRun`: a piece of text with what it sets differently.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextRun {
    /// The piece of text.
    pub text: String,
    /// The family.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    /// The weight.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<f64>,
    /// The font resource.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_resource_id: Option<String>,
    /// The size in millimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    /// Any CSS colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Upright or italic.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_style: Option<FontStyle>,
    /// Underlined.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    /// Extra space between glyphs, in millimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<f64>,
}

/// `ImageElement`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageElement {
    /// The resource id.
    pub resource_id: String,
    /// How the image fits its box; `contain` without editor state.
    pub fit: ImageFit,
    /// The crop, in fractions of the source image as the file stores them
    /// (permille), read back as `fromBounds` does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crop: Option<Bounds>,
    /// The image's dither, or the file's `makersbrain.render:dither`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dither: Option<Dither>,
    /// Whether the image is inverted.
    pub invert: bool,
}

/// How an image fits its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageFit {
    /// Letterboxed.
    Contain,
    /// Cropped to fill.
    Cover,
    /// Stretched.
    Stretch,
}

/// `DitherSettings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Dither {
    /// The algorithm.
    pub algorithm: DitherAlgorithm,
    /// The threshold, 0 to 255.
    pub threshold: u8,
}

impl Default for Dither {
    /// `auto` with threshold 128, what the editor prints a file with no
    /// dither at all with.
    fn default() -> Self {
        Self {
            algorithm: DitherAlgorithm::Auto,
            threshold: 128,
        }
    }
}

/// The dither algorithms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DitherAlgorithm {
    /// Chosen by the renderer.
    Auto,
    /// A fixed threshold.
    Threshold,
    /// Ordered (Bayer 4x4).
    Bayer,
    /// Floyd-Steinberg error diffusion.
    FloydSteinberg,
    /// Atkinson error diffusion.
    Atkinson,
}

impl DitherAlgorithm {
    /// The algorithm named `name`.
    pub(crate) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "auto" => Self::Auto,
            "threshold" => Self::Threshold,
            "bayer" => Self::Bayer,
            "floyd-steinberg" => Self::FloydSteinberg,
            "atkinson" => Self::Atkinson,
            _ => return None,
        })
    }
}

/// `SvgElement`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SvgElement {
    /// The resource id.
    pub resource_id: String,
}

/// `ShapeElement`, for lines, rectangles, ellipses, triangles, polygons and
/// stars; lengths in millimetres.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shape {
    /// The stroke width.
    pub stroke_width: f64,
    /// Whether it is filled.
    pub filled: bool,
    /// Any CSS colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_color: Option<String>,
    /// Any CSS colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_color: Option<String>,
    /// The dash.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_dash: Option<StrokeDash>,
    /// The cap.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_cap: Option<StrokeCap>,
    /// The join.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_join: Option<StrokeJoin>,
    /// The corner radius.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<f64>,
    /// A polygon's sides or a star's points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sides: Option<f64>,
    /// A star's inner radius, a fraction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inner_radius: Option<f64>,
    /// Corner rounding, a fraction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rounded: Option<f64>,
    /// Random displacement, a fraction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub random_amount: Option<f64>,
    /// The seed of the displacement.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub random_seed: Option<f64>,
    /// A gradient fill.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_gradient: Option<FillGradient>,
    /// A pattern fill.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_pattern: Option<FillPattern>,
}

/// A stroke dash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StrokeDash {
    /// Solid.
    Solid,
    /// Dashed.
    Dashed,
    /// Dotted.
    Dotted,
}

/// A stroke cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StrokeCap {
    /// Butt.
    Butt,
    /// Round.
    Round,
    /// Square.
    Square,
}

/// A stroke join.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StrokeJoin {
    /// Mitre.
    Miter,
    /// Round.
    Round,
    /// Bevel.
    Bevel,
}

/// `FillGradient`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FillGradient {
    /// Linear or radial.
    #[serde(rename = "type")]
    pub kind: GradientKind,
    /// The angle in degrees.
    pub angle: f64,
    /// At least two stops.
    pub stops: Vec<GradientStop>,
}

/// Linear or radial.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GradientKind {
    /// Linear.
    Linear,
    /// Radial.
    Radial,
}

/// `GradientStop`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GradientStop {
    /// 0 to 1.
    pub offset: f64,
    /// Any CSS colour.
    pub color: String,
    /// 0 to 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f64>,
}

/// `FillPattern`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FillPattern {
    /// Dots, diagonal or grid.
    #[serde(rename = "type")]
    pub kind: PatternKind,
    /// Any CSS colour.
    pub foreground: String,
    /// Any CSS colour.
    pub background: String,
    /// 0.5 to 20.
    pub scale: f64,
}

/// The pattern kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PatternKind {
    /// Dots.
    Dots,
    /// Diagonal lines.
    Diagonal,
    /// A grid.
    Grid,
}

/// `PathElement`; lengths in millimetres, commands in the element box's
/// units as the editor stores them.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PathElement {
    /// The commands, read exactly.
    pub commands: Vec<PathCommand>,
    /// The stroke width.
    pub stroke_width: f64,
    /// Whether it is filled.
    pub filled: bool,
    /// Any CSS colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_color: Option<String>,
    /// Any CSS colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_color: Option<String>,
    /// The dash.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_dash: Option<StrokeDash>,
    /// The cap.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_cap: Option<StrokeCap>,
    /// The join.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_join: Option<StrokeJoin>,
    /// The fill rule.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_rule: Option<FillRule>,
    /// The text the path was outlined from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_text: Option<String>,
    /// The font it was outlined in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_font_resource_id: Option<String>,
    /// A gradient fill.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_gradient: Option<FillGradient>,
    /// A pattern fill.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_pattern: Option<FillPattern>,
    /// The generator the commands came from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generator: Option<Generator>,
}

/// A path command.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PathCommand {
    /// M, L, C, Q or Z.
    pub kind: PathCommandKind,
    /// 2, 2, 6, 4 or no values.
    pub values: Vec<f64>,
}

/// The path command kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum PathCommandKind {
    /// Move to.
    M,
    /// Line to.
    L,
    /// Cubic curve to.
    C,
    /// Quadratic curve to.
    Q,
    /// Close.
    Z,
}

impl PathCommandKind {
    /// The number of values the command takes.
    pub fn arity(self) -> usize {
        match self {
            Self::M | Self::L => 2,
            Self::C => 6,
            Self::Q => 4,
            Self::Z => 0,
        }
    }
}

/// The fill rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FillRule {
    /// Non-zero.
    Nonzero,
    /// Even-odd.
    Evenodd,
}

/// A path generator, in the editor's units (S4 of Appendix C).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind")]
pub enum Generator {
    /// A spiral.
    #[serde(rename = "spiral", rename_all = "camelCase")]
    Spiral {
        /// Turns.
        turns: f64,
        /// Divergence.
        divergence: f64,
        /// Inner radius.
        inner_radius: f64,
        /// Reversed.
        reverse: bool,
    },
    /// A 3D box.
    #[serde(rename = "box3d", rename_all = "camelCase")]
    Box3d {
        /// One or two vanishing points.
        perspective: Perspective,
        /// Vanishing point, a fraction of the box.
        vanishing_x: f64,
        /// Vanishing point, a fraction of the box.
        vanishing_y: f64,
        /// Depth.
        depth: f64,
        /// Second vanishing point.
        second_vanishing_x: f64,
        /// Second vanishing point.
        second_vanishing_y: f64,
        /// Face fills.
        #[serde(skip_serializing_if = "Option::is_none")]
        face_fills: Option<Vec<String>>,
    },
    /// A dip pen stroke.
    #[serde(rename = "dipPen", rename_all = "camelCase")]
    DipPen {
        /// Width in millimetres.
        width_mm: f64,
        /// Thinning in percent.
        thinning: f64,
        /// Nib angle.
        angle: f64,
        /// Mass.
        mass: f64,
        /// Fixation angle.
        fixation: f64,
        /// Pressure sensitive.
        #[serde(skip_serializing_if = "Option::is_none")]
        pressure_sensitive: Option<bool>,
        /// Minimum width.
        #[serde(skip_serializing_if = "Option::is_none")]
        min_width: Option<f64>,
        /// Maximum width.
        #[serde(skip_serializing_if = "Option::is_none")]
        max_width: Option<f64>,
    },
}

/// A 3D box's perspective.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Perspective {
    /// One vanishing point.
    OnePoint,
    /// Two vanishing points.
    TwoPoint,
}

/// `BarcodeElement`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BarcodeElement {
    /// The data.
    pub value: String,
    /// The symbology, `upca` for the file's `upc-a`.
    pub symbology: Symbology,
    /// Whether the text shows.
    pub show_text: bool,
    /// The file's colour, in lower case.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// Barcode symbologies, as the editor names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Symbology {
    /// Code 128.
    Code128,
    /// EAN-13.
    Ean13,
    /// UPC-A.
    Upca,
    /// Code 39.
    Code39,
}

/// `QrElement`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QrElement {
    /// The data.
    pub value: String,
    /// L, M, Q or H.
    pub error_correction: ErrorCorrection,
    /// The file's colour, in lower case.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The quiet zone, when the file has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quiet_zone: Option<u8>,
    /// `true` when the editor state says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit_to_box: Option<bool>,
}

/// QR error correction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ErrorCorrection {
    /// Low.
    L,
    /// Medium.
    M,
    /// Quartile.
    Q,
    /// High.
    H,
}

/// `GroupElement`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupElement {
    /// The children's ids, in the file's order.
    pub child_ids: Vec<String>,
}

/// `Resource`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resource {
    /// The id.
    pub id: String,
    /// The editor's name, or the id.
    pub name: String,
    /// The media type.
    pub mime_type: String,
    /// The SHA-256 the file gives.
    pub sha256: String,
    /// The bytes in base64.
    pub data: String,
    /// Where it came from, from the editor state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<ResourceOrigin>,
}

/// `FontResource`: a resource with the face it holds.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FontResource {
    /// The id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The media type.
    pub mime_type: String,
    /// The SHA-256.
    pub sha256: String,
    /// The bytes in base64.
    pub data: String,
    /// Where it came from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<ResourceOrigin>,
    /// The family.
    pub family: String,
    /// The weight.
    pub weight: f64,
    /// Upright or italic.
    pub style: FontStyle,
}

/// `ResourceOrigin`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResourceOrigin {
    /// The asset key.
    pub key: String,
    /// The kind of source.
    pub source: String,
}

/// `TemplateData`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    /// The field names.
    pub fields: Vec<String>,
    /// The quantity field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quantity_field: Option<String>,
    /// The labels of fields.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field_labels: Option<BTreeMap<String, String>>,
    /// The records.
    pub records: Vec<BTreeMap<String, String>>,
    /// The record shown.
    pub current_record: i64,
    /// Computed columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub derived: Option<Vec<DerivedField>>,
}

/// A computed column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DerivedField {
    /// Its name.
    pub name: String,
    /// Its template expression.
    pub expression: String,
}

impl EditorView {
    /// The view of a v5 file that mb-printer-core has read and validated
    /// (`document`), from its exact read (`json`) and its decoded editor
    /// state.
    pub(crate) fn read(document: &Document, json: &Json, state: &EditorState) -> Self {
        let root = json.as_object();
        let extensions = root
            .and_then(|root| root.get("extensions"))
            .and_then(Json::as_object);
        let extension = |key: &str| extensions.and_then(|extensions| extensions.get(key));
        let raw_elements = root
            .and_then(|root| root.get("elements"))
            .and_then(Json::as_array)
            .unwrap_or_default();

        let fonts = state.fonts.clone().unwrap_or_default();
        let empty_names = BTreeMap::new();
        let names = state.resource_names.as_ref().unwrap_or(&empty_names);
        let empty_origins = BTreeMap::new();
        let origins = state.resource_origins.as_ref().unwrap_or(&empty_origins);
        let resources: Vec<Resource> = document
            .resources
            .iter()
            .map(|resource| Resource {
                id: resource.id.clone(),
                name: names
                    .get(&resource.id)
                    .cloned()
                    .unwrap_or_else(|| resource.id.clone()),
                mime_type: resource.media_type.clone(),
                sha256: resource.sha256.clone(),
                data: resource.data_base64.clone(),
                origin: origins.get(&resource.id).cloned(),
            })
            .collect();

        let global_dither =
            extension("makersbrain.render:dither").and_then(editor_state::dither_setting);
        let rendering = extension("makersbrain.render:images").and_then(Json::as_object);
        let mut redrawn = BTreeSet::new();
        let elements: Vec<Element> = document
            .elements
            .iter()
            .enumerate()
            .map(|(index, raw)| {
                let raw_json = raw_elements.get(index).and_then(Json::as_object);
                let common = common_of(raw);
                let invert = rendering
                    .and_then(|rendering| rendering.get(&common.id))
                    .and_then(Json::as_object)
                    .and_then(|entry| entry.get("invert"))
                    == Some(&Json::Bool(true));
                let saved = Saved::restore(state, raw, global_dither, invert);
                element(raw, raw_json, common, &saved, &fonts, &mut redrawn)
            })
            .collect();

        let zones: Vec<Zone> = document
            .media
            .zones
            .iter()
            .map(|zone| Zone {
                id: zone.id.clone(),
                name: zone.id.clone(),
                x: from_mm(zone.bounds.x as f64),
                y: from_mm(zone.bounds.y as f64),
                width: from_mm(zone.bounds.width as f64),
                height: from_mm(zone.bounds.height as f64),
                clone_of: zone.clone_of.clone().filter(|id| !id.is_empty()),
            })
            .collect();

        // The render extensions are the editor's own only when the state has
        // an id and elements (sdk-document.ts:549-552).
        let interprets_render =
            state.id.as_deref().is_some_and(|id| !id.is_empty()) && state.elements.is_some();
        let kept: Object = extensions
            .map(|extensions| {
                extensions
                    .iter()
                    .filter(|(key, _)| {
                        *key != editor_state::KEY
                            && !(interprets_render
                                && matches!(
                                    *key,
                                    "makersbrain.render:dither" | "makersbrain.render:images"
                                ))
                    })
                    .map(|(key, value)| (key.to_owned(), value.clone()))
                    .collect()
            })
            .unwrap_or_default();

        let template = template(document, state);
        let layout = state.media_layout.as_ref();
        let media = Media {
            width: from_mm(document.media.width as f64),
            height: from_mm(document.media.height as f64),
            unit: "mm",
            dpi: document.media.dpi,
            orientation: match document.media.orientation {
                CoreOrientation::Portrait => Orientation::Portrait,
                CoreOrientation::Landscape => Orientation::Landscape,
            },
            printable_bounds: bounds(&document.media.printable_bounds),
            shape: match (document.media.continuous, document.media.shape) {
                (true, _) => LabelShape::Continuous,
                (false, MediaShape::Rectangle) => LabelShape::Rectangle,
                (false, MediaShape::Round) => LabelShape::Round,
            },
            bleed_mm: layout.and_then(|layout| layout.bleed_mm),
            safe_area: layout.and_then(|layout| layout.safe_area),
            show_cut_line: layout.and_then(|layout| layout.show_cut_line),
            registration_marks: layout.and_then(|layout| layout.registration_marks),
            zones: (!zones.is_empty()).then_some(zones),
            continuous_settings: state.continuous_settings.clone(),
            background: from_sdk_colour(document.media.background.as_deref()),
            paper_color: layout.and_then(|layout| layout.paper_color.clone()),
        };

        let mut view = EditorView {
            version: 4,
            id: state.id.clone(),
            title: document.name.clone(),
            media,
            coordinate_system: CoordinateSystem::default(),
            elements,
            resources: resources
                .into_iter()
                .filter(|resource| {
                    !fonts.iter().any(|font| font.id == resource.id)
                        && !redrawn.contains(&resource.id)
                })
                .collect(),
            fonts,
            template,
            extensions: (!kept.is_empty()).then_some(kept),
            created_at: state.created_at.clone(),
            modified_at: state.modified_at.clone(),
            print_dither: Dither::default(),
            print_dither_extension: Json::Null,
        };
        view.print_dither_extension = view.merged_dither();
        view.print_dither = sdk_dither(&view.print_dither_extension);
        view
    }

    /// `mergeDither` of `extensions["makersbrain.render:dither"]` and the
    /// preferred image dither, as `sdkDocument` writes it for printing
    /// (`sdk-document.ts:222-229`, `:635-638`): the first image dithered with
    /// Floyd-Steinberg, else Atkinson, else Bayer, else any image with a
    /// dither.
    fn merged_dither(&self) -> Json {
        let dithers: Vec<Dither> = self
            .elements
            .iter()
            .filter_map(|element| match &element.kind {
                ElementKind::Image(image) => image.dither,
                _ => None,
            })
            .collect();
        let preferred = [
            DitherAlgorithm::FloydSteinberg,
            DitherAlgorithm::Atkinson,
            DitherAlgorithm::Bayer,
        ]
        .iter()
        .find_map(|algorithm| dithers.iter().find(|dither| dither.algorithm == *algorithm))
        .or_else(|| dithers.first())
        .copied();
        let preserved = self
            .extensions
            .as_ref()
            .and_then(|extensions| extensions.get("makersbrain.render:dither"));
        let selected = preferred.map(|dither| {
            [
                (
                    "algorithm".to_owned(),
                    Json::String(algorithm_name(dither.algorithm).to_owned()),
                ),
                (
                    "threshold".to_owned(),
                    Json::Number(f64::from(dither.threshold)),
                ),
            ]
        });
        match (preserved, selected) {
            (Some(Json::Object(preserved)), selected) => {
                let mut merged = preserved.clone();
                for (key, value) in selected.into_iter().flatten() {
                    merged.insert(key, value);
                }
                Json::Object(merged)
            }
            (_, Some(selected)) => Json::Object(selected.into_iter().collect()),
            // `preserved ?? default`: null is nullish, as an absent value.
            (Some(preserved), None) if *preserved != Json::Null => preserved.clone(),
            _ => Json::Object(
                [
                    ("algorithm".to_owned(), Json::String("auto".to_owned())),
                    ("threshold".to_owned(), Json::Number(128.0)),
                ]
                .into_iter()
                .collect(),
            ),
        }
    }
}

/// The algorithm's name in the file.
fn algorithm_name(algorithm: DitherAlgorithm) -> &'static str {
    match algorithm {
        DitherAlgorithm::Auto => "auto",
        DitherAlgorithm::Threshold => "threshold",
        DitherAlgorithm::Bayer => "bayer",
        DitherAlgorithm::FloydSteinberg => "floyd-steinberg",
        DitherAlgorithm::Atkinson => "atkinson",
    }
}

/// The dither the SDK prints with for this `makersbrain.render:dither`
/// (`render::options_for_document`, after the editor's `JSON.stringify`):
/// the threshold when it is a whole number from 0 to 255, else 128; an
/// unknown or missing algorithm is `threshold` 128.
fn sdk_dither(value: &Json) -> Dither {
    let object = value.as_object();
    let threshold = object
        .and_then(|object| object.get("threshold"))
        .and_then(Json::as_f64)
        .filter(|threshold| js::is_integer(*threshold) && (0.0..=255.0).contains(threshold))
        // A whole number from 0 to 255.
        .map_or(128, |threshold| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let byte = threshold as u8;
            byte
        });
    match object
        .and_then(|object| object.get("algorithm"))
        .and_then(Json::as_str)
        .and_then(DitherAlgorithm::named)
    {
        Some(algorithm) => Dither {
            algorithm,
            threshold,
        },
        None => Dither {
            algorithm: DitherAlgorithm::Threshold,
            threshold: 128,
        },
    }
}

/// A box in micrometres, in millimetres (`fromBounds`).
fn bounds(value: &mb_studio_render::v5::document::Bounds) -> Bounds {
    Bounds {
        x: from_mm(value.x as f64),
        y: from_mm(value.y as f64),
        width: from_mm(value.width as f64),
        height: from_mm(value.height as f64),
    }
}

/// The common fields of a canonical element.
pub(crate) fn common_of(element: &CoreElement) -> &Common {
    match element {
        CoreElement::Text { common, .. }
        | CoreElement::Image { common, .. }
        | CoreElement::Svg { common, .. }
        | CoreElement::Line { common, .. }
        | CoreElement::Rectangle { common, .. }
        | CoreElement::Ellipse { common, .. }
        | CoreElement::Triangle { common, .. }
        | CoreElement::Barcode { common, .. }
        | CoreElement::QrCode { common, .. }
        | CoreElement::Group { common, .. } => common,
    }
}

/// The v5 type of a canonical element.
fn type_name(element: &CoreElement) -> &'static str {
    match element {
        CoreElement::Text { .. } => "text",
        CoreElement::Image { .. } => "image",
        CoreElement::Svg { .. } => "svg",
        CoreElement::Line { .. } => "line",
        CoreElement::Rectangle { .. } => "rectangle",
        CoreElement::Ellipse { .. } => "ellipse",
        CoreElement::Triangle { .. } => "triangle",
        CoreElement::Barcode { .. } => "barcode",
        CoreElement::QrCode { .. } => "qr-code",
        CoreElement::Group { .. } => "group",
    }
}

/// What the editor state gives an element, with the file's values where it
/// gives none: `restoreElementMetadata` (`editor-metadata.ts:230-265`).
struct Saved<'a> {
    name: String,
    visible: bool,
    locked: bool,
    constraints: Option<Vec<Constraint>>,
    font_family: String,
    font_weight: f64,
    letter_spacing: Option<f64>,
    line_height: Option<f64>,
    text_path_id: Option<String>,
    text_path_offset: Option<f64>,
    runs: Option<&'a [TextRun]>,
    fit: ImageFit,
    fit_to_box: bool,
    dither: Option<Dither>,
    invert: bool,
    fill_gradient: Option<&'a FillGradient>,
    fill_pattern: Option<&'a FillPattern>,
    paint: Option<&'a editor_state::ShapePaint>,
    opacity: Option<f64>,
    fallback: Option<&'a Fallback>,
}

impl<'a> Saved<'a> {
    fn restore(
        state: &'a EditorState,
        raw: &CoreElement,
        global_dither: Option<Dither>,
        image_invert: bool,
    ) -> Self {
        let common = common_of(raw);
        let entry = state
            .elements
            .as_ref()
            .and_then(|elements| elements.get(&common.id));
        let canonical_constraints = common.constraints.as_ref().map(|constraints| {
            let mut list = Vec::new();
            if constraints.preserve_aspect {
                list.push(Constraint {
                    kind: ConstraintKind::Aspect,
                    value: None,
                });
            }
            if let Some(zone) = constraints.zone.as_ref().filter(|zone| !zone.is_empty()) {
                list.push(Constraint {
                    kind: ConstraintKind::Zone,
                    value: Some(ConstraintValue::String(zone.clone())),
                });
            }
            list
        });
        let Some(entry) = entry else {
            return Self {
                name: type_name(raw).to_owned(),
                visible: common.visible,
                locked: common.locked,
                constraints: canonical_constraints,
                font_family: "sans-serif".to_owned(),
                font_weight: 400.0,
                letter_spacing: None,
                line_height: None,
                text_path_id: None,
                text_path_offset: None,
                runs: None,
                fit: ImageFit::Contain,
                fit_to_box: false,
                dither: global_dither,
                invert: image_invert,
                fill_gradient: None,
                fill_pattern: None,
                paint: None,
                opacity: None,
                fallback: None,
            };
        };
        Self {
            name: entry.name.clone(),
            visible: entry.visible.unwrap_or(common.visible),
            locked: entry.locked.unwrap_or(common.locked),
            constraints: entry.constraints.clone().or(canonical_constraints),
            font_family: entry
                .font_family
                .clone()
                .unwrap_or_else(|| "sans-serif".to_owned()),
            font_weight: entry.font_weight.unwrap_or(400.0),
            letter_spacing: entry.letter_spacing,
            line_height: entry.line_height,
            text_path_id: entry.text_path_id.clone(),
            text_path_offset: entry.text_path_offset,
            runs: entry.runs.as_deref(),
            fit: entry.fit.unwrap_or(ImageFit::Contain),
            fit_to_box: entry.fit_to_box,
            dither: entry.dither.or(global_dither),
            invert: entry.invert == Some(true) || image_invert,
            fill_gradient: entry.fill_gradient.as_ref(),
            fill_pattern: entry.fill_pattern.as_ref(),
            paint: entry.paint.as_ref(),
            opacity: entry.opacity,
            fallback: entry.fallback.as_ref(),
        }
    }
}

/// `lossless` (`sdk-document.ts:392-397`): the saved value while it still
/// encodes to the file's value, else the file's value decoded. A file
/// without the field keeps the saved value.
///
/// `file` is the SDK field: `None` when the element has no such key
/// (`undefined`), `Some(None)` when it has one that mb-printer-core reads as
/// no value, such as `null`, and `Some(Some(value))` otherwise. A present
/// key that is not a value is decoded, and every `decode` here gives
/// `undefined` for it, so the saved value goes (`encode` never gives `null`).
fn lossless<T: Clone, S: PartialEq>(
    saved: Option<T>,
    file: Option<Option<S>>,
    encode: impl Fn(Option<&T>) -> Option<S>,
    decode: impl Fn(&S) -> Option<T>,
) -> Option<T> {
    match file {
        None => saved,
        Some(None) => None,
        Some(Some(file)) if encode(saved.as_ref()).as_ref() == Some(&file) => saved,
        Some(Some(file)) => decode(&file),
    }
}

/// The SDK field `key` of the raw element for [`lossless`]: `typed` when
/// mb-printer-core read a value, else whether the element has the key.
fn sdk_field<S>(raw: Option<&Object>, key: &str, typed: Option<S>) -> Option<Option<S>> {
    match typed {
        Some(value) => Some(Some(value)),
        None => raw.and_then(|raw| raw.get(key)).map(|_| None),
    }
}

/// The editor's `opacityPermille` (`sdk-document.ts:84-85`).
fn opacity_permille(value: Option<&f64>) -> Option<f64> {
    value
        .filter(|value| **value < 1.0)
        .map(|value| js::round(value.max(0.0) * 1000.0))
}

/// The editor's `lineHeightPermille` (`sdk-document.ts:83`).
fn line_height_permille(value: Option<&f64>) -> Option<f64> {
    Some(js::round(value.copied().unwrap_or(1.2) * 1000.0))
}

/// JavaScript truthiness of a number: not zero and not NaN.
fn truthy(value: f64) -> bool {
    value != 0.0 && !value.is_nan()
}

/// One element as `fromSdkDocument` reads it (`sdk-document.ts:441-539`).
fn element(
    raw: &CoreElement,
    raw_json: Option<&Object>,
    common: &Common,
    saved: &Saved<'_>,
    fonts: &[FontResource],
    redrawn: &mut BTreeSet<String>,
) -> Element {
    // sdkCommon (sdk-document.ts:364-386).
    let transform = &common.transform;
    let mut element = Element {
        id: common.id.clone(),
        name: saved.name.clone(),
        transform: Transform {
            x: from_mm(transform.x as f64),
            y: from_mm(transform.y as f64),
            width: from_mm(transform.width as f64),
            height: from_mm(transform.height as f64),
            rotation: from_mm(f64::from(transform.rotation_millidegrees)),
        },
        z_index: common.z_order,
        visible: saved.visible,
        locked: saved.locked,
        opacity: lossless(
            saved.opacity,
            sdk_field(
                raw_json,
                "opacityPermille",
                common.opacity_permille.map(f64::from),
            ),
            opacity_permille,
            |value| Some(value / 1000.0),
        ),
        group_id: common.group_id.clone().filter(|id| !id.is_empty()),
        constraints: saved.constraints.clone(),
        kind: ElementKind::Svg(SvgElement {
            resource_id: String::new(),
        }),
    };

    if let (Some(fallback), CoreElement::Svg { resource, .. }) = (saved.fallback, raw) {
        redrawn.insert(resource.clone());
        // { ...saved.fallback, ...base }: the base wins where it has a value.
        element.kind = fallback.kind.clone();
        if element.opacity.is_none() {
            element.opacity = fallback.opacity;
        }
        if element.group_id.is_none() {
            element.group_id = fallback.group_id.clone();
        }
        if element.constraints.is_none() {
            element.constraints = fallback.constraints.clone();
        }
        return element;
    }

    element.kind = match raw {
        CoreElement::Text {
            text,
            font_resource,
            font_size,
            horizontal_align,
            vertical_align,
            overflow,
            color,
            letter_spacing,
            line_height_permille: line_height,
            font_style,
            underline,
            ..
        } => {
            let text = TextElement {
                text: text.clone(),
                font_family: saved.font_family.clone(),
                font_resource_id: font_resource.clone(),
                font_size: from_mm(*font_size as f64),
                font_weight: saved.font_weight,
                horizontal_align: match horizontal_align {
                    CoreHorizontalAlign::Left => HorizontalAlign::Left,
                    CoreHorizontalAlign::Center => HorizontalAlign::Center,
                    CoreHorizontalAlign::Right => HorizontalAlign::Right,
                },
                vertical_align: match vertical_align {
                    CoreVerticalAlign::Top => VerticalAlign::Top,
                    CoreVerticalAlign::Middle => VerticalAlign::Middle,
                    CoreVerticalAlign::Bottom => VerticalAlign::Bottom,
                },
                overflow: match overflow {
                    TextOverflow::NoWrap => Overflow::NoWrap,
                    TextOverflow::WordWrap => Overflow::WordWrap,
                    TextOverflow::Clip => Overflow::Clip,
                    TextOverflow::ShrinkToFit => Overflow::ShrinkToFit,
                    TextOverflow::AutoHeight => Overflow::AutoHeight,
                },
                color: from_sdk_colour(color.as_deref()),
                font_style: (*font_style == Some(CoreFontStyle::Italic))
                    .then_some(FontStyle::Italic),
                underline: (*underline == Some(true)).then_some(true),
                letter_spacing: lossless(
                    saved.letter_spacing,
                    sdk_field(
                        raw_json,
                        "letterSpacing",
                        letter_spacing.map(|value| value as f64),
                    ),
                    |value| value.copied().filter(|value| truthy(*value)).map(mm),
                    |value| truthy(*value).then(|| from_mm(*value)),
                ),
                line_height: lossless(
                    saved.line_height,
                    sdk_field(raw_json, "lineHeightPermille", line_height.map(f64::from)),
                    line_height_permille,
                    |value| truthy(*value).then(|| value / 1000.0),
                ),
                text_path_id: saved.text_path_id.clone(),
                text_path_offset: saved.text_path_offset,
                runs: None,
            };
            let raw_runs = raw_json.and_then(|raw| raw.get("runs"));
            ElementKind::Text(editor_text::with_runs(text, saved.runs, raw_runs, fonts))
        }
        CoreElement::Image { resource, crop, .. } => ElementKind::Image(ImageElement {
            resource_id: resource.clone(),
            fit: saved.fit,
            crop: crop.as_ref().map(bounds),
            dither: saved.dither,
            invert: saved.invert,
        }),
        CoreElement::Svg { resource, .. } => ElementKind::Svg(SvgElement {
            resource_id: resource.clone(),
        }),
        CoreElement::Barcode {
            data,
            symbology,
            human_readable,
            color,
            ..
        } => ElementKind::Barcode(BarcodeElement {
            value: data.clone(),
            symbology: match symbology {
                BarcodeSymbology::Code128 => Symbology::Code128,
                BarcodeSymbology::Ean13 => Symbology::Ean13,
                BarcodeSymbology::UpcA => Symbology::Upca,
                BarcodeSymbology::Code39 => Symbology::Code39,
            },
            show_text: *human_readable,
            color: from_sdk_colour(color.as_deref()),
        }),
        CoreElement::QrCode {
            data,
            error_correction,
            quiet_zone,
            color,
            ..
        } => ElementKind::Qr(QrElement {
            value: data.clone(),
            error_correction: match error_correction {
                QrCorrection::L => ErrorCorrection::L,
                QrCorrection::M => ErrorCorrection::M,
                QrCorrection::Q => ErrorCorrection::Q,
                QrCorrection::H => ErrorCorrection::H,
            },
            color: from_sdk_colour(color.as_deref()),
            // mb-printer-core gives an absent quietZone its default of 4;
            // the editor reads only one the file has.
            quiet_zone: raw_json
                .is_some_and(|raw| matches!(raw.get("quietZone"), Some(Json::Number(_))))
                .then_some(*quiet_zone),
            fit_to_box: saved.fit_to_box.then_some(true),
        }),
        CoreElement::Group { children, .. } => ElementKind::Group(GroupElement {
            child_ids: children.clone(),
        }),
        CoreElement::Line {
            stroke_width,
            stroke_color,
            ..
        } => ElementKind::Line(shape(
            saved,
            *stroke_width,
            false,
            None,
            stroke_color.as_deref(),
        )),
        CoreElement::Rectangle {
            stroke_width,
            fill,
            fill_color,
            stroke_color,
            ..
        } => ElementKind::Rectangle(shape(
            saved,
            *stroke_width,
            *fill,
            fill_color.as_deref(),
            stroke_color.as_deref(),
        )),
        CoreElement::Ellipse {
            stroke_width,
            fill,
            fill_color,
            stroke_color,
            ..
        } => ElementKind::Ellipse(shape(
            saved,
            *stroke_width,
            *fill,
            fill_color.as_deref(),
            stroke_color.as_deref(),
        )),
        CoreElement::Triangle {
            stroke_width,
            fill,
            fill_color,
            stroke_color,
            ..
        } => ElementKind::Triangle(shape(
            saved,
            *stroke_width,
            *fill,
            fill_color.as_deref(),
            stroke_color.as_deref(),
        )),
    };
    element
}

/// A rectangle, ellipse, triangle or line (`sdk-document.ts:520-538`): the
/// saved paint, its colours while they still encode to the file's.
fn shape(
    saved: &Saved<'_>,
    stroke_width: i64,
    filled: bool,
    fill_color: Option<&str>,
    stroke_color: Option<&str>,
) -> Shape {
    let paint = saved.paint;
    // A colour of `null` would also be decoded to no value, and then
    // `...saved.paint` keeps the saved colour, as `None` here does.
    let fill = lossless(
        paint.and_then(|paint| paint.fill_color.clone()),
        fill_color.map(|value| Some(value.to_owned())),
        |value| value.filter(|_| filled).and_then(|value| sdk_colour(value)),
        |value| from_sdk_colour(Some(value)),
    );
    let stroke = lossless(
        paint.and_then(|paint| paint.stroke_color.clone()),
        stroke_color.map(|value| Some(value.to_owned())),
        |value| value.and_then(|value| sdk_colour(value)),
        |value| from_sdk_colour(Some(value)),
    );
    Shape {
        stroke_width: from_mm(stroke_width as f64),
        filled,
        // ...saved.paint, then the colours when they have a value.
        fill_color: fill.or_else(|| paint.and_then(|paint| paint.fill_color.clone())),
        stroke_color: stroke.or_else(|| paint.and_then(|paint| paint.stroke_color.clone())),
        stroke_dash: paint.and_then(|paint| paint.stroke_dash),
        stroke_cap: paint.and_then(|paint| paint.stroke_cap),
        stroke_join: paint.and_then(|paint| paint.stroke_join),
        corner_radius: paint.and_then(|paint| paint.corner_radius),
        fill_gradient: saved.fill_gradient.cloned(),
        fill_pattern: saved.fill_pattern.cloned(),
        ..Shape::default()
    }
}

/// The template (`sdk-document.ts:556-571`): the editor state's with the
/// file's fields and labels, its derived columns taken out again
/// (`restoreTemplate`, `editor-metadata.ts:129-140`), or the file's fields
/// alone.
fn template(document: &Document, state: &EditorState) -> Option<Template> {
    let fields: Vec<String> = document
        .fields
        .iter()
        .map(|field| field.key.clone())
        .collect();
    let labels: BTreeMap<String, String> = document
        .fields
        .iter()
        .map(|field| (field.key.clone(), field.label.clone()))
        .collect();
    match &state.template {
        Some(saved) => {
            let mut template = saved.clone();
            if !fields.is_empty() {
                template.fields = fields;
            }
            let mut merged = saved.field_labels.clone().unwrap_or_default();
            merged.extend(labels);
            template.field_labels = Some(merged);
            let derived: BTreeSet<&str> = template
                .derived
                .iter()
                .flatten()
                .map(|item| item.name.as_str())
                .collect();
            if !derived.is_empty() {
                template
                    .fields
                    .retain(|field| !derived.contains(field.as_str()));
                for record in &mut template.records {
                    record.retain(|key, _| !derived.contains(key.as_str()));
                }
            }
            Some(template)
        }
        None if !fields.is_empty() => Some(Template {
            fields,
            quantity_field: None,
            field_labels: Some(labels),
            records: Vec::new(),
            current_record: 0,
            derived: None,
        }),
        None => None,
    }
}
