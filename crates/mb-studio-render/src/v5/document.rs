// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::v5::limits::ProcessingLimits;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// The newest document version this SDK writes and reads. Version 4 documents remain readable:
/// v5 only adds optional fields, and a v4 document that uses one of them is rejected.
pub const DOCUMENT_VERSION: u8 = 5;
/// Every document version `Document::validate` accepts.
pub const SUPPORTED_DOCUMENT_VERSIONS: &[u8] = &[4, 5];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Document {
    pub version: u8,
    pub name: String,
    pub media: Media,
    pub coordinate_system: CoordinateSystem,
    #[serde(default)]
    pub elements: Vec<Element>,
    #[serde(default)]
    pub resources: Vec<Resource>,
    #[serde(default)]
    pub fields: Vec<Field>,
    #[serde(default)]
    pub extensions: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Media {
    pub width: i64,
    pub height: i64,
    pub unit: Unit,
    pub dpi: u16,
    pub orientation: Orientation,
    pub printable_bounds: Bounds,
    pub shape: MediaShape,
    #[serde(default)]
    pub continuous: bool,
    #[serde(default)]
    pub zones: Vec<Zone>,
    /// v5: page colour (`#RRGGBB`) painted under every element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Unit {
    Micrometre,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Orientation {
    Portrait,
    Landscape,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MediaShape {
    Rectangle,
    Round,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rounding {
    HalfAwayFromZero,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CoordinateSystem {
    pub unit: Unit,
    pub origin: Origin,
    pub rounding: Rounding,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Origin {
    TopLeft,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bounds {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Zone {
    pub id: String,
    pub bounds: Bounds,
    #[serde(default)]
    pub clone_of: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Transform {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
    #[serde(default)]
    pub rotation_millidegrees: i32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Constraints {
    #[serde(default)]
    pub preserve_aspect: bool,
    #[serde(default)]
    pub zone: Option<String>,
}

fn default_quiet_zone() -> u8 {
    4
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Element {
    Text {
        #[serde(flatten)]
        common: Common,
        text: String,
        #[serde(default)]
        font_resource: Option<String>,
        font_size: i64,
        horizontal_align: HorizontalAlign,
        vertical_align: VerticalAlign,
        overflow: TextOverflow,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        /// v5: ink colour, `#RRGGBB`; black when absent.
        color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        /// v5: extra space after every character, in micrometres (may be negative).
        letter_spacing: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        /// v5: baseline-to-baseline distance as thousandths of the font size; 1000 when absent.
        line_height_permille: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        /// v5: `italic` slants an upright face; an italic face is drawn as it is.
        font_style: Option<FontStyle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        /// v5: a line under each line of text, at the font's underline position.
        underline: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        /// v5: the text in styled pieces. Their texts join to exactly `text`, and each piece
        /// falls back to the element's own face, size, colour and styling for what it leaves out.
        runs: Option<Vec<TextRun>>,
    },
    Image {
        #[serde(flatten)]
        common: Common,
        resource: String,
        #[serde(default)]
        crop: Option<Bounds>,
    },
    Svg {
        #[serde(flatten)]
        common: Common,
        resource: String,
    },
    Line {
        #[serde(flatten)]
        common: Common,
        stroke_width: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        /// v5: stroke colour, `#RRGGBB`; black when absent.
        stroke_color: Option<String>,
    },
    Rectangle {
        #[serde(flatten)]
        common: Common,
        stroke_width: i64,
        #[serde(default)]
        fill: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        /// v5: fill colour when `fill` is set, `#RRGGBB`; black when absent.
        fill_color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        /// v5: outline colour. A filled shape gets an outline only when this is set.
        stroke_color: Option<String>,
    },
    Ellipse {
        #[serde(flatten)]
        common: Common,
        stroke_width: i64,
        #[serde(default)]
        fill: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        /// v5: fill colour when `fill` is set, `#RRGGBB`; black when absent.
        fill_color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        /// v5: outline colour. A filled shape gets an outline only when this is set.
        stroke_color: Option<String>,
    },
    Triangle {
        #[serde(flatten)]
        common: Common,
        stroke_width: i64,
        #[serde(default)]
        fill: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        /// v5: fill colour when `fill` is set, `#RRGGBB`; black when absent.
        fill_color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        /// v5: outline colour. A filled shape gets an outline only when this is set.
        stroke_color: Option<String>,
    },
    Barcode {
        #[serde(flatten)]
        common: Common,
        data: String,
        symbology: BarcodeSymbology,
        #[serde(default)]
        human_readable: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        /// v5: bar colour, `#RRGGBB`; black when absent.
        color: Option<String>,
    },
    QrCode {
        #[serde(flatten)]
        common: Common,
        data: String,
        error_correction: QrCorrection,
        /// Blank modules around the symbol. The standard asks for 4; scanners struggle below 2.
        #[serde(default = "default_quiet_zone")]
        quiet_zone: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        /// v5: module colour, `#RRGGBB`; black when absent.
        color: Option<String>,
    },
    Group {
        #[serde(flatten)]
        common: Common,
        children: Vec<String>,
    },
}
/// A piece of a text element with its own character settings (document v5). Paragraph settings
/// (alignment, line height, overflow) stay on the element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TextRun {
    pub text: String,
    /// Face for this piece; bold and other weights are faces of their own. Absent means the
    /// element's face; `null` means the built-in face, even when the element embeds one.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub font_resource: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_style: Option<FontStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<i64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Common {
    pub id: String,
    pub transform: Transform,
    pub z_order: i32,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub constraints: Option<Constraints>,
    /// v5: element opacity in thousandths; fully opaque when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity_permille: Option<u16>,
}
/// Keeps a field that is present but `null` apart from one that is absent.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(deserializer).map(Some)
}
fn yes() -> bool {
    true
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HorizontalAlign {
    Left,
    Center,
    Right,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VerticalAlign {
    Top,
    Middle,
    Bottom,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FontStyle {
    Normal,
    Italic,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TextOverflow {
    NoWrap,
    WordWrap,
    Clip,
    ShrinkToFit,
    AutoHeight,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BarcodeSymbology {
    Code128,
    Ean13,
    UpcA,
    Code39,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum QrCorrection {
    L,
    M,
    Q,
    H,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub key: String,
    pub label: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Resource {
    pub id: String,
    pub media_type: String,
    pub sha256: String,
    pub data_base64: String,
}
impl Resource {
    pub fn decoded_bytes(&self) -> Option<Vec<u8>> {
        decode_base64(&self.data_base64)
    }

    pub fn decoded_bytes_with_limits(
        &self,
        limits: &ProcessingLimits,
    ) -> Result<Vec<u8>, ResourceDecodeError> {
        let encoded = self.data_base64.len();
        if encoded > limits.max_resource_bytes {
            return Err(ResourceDecodeError::EncodedTooLarge);
        }
        let payload = base64_payload(&self.data_base64);
        let estimated =
            estimated_decoded_len(payload).ok_or(ResourceDecodeError::DecodedTooLarge)?;
        if estimated > limits.max_decoded_resource_bytes {
            return Err(ResourceDecodeError::DecodedTooLarge);
        }
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(payload)
            .map_err(|_| ResourceDecodeError::Invalid)?;
        if decoded.len() > limits.max_decoded_resource_bytes {
            return Err(ResourceDecodeError::DecodedTooLarge);
        }
        Ok(decoded)
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ResourceDecodeError {
    #[error("encoded resource exceeds configured limit")]
    EncodedTooLarge,
    #[error("decoded resource exceeds configured limit")]
    DecodedTooLarge,
    #[error("invalid base64 resource")]
    Invalid,
}

#[derive(Debug, Error, PartialEq)]
pub enum ValidationError {
    #[error("document version must be 4 or 5")]
    Version,
    #[error("version 4 document uses a version 5 field: {0}")]
    NeedsVersion5(String),
    #[error("colour must be #RRGGBB: {0}")]
    Color(String),
    #[error("document name must not be empty")]
    Name,
    #[error("media dimensions, DPI and printable bounds must be positive and contained")]
    Media,
    #[error("duplicate or empty identifier: {0}")]
    DuplicateId(String),
    #[error("missing resource: {0}")]
    MissingResource(String),
    #[error("resource hash mismatch: {0}")]
    ResourceHash(String),
    #[error("invalid resource encoding: {0}")]
    ResourceEncoding(String),
    #[error("element geometry must be positive: {0}")]
    Geometry(String),
    #[error("extension key must be namespaced: {0}")]
    ExtensionNamespace(String),
    #[error("invalid zone: {0}")]
    Zone(String),
    #[error("invalid group/reference: {0}")]
    Reference(String),
    #[error("group or zone cycle: {0}")]
    Cycle(String),
    #[error("resource has incompatible media type: {0}")]
    ResourceMedia(String),
    #[error("invalid element property: {0}")]
    Element(String),
    #[error("text runs must be non-empty pieces that join to the element's text: {0}")]
    TextRuns(String),
    #[error("document exceeds processing limit: {0}")]
    Limit(&'static str),
}

impl Document {
    pub fn from_json(input: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(input)
    }
    pub fn validate(&self) -> Result<(), Vec<ValidationError>> {
        self.validate_with_limits(&ProcessingLimits::default())
    }

    pub fn validate_with_limits(
        &self,
        limits: &ProcessingLimits,
    ) -> Result<(), Vec<ValidationError>> {
        let _span = tracing::debug_span!(
            "label.validate",
            element_count = self.elements.len(),
            resource_count = self.resources.len()
        )
        .entered();
        let mut e = Vec::new();
        if self.elements.len() > limits.max_elements {
            e.push(ValidationError::Limit("elements"));
        }
        if self.resources.len() > limits.max_resources {
            e.push(ValidationError::Limit("resources"));
        }
        if !e.is_empty() {
            return Err(e);
        }
        let mut total_encoded = 0usize;
        let mut total_decoded = 0usize;
        for resource in &self.resources {
            total_encoded = match total_encoded.checked_add(resource.data_base64.len()) {
                Some(value) => value,
                None => {
                    e.push(ValidationError::Limit("total encoded resource bytes"));
                    break;
                }
            };
            let Some(decoded) = estimated_decoded_len(base64_payload(&resource.data_base64)) else {
                e.push(ValidationError::Limit("total decoded resource bytes"));
                break;
            };
            total_decoded = match total_decoded.checked_add(decoded) {
                Some(value) => value,
                None => {
                    e.push(ValidationError::Limit("total decoded resource bytes"));
                    break;
                }
            };
            if resource.data_base64.len() > limits.max_resource_bytes {
                e.push(ValidationError::Limit("encoded resource bytes"));
            }
            if decoded > limits.max_decoded_resource_bytes {
                e.push(ValidationError::Limit("decoded resource bytes"));
            }
        }
        if total_encoded > limits.max_output_bytes {
            e.push(ValidationError::Limit("total encoded resource bytes"));
        }
        if total_decoded > limits.max_output_bytes {
            e.push(ValidationError::Limit("total decoded resource bytes"));
        }
        if !e.is_empty() {
            return Err(e);
        }
        if !SUPPORTED_DOCUMENT_VERSIONS.contains(&self.version) {
            e.push(ValidationError::Version)
        };
        if self.version == 4
            && let Some(place) = self.version_5_field()
        {
            e.push(ValidationError::NeedsVersion5(place))
        }
        if let Some(colour) = &self.media.background
            && !is_hex_colour(colour)
        {
            e.push(ValidationError::Color("media background".into()))
        }
        if self.name.is_empty() {
            e.push(ValidationError::Name)
        }
        let b = self.media.printable_bounds;
        if self.media.width <= 0
            || self.media.height <= 0
            || self.media.dpi == 0
            || b.width <= 0
            || b.height <= 0
            || b.x < 0
            || b.y < 0
            || !bounds_fit(b, self.media.width, self.media.height)
        {
            e.push(ValidationError::Media)
        }
        let mut ids = BTreeSet::new();
        let resources: BTreeSet<_> = self.resources.iter().map(|r| r.id.as_str()).collect();
        let resource_map: BTreeMap<_, _> =
            self.resources.iter().map(|r| (r.id.as_str(), r)).collect();
        for r in &self.resources {
            if r.id.is_empty() || !ids.insert(r.id.clone()) {
                e.push(ValidationError::DuplicateId(r.id.clone()))
            };
            if r.sha256.len() != 64
                || !r
                    .sha256
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            {
                e.push(ValidationError::ResourceHash(r.id.clone()))
            }
            match r.decoded_bytes_with_limits(limits) {
                Ok(bytes) => {
                    let actual = format!("{:x}", Sha256::digest(bytes));
                    if actual != r.sha256 {
                        e.push(ValidationError::ResourceHash(r.id.clone()))
                    }
                }
                Err(ResourceDecodeError::Invalid) => {
                    e.push(ValidationError::ResourceEncoding(r.id.clone()))
                }
                Err(ResourceDecodeError::EncodedTooLarge) => {
                    e.push(ValidationError::Limit("encoded resource bytes"))
                }
                Err(ResourceDecodeError::DecodedTooLarge) => {
                    e.push(ValidationError::Limit("decoded resource bytes"))
                }
            }
        }
        let mut zone_ids = BTreeSet::new();
        for z in &self.media.zones {
            if z.id.is_empty() || !zone_ids.insert(z.id.as_str()) {
                e.push(ValidationError::Zone(z.id.clone()))
            }
            let b = z.bounds;
            if b.width <= 0
                || b.height <= 0
                || b.x < 0
                || b.y < 0
                || !bounds_fit(b, self.media.width, self.media.height)
            {
                e.push(ValidationError::Zone(z.id.clone()))
            }
        }
        for z in &self.media.zones {
            if let Some(parent) = &z.clone_of
                && !zone_ids.contains(parent.as_str())
            {
                e.push(ValidationError::Reference(format!(
                    "zone {} clones missing {parent}",
                    z.id
                )))
            }
        }
        for z in &self.media.zones {
            let mut seen = BTreeSet::new();
            let mut next = Some(z.id.as_str());
            while let Some(id) = next {
                if !seen.insert(id) {
                    e.push(ValidationError::Cycle(format!("zone {id}")));
                    break;
                }
                next = self
                    .media
                    .zones
                    .iter()
                    .find(|x| x.id == id)
                    .and_then(|x| x.clone_of.as_deref())
            }
        }
        let element_ids: BTreeSet<_> = self
            .elements
            .iter()
            .map(|x| x.common().id.as_str())
            .collect();
        let group_ids: BTreeSet<_> = self
            .elements
            .iter()
            .filter_map(|x| {
                if matches!(x, Element::Group { .. }) {
                    Some(x.common().id.as_str())
                } else {
                    None
                }
            })
            .collect();
        for x in &self.elements {
            let c = x.common();
            if c.id.is_empty() || !ids.insert(c.id.clone()) {
                e.push(ValidationError::DuplicateId(c.id.clone()))
            };
            if c.transform.width <= 0 || c.transform.height <= 0 {
                e.push(ValidationError::Geometry(c.id.clone()))
            };
            if !(-360_000..=360_000).contains(&c.transform.rotation_millidegrees) {
                e.push(ValidationError::Element(c.id.clone()))
            }
            for id in x.resource_ids() {
                if !resources.contains(id) {
                    e.push(ValidationError::MissingResource(id.into()))
                }
            }
            if let Some(group) = &c.group_id
                && !group_ids.contains(group.as_str())
            {
                e.push(ValidationError::Reference(format!(
                    "{} has missing/non-group parent {group}",
                    c.id
                )))
            }
            if let Some(group) = &c.group_id
                && let Some(Element::Group { children, .. }) = self
                    .elements
                    .iter()
                    .find(|element| element.common().id == *group)
                && !children.contains(&c.id)
            {
                e.push(ValidationError::Reference(format!(
                    "{} names parent {group}, but is absent from its children",
                    c.id
                )))
            }
            if let Some(zone) = c.constraints.as_ref().and_then(|x| x.zone.as_ref())
                && !zone_ids.contains(zone.as_str())
            {
                e.push(ValidationError::Reference(format!(
                    "{} uses missing zone {zone}",
                    c.id
                )))
            }
            match x {
                Element::Text {
                    text,
                    font_resource,
                    font_size,
                    runs,
                    ..
                } => {
                    if *font_size <= 0
                        || runs
                            .iter()
                            .flatten()
                            .any(|run| run.font_size.is_some_and(|size| size <= 0))
                    {
                        e.push(ValidationError::Element(c.id.clone()))
                    }
                    let faces = font_resource.iter().chain(
                        runs.iter()
                            .flatten()
                            .filter_map(|run| run.font_resource.as_ref()?.as_ref()),
                    );
                    for id in faces {
                        if let Some(r) = resource_map.get(id.as_str())
                            && !r.media_type.starts_with("font/")
                        {
                            e.push(ValidationError::ResourceMedia(id.clone()))
                        }
                    }
                    if let Some(runs) = runs
                        && !runs_join_to(runs, text)
                    {
                        e.push(ValidationError::TextRuns(c.id.clone()))
                    }
                }
                Element::Image { resource, crop, .. } => {
                    if let Some(r) = resource_map.get(resource.as_str())
                        && !matches!(r.media_type.as_str(), "image/png" | "image/jpeg")
                    {
                        e.push(ValidationError::ResourceMedia(resource.clone()))
                    }
                    if crop.is_some_and(|b| b.width <= 0 || b.height <= 0) {
                        e.push(ValidationError::Element(c.id.clone()))
                    }
                }
                Element::Svg { resource, .. } => {
                    if let Some(r) = resource_map.get(resource.as_str())
                        && r.media_type != "image/svg+xml"
                    {
                        e.push(ValidationError::ResourceMedia(resource.clone()))
                    }
                }
                Element::Line { stroke_width, .. } => {
                    if *stroke_width <= 0 {
                        e.push(ValidationError::Element(c.id.clone()))
                    }
                }
                Element::Rectangle {
                    stroke_width, fill, ..
                }
                | Element::Ellipse {
                    stroke_width, fill, ..
                }
                | Element::Triangle {
                    stroke_width, fill, ..
                } => {
                    // v5 lets a filled shape go without an outline.
                    let minimum = if *fill && self.version >= 5 { 0 } else { 1 };
                    if *stroke_width < minimum {
                        e.push(ValidationError::Element(c.id.clone()))
                    }
                }
                Element::Group { children, .. } => {
                    let mut unique = BTreeSet::new();
                    for child in children {
                        if child == &c.id
                            || !element_ids.contains(child.as_str())
                            || !unique.insert(child)
                        {
                            e.push(ValidationError::Reference(format!(
                                "group {} child {child}",
                                c.id
                            )))
                        } else if self
                            .elements
                            .iter()
                            .find(|e| e.common().id == *child)
                            .and_then(|e| e.common().group_id.as_deref())
                            != Some(c.id.as_str())
                        {
                            e.push(ValidationError::Reference(format!(
                                "group {} and child {child} disagree",
                                c.id
                            )))
                        }
                    }
                }
                _ => {}
            }
        }
        for x in &self.elements {
            let id = &x.common().id;
            if x.colours().iter().any(|colour| !is_hex_colour(colour)) {
                e.push(ValidationError::Color(id.clone()))
            }
            if x.common()
                .opacity_permille
                .is_some_and(|value| value > 1000)
            {
                e.push(ValidationError::Element(id.clone()))
            }
            if let Element::Text {
                line_height_permille: Some(value),
                ..
            } = x
                && !(100..=10_000).contains(value)
            {
                e.push(ValidationError::Element(id.clone()))
            }
        }
        for x in &self.elements {
            let mut seen = BTreeSet::new();
            let mut next = Some(x.common().id.as_str());
            while let Some(id) = next {
                if !seen.insert(id) {
                    e.push(ValidationError::Cycle(format!("group {id}")));
                    break;
                }
                next = self
                    .elements
                    .iter()
                    .find(|e| e.common().id == id)
                    .and_then(|e| e.common().group_id.as_deref())
            }
        }
        for k in self.extensions.keys() {
            let valid_part = |part: &str| {
                !part.is_empty()
                    && part.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')
                    })
            };
            if k.split_once(':')
                .is_none_or(|(namespace, name)| !valid_part(namespace) || !valid_part(name))
            {
                e.push(ValidationError::ExtensionNamespace(k.clone()))
            }
        }
        if e.is_empty() { Ok(()) } else { Err(e) }
    }
}

impl Document {
    /// Where a document first relies on version 5, as `element-id: field`, or `None` when it reads as v4.
    pub fn version_5_field(&self) -> Option<String> {
        if self.media.background.is_some() {
            return Some("media: background".into());
        }
        self.elements.iter().find_map(|element| {
            element
                .version_5_field()
                .map(|field| format!("{}: {field}", element.common().id))
        })
    }
}

/// `#RRGGBB`, the only colour form documents carry, so every reader agrees on the value.
pub fn is_hex_colour(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Parses `#RRGGBB` into its channels; `None` for anything else.
pub fn parse_hex_colour(value: &str) -> Option<[u8; 3]> {
    if !is_hex_colour(value) {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(&value[at..at + 2], 16).ok();
    Some([channel(1)?, channel(3)?, channel(5)?])
}

/// At least one run, none empty, and together exactly `text`, so readers that ignore runs
/// print the same characters.
fn runs_join_to(runs: &[TextRun], text: &str) -> bool {
    let mut rest = text;
    for run in runs {
        match rest.strip_prefix(run.text.as_str()) {
            Some(after) if !run.text.is_empty() => rest = after,
            _ => return false,
        }
    }
    !runs.is_empty() && rest.is_empty()
}

fn bounds_fit(bounds: Bounds, width: i64, height: i64) -> bool {
    bounds
        .x
        .checked_add(bounds.width)
        .is_some_and(|right| right <= width)
        && bounds
            .y
            .checked_add(bounds.height)
            .is_some_and(|bottom| bottom <= height)
}

impl Element {
    pub(crate) fn common(&self) -> &Common {
        match self {
            Self::Text { common, .. }
            | Self::Image { common, .. }
            | Self::Svg { common, .. }
            | Self::Line { common, .. }
            | Self::Rectangle { common, .. }
            | Self::Ellipse { common, .. }
            | Self::Triangle { common, .. }
            | Self::Barcode { common, .. }
            | Self::QrCode { common, .. }
            | Self::Group { common, .. } => common,
        }
    }
    pub(crate) fn common_mut(&mut self) -> &mut Common {
        match self {
            Self::Text { common, .. }
            | Self::Image { common, .. }
            | Self::Svg { common, .. }
            | Self::Line { common, .. }
            | Self::Rectangle { common, .. }
            | Self::Ellipse { common, .. }
            | Self::Triangle { common, .. }
            | Self::Barcode { common, .. }
            | Self::QrCode { common, .. }
            | Self::Group { common, .. } => common,
        }
    }
    /// Every colour the element names, so validation can check their format in one place.
    pub(crate) fn colours(&self) -> Vec<&str> {
        match self {
            Self::Text { color, runs, .. } => color
                .iter()
                .chain(runs.iter().flatten().filter_map(|run| run.color.as_ref()))
                .map(String::as_str)
                .collect(),
            Self::Barcode { color, .. } | Self::QrCode { color, .. } => {
                color.iter().map(String::as_str).collect()
            }
            Self::Line { stroke_color, .. } => stroke_color.iter().map(String::as_str).collect(),
            Self::Rectangle {
                fill_color,
                stroke_color,
                ..
            }
            | Self::Ellipse {
                fill_color,
                stroke_color,
                ..
            }
            | Self::Triangle {
                fill_color,
                stroke_color,
                ..
            } => fill_color
                .iter()
                .chain(stroke_color)
                .map(String::as_str)
                .collect(),
            Self::Image { .. } | Self::Svg { .. } | Self::Group { .. } => vec![],
        }
    }
    /// Names the first field that only version 5 defines, if the element sets one.
    fn version_5_field(&self) -> Option<&'static str> {
        if self.common().opacity_permille.is_some() {
            return Some("opacityPermille");
        }
        if !self.colours().is_empty() {
            return Some("colour");
        }
        match self {
            Self::Text {
                letter_spacing: Some(_),
                ..
            } => Some("letterSpacing"),
            Self::Text {
                line_height_permille: Some(_),
                ..
            } => Some("lineHeightPermille"),
            Self::Text {
                font_style: Some(_),
                ..
            } => Some("fontStyle"),
            Self::Text {
                underline: Some(_), ..
            } => Some("underline"),
            Self::Text { runs: Some(_), .. } => Some("runs"),
            _ => None,
        }
    }
    fn resource_ids(&self) -> Vec<&str> {
        match self {
            Self::Text {
                font_resource,
                runs,
                ..
            } => font_resource
                .iter()
                .chain(
                    runs.iter()
                        .flatten()
                        .filter_map(|run| run.font_resource.as_ref()?.as_ref()),
                )
                .map(String::as_str)
                .collect(),
            Self::Image { resource, .. } | Self::Svg { resource, .. } => vec![resource],
            _ => vec![],
        }
    }
}

fn decode_base64(s: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD
        .decode(base64_payload(s))
        .ok()
}

fn base64_payload(s: &str) -> &str {
    s.strip_prefix("data:")
        .and_then(|value| value.split_once(',').map(|(_, payload)| payload))
        .unwrap_or(s)
}

fn estimated_decoded_len(payload: &str) -> Option<usize> {
    payload.len().checked_add(3)?.checked_div(4)?.checked_mul(3)
}
