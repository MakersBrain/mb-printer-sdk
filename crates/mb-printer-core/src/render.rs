// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::document::{
    BarcodeSymbology, Bounds, Common, Document, Element, FontStyle, HorizontalAlign, TextOverflow,
    VerticalAlign,
};
use crate::raster::{Dither, GrayRaster, MonoRaster};
use crate::{
    capabilities::{Alignment, PrinterDefinition, Protocol},
    limits::ProcessingLimits,
    media, protocol,
};
use font8x8::{BASIC_FONTS, UnicodeFonts};
use qrcode::{EcLevel, QrCode};
use serde::Serialize;
use thiserror::Error;

mod runs;

#[derive(Debug, Error)]
pub enum RenderError {
    #[error("document validation failed: {0}")]
    Validation(String),
    #[error("canvas is too large")]
    TooLarge,
    #[error("unsupported resource element: {0}")]
    Resource(String),
    #[error("invalid barcode data: {0}")]
    Barcode(String),
    #[error("QR data is invalid or too large")]
    Qr,
    #[error("embedded font is invalid: {0}")]
    Font(String),
}
#[derive(Debug, Clone, Copy)]
pub struct RenderOptions {
    pub dither: Dither,
    pub max_pixels: u64,
}
impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            dither: Dither::Threshold(128),
            max_pixels: 100_000_000,
        }
    }
}

pub const LAYOUT_VERSION: &str = "mb-printer-layout-v1";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasuredElementBounds {
    pub instance_id: String,
    pub source_element_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zone_id: Option<String>,
    pub bounds: Bounds,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentMeasurement {
    pub elements: Vec<MeasuredElementBounds>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_bounds: Option<Bounds>,
    pub layout_version: &'static str,
}

/// Resolve the canonical document dither extension for every host target.
pub fn options_for_document(document: &Document) -> RenderOptions {
    let setting = document.extensions.get("makersbrain.render:dither");
    let algorithm = setting
        .and_then(|value| value.get("algorithm"))
        .and_then(serde_json::Value::as_str);
    let threshold = setting
        .and_then(|value| value.get("threshold"))
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| u8::try_from(value).ok())
        .unwrap_or(128);
    let dither = match algorithm {
        Some("auto") => Dither::Auto,
        Some("threshold") => Dither::Threshold(threshold),
        Some("bayer") => Dither::Bayer4,
        Some("floyd-steinberg") => Dither::FloydSteinberg,
        Some("atkinson") => Dither::Atkinson,
        Some(_) | None => RenderOptions::default().dither,
    };
    RenderOptions {
        dither,
        ..Default::default()
    }
}
pub fn micrometres_to_dots(value: i64, dpi: u16) -> i64 {
    round_ratio(value as i128 * dpi as i128, 25_400)
}
fn round_ratio(n: i128, d: i128) -> i64 {
    let sign = if n < 0 { -1 } else { 1 };
    let n = n.abs();
    (sign * ((n + d / 2) / d)) as i64
}
pub fn render(doc: &Document, options: RenderOptions) -> Result<MonoRaster, RenderError> {
    render_with_limits(doc, options, &ProcessingLimits::default())
}

/// Render with an explicit decoded resource pixel limit.
pub fn render_with_resource_limit(
    doc: &Document,
    options: RenderOptions,
    max_resource_pixels: u64,
) -> Result<MonoRaster, RenderError> {
    let limits = ProcessingLimits {
        max_resource_pixels,
        ..ProcessingLimits::default()
    };
    render_with_limits(doc, options, &limits)
}

pub fn render_with_limits(
    doc: &Document,
    mut options: RenderOptions,
    limits: &ProcessingLimits,
) -> Result<MonoRaster, RenderError> {
    doc.validate_with_limits(limits).map_err(|e| {
        RenderError::Validation(
            e.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        )
    })?;
    let w = micrometres_to_dots(doc.media.width, doc.media.dpi);
    let h = micrometres_to_dots(doc.media.height, doc.media.dpi);
    let (Ok(width), Ok(height)) = (u32::try_from(w), u32::try_from(h)) else {
        return Err(RenderError::TooLarge);
    };
    options.max_pixels = options.max_pixels.min(limits.max_canvas_pixels);
    let canvas_pixels = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or(RenderError::TooLarge)?;
    let mut budget = RenderBudget::new(limits.max_total_pixels);
    budget.add(canvas_pixels)?;
    budget.add(canvas_pixels)?;
    let paper = doc
        .media
        .background
        .as_deref()
        .and_then(crate::document::parse_hex_colour)
        .map_or(255, crate::resources::rec709_luma);
    let mut canvas = GrayRaster::try_new(width, height, paper, options.max_pixels)
        .map_err(|_| RenderError::TooLarge)?;
    let mut elements: Vec<_> = doc.elements.iter().collect();
    elements.sort_by_key(|e| common(e).z_order);
    for e in elements {
        if effectively_visible(e, doc) {
            let source = effective_zone(e, doc);
            draw(
                &mut canvas,
                e,
                doc.media.dpi,
                doc,
                source,
                limits,
                &mut budget,
            )?;
            if let Some(source) = source {
                for zone in &doc.media.zones {
                    if zone.id != source && zone_clones(&doc.media.zones, &zone.id, source) {
                        draw(
                            &mut canvas,
                            e,
                            doc.media.dpi,
                            doc,
                            Some(&zone.id),
                            limits,
                            &mut budget,
                        )?
                    }
                }
            }
        }
    }
    canvas
        .dither(options.dither)
        .map_err(|_| RenderError::TooLarge)
}

/// Measure physical ink bounds with the same placement and drawing code used by rendering.
/// The temporary canvas grows past the authored cut line so unrotated auto-height text is not
/// clipped by the current finite media height.
pub fn measure_with_limits(
    doc: &Document,
    limits: &ProcessingLimits,
) -> Result<DocumentMeasurement, RenderError> {
    doc.validate_with_limits(limits).map_err(|errors| {
        RenderError::Validation(
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        )
    })?;
    let width = u32::try_from(micrometres_to_dots(doc.media.width, doc.media.dpi))
        .map_err(|_| RenderError::TooLarge)?;
    let height = measurement_height_dots(doc, limits)?;
    let canvas_pixels = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or(RenderError::TooLarge)?;
    if canvas_pixels > limits.max_canvas_pixels {
        return Err(RenderError::TooLarge);
    }

    let mut elements = Vec::new();
    let mut ordered: Vec<_> = doc.elements.iter().collect();
    ordered.sort_by_key(|element| common(element).z_order);
    for element in ordered {
        if matches!(element, Element::Group { .. }) || !effectively_visible(element, doc) {
            continue;
        }
        let source = effective_zone(element, doc);
        let mut placements = vec![source.map(str::to_owned)];
        if let Some(source_id) = source {
            placements.extend(
                doc.media
                    .zones
                    .iter()
                    .filter(|zone| {
                        zone.id != source_id && zone_clones(&doc.media.zones, &zone.id, source_id)
                    })
                    .map(|zone| Some(zone.id.clone())),
            );
        }
        for zone_id in placements {
            let mut layer = GrayRaster::try_new(width, height, 255, limits.max_canvas_pixels)
                .map_err(|_| RenderError::TooLarge)?;
            let mut budget = RenderBudget::new(limits.max_total_pixels);
            draw_with(
                &mut layer,
                element,
                doc.media.dpi,
                doc,
                zone_id.as_deref(),
                limits,
                &mut budget,
                Mode::Mask,
            )?;
            if let Some(bounds) = gray_ink_bounds(&layer, doc.media.dpi) {
                let source_id = common(element).id.clone();
                let instance_id = zone_id
                    .as_ref()
                    .map_or_else(|| source_id.clone(), |zone| format!("{source_id}@{zone}"));
                elements.push(MeasuredElementBounds {
                    instance_id,
                    source_element_id: source_id,
                    zone_id,
                    bounds,
                });
            }
        }
    }
    let content_bounds = elements
        .iter()
        .map(|element| element.bounds)
        .reduce(union_physical_bounds);
    Ok(DocumentMeasurement {
        elements,
        content_bounds,
        layout_version: LAYOUT_VERSION,
    })
}

fn measurement_height_dots(doc: &Document, limits: &ProcessingLimits) -> Result<u32, RenderError> {
    let mut bottom = micrometres_to_dots(doc.media.height, doc.media.dpi).max(1);
    for element in &doc.elements {
        if matches!(element, Element::Group { .. }) || !effectively_visible(element, doc) {
            continue;
        }
        let source = effective_zone(element, doc);
        let mut zones = vec![source];
        if let Some(source_id) = source {
            zones.extend(
                doc.media
                    .zones
                    .iter()
                    .filter(|zone| {
                        zone.id != source_id && zone_clones(&doc.media.zones, &zone.id, source_id)
                    })
                    .map(|zone| Some(zone.id.as_str())),
            );
        }
        for zone in zones {
            let placement = placement_px(common(element), doc.media.dpi, doc, zone);
            let candidate = if placement.rotation_millidegrees == 0 {
                i64::from(placement.y)
                    + i64::from(
                        auto_height_dots(element, placement, doc, limits)?.unwrap_or(placement.h),
                    )
                    + i64::from(stroke_extension_dots(element, doc.media.dpi))
                    + 2
            } else {
                let diagonal = integer_sqrt_ceil(
                    u64::try_from(i64::from(placement.w).pow(2) + i64::from(placement.h).pow(2))
                        .unwrap_or(u64::MAX),
                );
                i64::from(placement.y + placement.h / 2)
                    + i64::try_from(diagonal.div_ceil(2)).map_err(|_| RenderError::TooLarge)?
                    + 3
            };
            bottom = bottom.max(candidate);
        }
    }
    u32::try_from(bottom.max(1)).map_err(|_| RenderError::TooLarge)
}

fn auto_height_dots(
    element: &Element,
    placement: Placement,
    doc: &Document,
    limits: &ProcessingLimits,
) -> Result<Option<i32>, RenderError> {
    if let Element::Text {
        runs: Some(runs),
        overflow: TextOverflow::AutoHeight,
        horizontal_align,
        vertical_align,
        line_height_permille,
        ..
    } = element
    {
        let layout = TextLayout {
            x: placement.x,
            y: placement.y,
            w: placement.w,
            h: placement.h,
            size: 1,
            horizontal: *horizontal_align,
            vertical: *vertical_align,
            overflow: TextOverflow::AutoHeight,
            spacing: 0,
            line_height_permille: line_height_permille.map(|permille| permille as i32),
            ink: Ink::BLACK,
            italic: false,
            underline: false,
        };
        let height = runs::height(layout, &text_defaults(element), runs, doc, limits)?;
        return Ok(Some(height.max(placement.h)));
    }
    let Element::Text {
        text,
        font_resource,
        font_size,
        overflow: TextOverflow::AutoHeight,
        letter_spacing,
        line_height_permille,
        ..
    } = element
    else {
        return Ok(None);
    };
    let size = micrometres_to_dots(*font_size, doc.media.dpi).max(8) as i32;
    let spacing = micrometres_to_dots(letter_spacing.unwrap_or(0), doc.media.dpi) as i32;
    // Same line boxes as drawing: CSS boxes of `pitch` with a line height, stacked em boxes without.
    let height = |count: i32, line_size: i32| match line_height_permille {
        Some(permille) => count * (line_size * *permille as i32 / 1000).max(1),
        None => count * line_size,
    };
    let lines = if let Some(id) = font_resource {
        let resource = doc
            .resources
            .iter()
            .find(|resource| resource.id == *id)
            .ok_or_else(|| RenderError::Resource(id.clone()))?;
        let bytes = sfnt_bytes(
            resource
                .decoded_bytes_with_limits(limits)
                .map_err(|_| RenderError::Font(id.clone()))?,
            limits,
        )?;
        let face = rustybuzz::Face::from_slice(&bytes, 0)
            .ok_or_else(|| RenderError::Font("cannot parse OpenType face".into()))?;
        height(
            embedded_wrap(&face, text, size, placement.w, spacing).len() as i32,
            size,
        )
    } else {
        let scale = (size / 8).max(1);
        let cell = (8 * scale + spacing).max(1);
        height(
            wrap(text, (placement.w / cell).max(1) as usize).len() as i32,
            8 * scale,
        )
    };
    Ok(Some(lines.max(placement.h)))
}

fn stroke_extension_dots(element: &Element, dpi: u16) -> i32 {
    match element {
        Element::Line { stroke_width, .. }
        | Element::Rectangle { stroke_width, .. }
        | Element::Ellipse { stroke_width, .. }
        | Element::Triangle { stroke_width, .. } => {
            (micrometres_to_dots(*stroke_width, dpi).max(1) as i32 + 1) / 2
        }
        _ => 0,
    }
}

fn gray_ink_bounds(raster: &GrayRaster, dpi: u16) -> Option<Bounds> {
    let mut left = raster.width;
    let mut top = raster.height;
    let mut right = 0;
    let mut bottom = 0;
    let mut found = false;
    for y in 0..raster.height {
        for x in 0..raster.width {
            if raster.pixels[(y * raster.width + x) as usize] < 255 {
                found = true;
                left = left.min(x);
                top = top.min(y);
                right = right.max(x + 1);
                bottom = bottom.max(y + 1);
            }
        }
    }
    found.then(|| {
        let x = dots_to_micrometres_floor(left, dpi);
        let y = dots_to_micrometres_floor(top, dpi);
        let right_um = dots_to_micrometres_ceil(right, dpi);
        let bottom_um = dots_to_micrometres_ceil(bottom, dpi);
        Bounds {
            x,
            y,
            width: right_um - x,
            height: bottom_um - y,
        }
    })
}

fn dots_to_micrometres_floor(value: u32, dpi: u16) -> i64 {
    i64::try_from(u128::from(value) * 25_400 / u128::from(dpi)).unwrap_or(i64::MAX)
}
fn dots_to_micrometres_ceil(value: u32, dpi: u16) -> i64 {
    i64::try_from((u128::from(value) * 25_400).div_ceil(u128::from(dpi))).unwrap_or(i64::MAX)
}
fn union_physical_bounds(left: Bounds, right: Bounds) -> Bounds {
    let x = left.x.min(right.x);
    let y = left.y.min(right.y);
    let right_edge = (left.x + left.width).max(right.x + right.width);
    let bottom_edge = (left.y + left.height).max(right.y + right.height);
    Bounds {
        x,
        y,
        width: right_edge - x,
        height: bottom_edge - y,
    }
}

fn effectively_visible(element: &Element, doc: &Document) -> bool {
    if !common(element).visible {
        return false;
    }
    let mut group = common(element).group_id.as_deref();
    for _ in 0..doc.elements.len() {
        let Some(parent) =
            group.and_then(|id| doc.elements.iter().find(|item| common(item).id == id))
        else {
            return group.is_none();
        };
        if !common(parent).visible {
            return false;
        }
        group = common(parent).group_id.as_deref();
    }
    group.is_none()
}
fn image_is_inverted(doc: &Document, element_id: &str) -> bool {
    doc.extensions
        .get("makersbrain.render:images")
        .and_then(|value| value.get(element_id))
        .and_then(|value| value.get("invert"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}
fn effective_zone<'a>(element: &'a Element, doc: &'a Document) -> Option<&'a str> {
    let mut current = Some(element);
    for _ in 0..=doc.elements.len() {
        let item = current?;
        if let Some(zone) = common(item)
            .constraints
            .as_ref()
            .and_then(|constraints| constraints.zone.as_deref())
        {
            return Some(zone);
        }
        current = common(item).group_id.as_deref().and_then(|id| {
            doc.elements
                .iter()
                .find(|candidate| common(candidate).id == id)
        });
    }
    None
}
/// Render, apply model rotation/head alignment, and pack for protocol planning.
pub fn render_for_printer(
    doc: &Document,
    printer: &PrinterDefinition,
    options: RenderOptions,
) -> Result<protocol::Raster, RenderError> {
    render_for_printer_with_limits(doc, printer, options, &ProcessingLimits::default())
}

pub fn render_for_printer_with_limits(
    doc: &Document,
    printer: &PrinterDefinition,
    options: RenderOptions,
    limits: &ProcessingLimits,
) -> Result<protocol::Raster, RenderError> {
    let mut raster = render_with_limits(doc, options, limits)?;
    let brother_media = (printer.protocol == Protocol::Brother)
        .then(|| {
            media::match_media(
                printer,
                doc.media.width as f64 / 1_000.,
                if doc.media.continuous {
                    0.
                } else {
                    doc.media.height as f64 / 1_000.
                },
            )
        })
        .flatten();
    if let Some(preset) = brother_media.as_ref()
        && let Some(printable_width) = preset.printable_width_dots
    {
        // Brother's DK descriptors locate a narrower printable strip on the
        // full head. Continuous stock has no fixed printable length, so retain
        // the requested feed length while fitting the artwork across the roll.
        let printable_height = preset
            .printable_length_dots
            .filter(|height| *height > 0)
            .unwrap_or(raster.height);
        raster = fit_mono_to_box(&raster, printable_width, printable_height)?;
    }
    if printer.rotated {
        raster = raster.rotate(crate::raster::Rotation::Clockwise90);
    }
    let head = printer
        .width_px()
        .ok_or_else(|| RenderError::Resource("printer has media-dependent head width".into()))?;
    let fit = match printer.alignment {
        Alignment::Left => crate::raster::Fit::Left,
        Alignment::Center => crate::raster::Fit::Center,
        Alignment::Right => crate::raster::Fit::Right,
    };
    let fitted_pixels = u64::from(head)
        .checked_mul(u64::from(raster.height))
        .ok_or(RenderError::TooLarge)?;
    if fitted_pixels > limits.max_canvas_pixels || fitted_pixels > limits.max_total_pixels {
        return Err(RenderError::TooLarge);
    }
    let fitted = if let Some(offset_right) = brother_media
        .as_ref()
        .and_then(|preset| preset.offset_right_dots)
    {
        let offset_right = i32::try_from(offset_right).map_err(|_| RenderError::TooLarge)?;
        raster.place_on_head(head, crate::raster::Fit::Right, -offset_right, 0)
    } else {
        raster.place_on_head_byte_aligned(head, fit, 0, 0)
    }
    .map_err(|_| RenderError::TooLarge)?;
    let data = fitted.pack_msb().map_err(|_| RenderError::TooLarge)?;
    Ok(protocol::Raster {
        width_bytes: head.div_ceil(8) as u16,
        height: fitted.height,
        data,
    })
}

fn fit_mono_to_box(image: &MonoRaster, width: u32, height: u32) -> Result<MonoRaster, RenderError> {
    if width == 0 || height == 0 || image.width == 0 || image.height == 0 {
        return Err(RenderError::TooLarge);
    }
    let scale_by_width =
        u64::from(width) * u64::from(image.height) <= u64::from(height) * u64::from(image.width);
    let (scaled_width, scaled_height) = if scale_by_width {
        (
            width,
            ((u64::from(image.height) * u64::from(width) + u64::from(image.width) / 2)
                / u64::from(image.width)) as u32,
        )
    } else {
        (
            ((u64::from(image.width) * u64::from(height) + u64::from(image.height) / 2)
                / u64::from(image.height)) as u32,
            height,
        )
    };
    let mut scaled = MonoRaster::try_new(
        scaled_width.max(1),
        scaled_height.max(1),
        u64::from(width) * u64::from(height),
    )
    .map_err(|_| RenderError::TooLarge)?;
    for y in 0..scaled.height {
        for x in 0..scaled.width {
            let source_x = u64::from(x) * u64::from(image.width) / u64::from(scaled.width);
            let source_y = u64::from(y) * u64::from(image.height) / u64::from(scaled.height);
            scaled.pixels[(y * scaled.width + x) as usize] =
                image.pixels[(source_y as u32 * image.width + source_x as u32) as usize];
        }
    }
    let mut output = MonoRaster::try_new(width, height, u64::from(width) * u64::from(height))
        .map_err(|_| RenderError::TooLarge)?;
    let left = (width - scaled.width) / 2;
    let top = (height - scaled.height) / 2;
    for y in 0..scaled.height {
        let source = (y * scaled.width) as usize;
        let destination = ((top + y) * width + left) as usize;
        output.pixels[destination..destination + scaled.width as usize]
            .copy_from_slice(&scaled.pixels[source..source + scaled.width as usize]);
    }
    Ok(output)
}
fn common(e: &Element) -> &Common {
    match e {
        Element::Text { common, .. }
        | Element::Image { common, .. }
        | Element::Svg { common, .. }
        | Element::Line { common, .. }
        | Element::Rectangle { common, .. }
        | Element::Ellipse { common, .. }
        | Element::Triangle { common, .. }
        | Element::Barcode { common, .. }
        | Element::QrCode { common, .. }
        | Element::Group { common, .. } => common,
    }
}
#[derive(Debug, Clone, Copy)]
struct Placement {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    rotation_millidegrees: i32,
}
struct RenderBudget {
    pixels: u64,
    limit: u64,
}
impl RenderBudget {
    fn new(limit: u64) -> Self {
        Self { pixels: 0, limit }
    }
    fn add(&mut self, pixels: u64) -> Result<(), RenderError> {
        self.pixels = self
            .pixels
            .checked_add(pixels)
            .ok_or(RenderError::TooLarge)?;
        if self.pixels > self.limit {
            Err(RenderError::TooLarge)
        } else {
            Ok(())
        }
    }
}
const TRIG_SCALE: i64 = 1_000_000_000;
fn fixed_trig(millidegrees: i32) -> (i64, i64) {
    const ATAN_MDEG: [i32; 17] = [
        45_000, 26_565, 14_036, 7_125, 3_576, 1_790, 895, 448, 224, 112, 56, 28, 14, 7, 3, 2, 1,
    ];
    match millidegrees.rem_euclid(360_000) {
        0 => return (TRIG_SCALE, 0),
        90_000 => return (0, TRIG_SCALE),
        180_000 => return (-TRIG_SCALE, 0),
        270_000 => return (0, -TRIG_SCALE),
        _ => {}
    }
    let mut angle = millidegrees.rem_euclid(360_000);
    if angle > 180_000 {
        angle -= 360_000;
    }
    let sign = if angle > 90_000 {
        angle -= 180_000;
        -1
    } else if angle < -90_000 {
        angle += 180_000;
        -1
    } else {
        1
    };
    // CORDIC gain compensation, rounded to the shared 1e9 fixed-point scale.
    let mut x = 607_252_935i64;
    let mut y = 0i64;
    let mut remaining = angle;
    for (shift, step) in ATAN_MDEG.into_iter().enumerate() {
        let divisor = 1i64 << shift;
        let (next_x, next_y) = if remaining >= 0 {
            (x - y / divisor, y + x / divisor)
        } else {
            (x + y / divisor, y - x / divisor)
        };
        x = next_x;
        y = next_y;
        remaining += if remaining >= 0 { -step } else { step };
    }
    (x * sign, y * sign)
}
fn rotate_fixed(x: i64, y: i64, angle: i32) -> (i64, i64) {
    let (cos, sin) = fixed_trig(angle);
    (
        round_ratio(
            i128::from(cos) * i128::from(x) - i128::from(sin) * i128::from(y),
            i128::from(TRIG_SCALE),
        ),
        round_ratio(
            i128::from(sin) * i128::from(x) + i128::from(cos) * i128::from(y),
            i128::from(TRIG_SCALE),
        ),
    )
}
fn placement_px(c: &Common, dpi: u16, doc: &Document, zone_override: Option<&str>) -> Placement {
    let t = &c.transform;
    // Centres use doubled micrometres so half-unit geometry stays exact.
    let mut cx2 = 2 * t.x + t.width;
    let mut cy2 = 2 * t.y + t.height;
    let mut rotation = t.rotation_millidegrees;
    let mut group = c.group_id.as_deref();
    let mut depth = 0;
    while let Some(id) = group {
        if depth >= 32 {
            break;
        }
        let Some(g) = doc.elements.iter().find(|e| common(e).id == id) else {
            break;
        };
        let gt = &common(g).transform;
        let (dx, dy) = rotate_fixed(cx2 - gt.width, cy2 - gt.height, gt.rotation_millidegrees);
        cx2 = 2 * gt.x + gt.width + dx;
        cy2 = 2 * gt.y + gt.height + dy;
        rotation = rotation.wrapping_add(gt.rotation_millidegrees);
        group = common(g).group_id.as_deref();
        depth += 1
    }
    if let Some(zone) = zone_override
        .or_else(|| c.constraints.as_ref().and_then(|x| x.zone.as_deref()))
        .and_then(|id| doc.media.zones.iter().find(|z| z.id == id))
    {
        cx2 += 2 * zone.bounds.x;
        cy2 += 2 * zone.bounds.y;
    }
    let w = micrometres_to_dots(t.width, dpi).max(1) as i32;
    let h = micrometres_to_dots(t.height, dpi).max(1) as i32;
    let center_x = round_ratio(i128::from(cx2) * i128::from(dpi), 50_800) as i32;
    let center_y = round_ratio(i128::from(cy2) * i128::from(dpi), 50_800) as i32;
    Placement {
        x: center_x - w / 2,
        y: center_y - h / 2,
        w,
        h,
        rotation_millidegrees: rotation.rem_euclid(360_000),
    }
}
fn draw(
    c: &mut GrayRaster,
    e: &Element,
    dpi: u16,
    doc: &Document,
    zone_override: Option<&str>,
    limits: &ProcessingLimits,
    budget: &mut RenderBudget,
) -> Result<(), RenderError> {
    draw_with(c, e, dpi, doc, zone_override, limits, budget, Mode::Print)
}
/// `Print` draws each part in its colour and opacity. `Mask` draws everything solid black and
/// opaque, so measurement sees where ink lands even for white or translucent elements.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Print,
    Mask,
}
#[allow(clippy::too_many_arguments)]
fn draw_with(
    c: &mut GrayRaster,
    e: &Element,
    dpi: u16,
    doc: &Document,
    zone_override: Option<&str>,
    limits: &ProcessingLimits,
    budget: &mut RenderBudget,
    mode: Mode,
) -> Result<(), RenderError> {
    if matches!(e, Element::Group { .. }) {
        return Ok(());
    }
    let placement = placement_px(common(e), dpi, doc, zone_override);
    let opacity = match mode {
        Mode::Print => effective_opacity(e, doc),
        Mode::Mask => 1000,
    };
    if opacity == 0 {
        return Ok(());
    }
    // A translucent element is drawn opaque, then blended with what was underneath, so
    // overlapping strokes and glyphs do not darken where they cross.
    let before = if opacity < 1000 {
        budget.add(u64::from(c.width) * u64::from(c.height))?;
        Some(c.clone())
    } else {
        None
    };
    for (part, ink) in parts(e) {
        let ink = match mode {
            Mode::Print => ink,
            Mode::Mask => ink.map(|_| Ink::BLACK),
        };
        if placement.rotation_millidegrees == 0 {
            draw_at(c, e, dpi, doc, placement, limits, budget, part, ink)?;
            continue;
        }
        let pixels = u64::from(c.width)
            .checked_mul(u64::from(c.height))
            .ok_or(RenderError::TooLarge)?;
        budget.add(pixels)?;
        let mut layer = GrayRaster::try_new(c.width, c.height, 255, limits.max_canvas_pixels)
            .map_err(|_| RenderError::TooLarge)?;
        // Inked parts go onto the layer as a black coverage mask and take their colour when
        // the layer is turned onto the canvas, so white ink survives the trip.
        draw_at(
            &mut layer,
            e,
            dpi,
            doc,
            placement,
            limits,
            budget,
            part,
            ink.map(|_| Ink::BLACK),
        )?;
        rotate_layer(c, &layer, placement, ink);
    }
    if let Some(before) = before {
        blend_back(c, &before, opacity);
    }
    Ok(())
}
/// What a text element's runs fall back to. Only called for text.
fn text_defaults(e: &Element) -> runs::Defaults<'_> {
    let Element::Text {
        font_resource,
        font_size,
        color,
        font_style,
        underline,
        letter_spacing,
        ..
    } = e
    else {
        unreachable!("text_defaults is only called for text elements")
    };
    runs::Defaults {
        font_resource: font_resource.as_ref(),
        font_size: *font_size,
        color: color.as_ref(),
        italic: *font_style == Some(FontStyle::Italic),
        underline: *underline == Some(true),
        letter_spacing: letter_spacing.unwrap_or(0),
    }
}
/// The grey an inked part prints at. Pictures carry their own greys and have no ink.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Ink {
    level: u8,
}
impl Ink {
    const BLACK: Self = Self { level: 0 };
    fn from_colour(colour: Option<&String>) -> Self {
        colour
            .and_then(|value| crate::document::parse_hex_colour(value))
            .map_or(Self::BLACK, |rgb| Self {
                level: crate::resources::rec709_luma(rgb),
            })
    }
    /// Barcodes and QR codes must not be dithered: a speckled bar or module may not scan. A dark
    /// colour prints solid black and a light one (from mid-grey up) not at all.
    fn machine_readable(colour: Option<&String>) -> Self {
        Self {
            level: if Self::from_colour(colour).level < 128 {
                0
            } else {
                255
            },
        }
    }
}
/// Which piece of an element a drawing pass paints; shapes paint their fill and outline separately
/// so each can have its own colour.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Whole,
    Fill,
    Outline,
    /// The runs of a text element that print in this ink.
    Text(Ink),
}
fn parts(e: &Element) -> Vec<(Part, Option<Ink>)> {
    match e {
        Element::Rectangle {
            fill,
            fill_color,
            stroke_color,
            stroke_width,
            ..
        }
        | Element::Ellipse {
            fill,
            fill_color,
            stroke_color,
            stroke_width,
            ..
        }
        | Element::Triangle {
            fill,
            fill_color,
            stroke_color,
            stroke_width,
            ..
        } => {
            let mut parts = Vec::new();
            if *fill {
                parts.push((Part::Fill, Some(Ink::from_colour(fill_color.as_ref()))));
            }
            // v4 drew a filled shape without its outline; v5 adds one when it names a colour.
            if (!*fill || stroke_color.is_some()) && *stroke_width > 0 {
                parts.push((Part::Outline, Some(Ink::from_colour(stroke_color.as_ref()))));
            }
            parts
        }
        Element::Line { stroke_color, .. } => {
            vec![(Part::Whole, Some(Ink::from_colour(stroke_color.as_ref())))]
        }
        Element::Text {
            runs: Some(runs), ..
        } => runs::inks(&text_defaults(e), runs)
            .into_iter()
            .map(|ink| (Part::Text(ink), Some(ink)))
            .collect(),
        Element::Text { color, .. } => {
            vec![(Part::Whole, Some(Ink::from_colour(color.as_ref())))]
        }
        Element::Barcode { color, .. } | Element::QrCode { color, .. } => {
            vec![(Part::Whole, Some(Ink::machine_readable(color.as_ref())))]
        }
        Element::Image { .. } | Element::Svg { .. } => vec![(Part::Whole, None)],
        Element::Group { .. } => vec![],
    }
}
/// An element's opacity times its enclosing groups', in thousandths.
fn effective_opacity(e: &Element, doc: &Document) -> u32 {
    let mut opacity = u32::from(common(e).opacity_permille.unwrap_or(1000).min(1000));
    let mut group = common(e).group_id.as_deref();
    let mut depth = 0;
    while let (Some(id), true) = (group, depth < 32) {
        let Some(parent) = doc.elements.iter().find(|item| common(item).id == id) else {
            break;
        };
        opacity =
            opacity * u32::from(common(parent).opacity_permille.unwrap_or(1000).min(1000)) / 1000;
        group = common(parent).group_id.as_deref();
        depth += 1;
    }
    opacity
}
/// Mixes the freshly drawn canvas with its earlier state: `before + (after - before) * opacity`.
fn blend_back(canvas: &mut GrayRaster, before: &GrayRaster, opacity: u32) {
    for (after, &under) in canvas.pixels.iter_mut().zip(&before.pixels) {
        if *after != under {
            let delta = i32::from(*after) - i32::from(under);
            *after =
                (i32::from(under) + (delta * opacity as i32 + delta.signum() * 500) / 1000) as u8;
        }
    }
}
/// Lays an inked pixel over the canvas: full coverage replaces it with the ink's grey,
/// partial coverage (glyph edges) mixes towards it.
fn paint(c: &mut GrayRaster, x: i32, y: i32, ink: Ink, coverage: u8) {
    if x >= 0 && y >= 0 && (x as u32) < c.width && (y as u32) < c.height {
        let pixel = &mut c.pixels[(y as u32 * c.width + x as u32) as usize];
        *pixel = mix(*pixel, ink.level, coverage);
    }
}
fn mix(under: u8, level: u8, coverage: u8) -> u8 {
    if coverage == 255 {
        return level;
    }
    let under = u32::from(under);
    let level = u32::from(level);
    let coverage = u32::from(coverage);
    ((under * (255 - coverage) + level * coverage + 127) / 255) as u8
}
#[allow(clippy::too_many_arguments)]
fn draw_at(
    c: &mut GrayRaster,
    e: &Element,
    dpi: u16,
    doc: &Document,
    placement: Placement,
    limits: &ProcessingLimits,
    budget: &mut RenderBudget,
    part: Part,
    ink: Option<Ink>,
) -> Result<(), RenderError> {
    let Placement { x, y, w, h, .. } = placement;
    let ink = ink.unwrap_or(Ink::BLACK);
    let filled = part == Part::Fill;
    match e {
        Element::Line { stroke_width, .. } => line(
            c,
            x,
            y,
            x + w - 1,
            y + h - 1,
            micrometres_to_dots(*stroke_width, dpi).max(1) as i32,
            ink,
        ),
        Element::Rectangle { stroke_width, .. } => rect(
            c,
            x,
            y,
            w,
            h,
            filled,
            micrometres_to_dots(*stroke_width, dpi).max(1) as i32,
            ink,
        ),
        Element::Ellipse { stroke_width, .. } => ellipse(
            c,
            x,
            y,
            w,
            h,
            filled,
            micrometres_to_dots(*stroke_width, dpi).max(1) as i32,
            ink,
        ),
        Element::Triangle { stroke_width, .. } => triangle(
            c,
            x,
            y,
            w,
            h,
            filled,
            micrometres_to_dots(*stroke_width, dpi).max(1) as i32,
            ink,
        ),
        Element::Text {
            text: value,
            font_resource,
            font_size,
            horizontal_align,
            vertical_align,
            overflow,
            letter_spacing,
            line_height_permille,
            font_style,
            underline,
            runs,
            ..
        } => {
            let layout = TextLayout {
                x,
                y,
                w,
                h,
                size: micrometres_to_dots(*font_size, dpi).max(8) as i32,
                horizontal: *horizontal_align,
                vertical: *vertical_align,
                overflow: *overflow,
                spacing: micrometres_to_dots(letter_spacing.unwrap_or(0), dpi) as i32,
                line_height_permille: line_height_permille.map(|permille| permille as i32),
                ink,
                italic: *font_style == Some(FontStyle::Italic),
                underline: *underline == Some(true),
            };
            if let Some(runs) = runs {
                let only = match part {
                    Part::Text(only) => Some(only),
                    _ => None,
                };
                runs::draw(c, layout, &text_defaults(e), runs, doc, limits, only, ink)?
            } else if let Some(id) = font_resource {
                let resource = doc
                    .resources
                    .iter()
                    .find(|r| r.id == *id)
                    .ok_or_else(|| RenderError::Resource(id.clone()))?;
                let bytes = sfnt_bytes(
                    resource
                        .decoded_bytes_with_limits(limits)
                        .map_err(|_| RenderError::Font(id.clone()))?,
                    limits,
                )?;
                text_embedded(c, layout, value, &bytes)?
            } else {
                text(c, layout, value)
            }
        }
        Element::Barcode {
            data,
            symbology,
            human_readable,
            ..
        } => barcode(
            c,
            BarcodeLayout {
                x,
                y,
                w,
                h,
                symbology: *symbology,
                human_readable: *human_readable,
                ink,
            },
            data,
        )?,
        Element::QrCode {
            data,
            error_correction,
            quiet_zone,
            ..
        } => qr(c, x, y, w, h, data, *error_correction, *quiet_zone, ink)?,
        Element::Image { resource, crop, .. } => {
            let item = doc
                .resources
                .iter()
                .find(|r| r.id == *resource)
                .ok_or_else(|| RenderError::Resource(resource.clone()))?;
            let image = crate::resources::normalize_with_limits(item, limits)
                .map_err(|e| RenderError::Resource(e.to_string()))?;
            budget.add(u64::from(image.width) * u64::from(image.height))?;
            let mut cropped = if let Some(bounds) = crop {
                let cropped = crop_source(&image, *bounds, limits.max_resource_pixels)?;
                budget.add(u64::from(cropped.width) * u64::from(cropped.height))?;
                cropped
            } else {
                image
            };
            if image_is_inverted(doc, &common(e).id) {
                for pixel in &mut cropped.pixels {
                    *pixel = 255 - *pixel;
                }
            }
            paste_fit(
                c,
                &cropped,
                x,
                y,
                w,
                h,
                common(e)
                    .constraints
                    .as_ref()
                    .is_some_and(|c| c.preserve_aspect),
            );
        }
        Element::Svg { resource, .. } => {
            let item = doc
                .resources
                .iter()
                .find(|r| r.id == *resource)
                .ok_or_else(|| RenderError::Resource(resource.clone()))?;
            let image = crate::resources::normalize_with_limits(item, limits)
                .map_err(|e| RenderError::Resource(e.to_string()))?;
            budget.add(u64::from(image.width) * u64::from(image.height))?;
            paste_fit(
                c,
                &image,
                x,
                y,
                w,
                h,
                common(e)
                    .constraints
                    .as_ref()
                    .is_some_and(|c| c.preserve_aspect),
            );
        }
        Element::Group { .. } => {}
    }
    Ok(())
}
/// Turns a layer drawn at the element's unrotated placement onto the canvas. With an ink the
/// layer is a black coverage mask that takes the ink's grey; without one (pictures) it holds the
/// picture's own greys. Black ink and pictures keep the v4 darken-only merge, so v4 output is unchanged.
fn rotate_layer(
    canvas: &mut GrayRaster,
    layer: &GrayRaster,
    placement: Placement,
    ink: Option<Ink>,
) {
    let angle = placement.rotation_millidegrees;
    let (cos, sin) = fixed_trig(angle);
    let cx2 = i64::from(2 * placement.x + placement.w - 1);
    let cy2 = i64::from(2 * placement.y + placement.h - 1);
    let diagonal_squared =
        u64::try_from(i64::from(placement.w).pow(2) + i64::from(placement.h).pow(2))
            .unwrap_or(u64::MAX);
    let radius = integer_sqrt_ceil(diagonal_squared).div_ceil(2) as i32 + 2;
    let min_x = (placement.x + placement.w / 2 - radius).max(0);
    let max_x = (placement.x + placement.w / 2 + radius).min(canvas.width as i32 - 1);
    let min_y = (placement.y + placement.h / 2 - radius).max(0);
    let max_y = (placement.y + placement.h / 2 + radius).min(canvas.height as i32 - 1);
    for dy in min_y..=max_y {
        for dx in min_x..=max_x {
            let vx2 = i64::from(2 * dx) - cx2;
            let vy2 = i64::from(2 * dy) - cy2;
            let sx2 = cx2
                + round_ratio(
                    i128::from(cos) * i128::from(vx2) + i128::from(sin) * i128::from(vy2),
                    i128::from(TRIG_SCALE),
                );
            let sy2 = cy2
                + round_ratio(
                    -i128::from(sin) * i128::from(vx2) + i128::from(cos) * i128::from(vy2),
                    i128::from(TRIG_SCALE),
                );
            let sx = round_ratio(i128::from(sx2), 2) as i32;
            let sy = round_ratio(i128::from(sy2), 2) as i32;
            if sx >= 0 && sy >= 0 && sx < layer.width as i32 && sy < layer.height as i32 {
                let source = layer.pixels[sy as usize * layer.width as usize + sx as usize];
                if source < 255 {
                    let target = dy as usize * canvas.width as usize + dx as usize;
                    canvas.pixels[target] = match ink {
                        Some(ink) if ink != Ink::BLACK => {
                            mix(canvas.pixels[target], ink.level, 255 - source)
                        }
                        _ => canvas.pixels[target].min(source),
                    };
                }
            }
        }
    }
}
fn integer_sqrt_ceil(value: u64) -> u64 {
    if value <= 1 {
        return value;
    }
    let mut low = 1u64;
    let mut high = value.min(u64::from(u32::MAX) + 1);
    while low < high {
        let middle = low + (high - low) / 2;
        if middle.saturating_mul(middle) >= value {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    low
}
fn zone_clones(zones: &[crate::document::Zone], candidate: &str, source: &str) -> bool {
    let mut next = zones
        .iter()
        .find(|z| z.id == candidate)
        .and_then(|z| z.clone_of.as_deref());
    for _ in 0..zones.len() {
        match next {
            Some(id) if id == source => return true,
            Some(id) => {
                next = zones
                    .iter()
                    .find(|z| z.id == id)
                    .and_then(|z| z.clone_of.as_deref())
            }
            None => return false,
        }
    }
    false
}
fn crop_source(
    source: &GrayRaster,
    b: crate::document::Bounds,
    max_pixels: u64,
) -> Result<GrayRaster, RenderError> {
    let x = b.x.max(0).min(source.width as i64) as u32;
    let y = b.y.max(0).min(source.height as i64) as u32;
    let w = b.width.max(1).min(source.width.saturating_sub(x) as i64) as u32;
    let h = b.height.max(1).min(source.height.saturating_sub(y) as i64) as u32;
    let mut out = GrayRaster::try_new(w, h, 255, max_pixels).map_err(|_| RenderError::TooLarge)?;
    for yy in 0..h {
        let from = ((y + yy) * source.width + x) as usize;
        let to = (yy * w) as usize;
        out.pixels[to..to + w as usize].copy_from_slice(&source.pixels[from..from + w as usize])
    }
    Ok(out)
}
fn paste_fit(
    c: &mut GrayRaster,
    source: &GrayRaster,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    preserve: bool,
) {
    if !preserve {
        paste_scaled(c, source, x, y, w, h);
        return;
    }
    let scale_num = (w as i64 * source.height as i64).min(h as i64 * source.width as i64);
    let out_w = (source.width as i64 * scale_num / (source.width as i64 * source.height as i64))
        .max(1) as i32;
    let out_h = (source.height as i64 * scale_num / (source.width as i64 * source.height as i64))
        .max(1) as i32;
    paste_scaled(
        c,
        source,
        x + (w - out_w) / 2,
        y + (h - out_h) / 2,
        out_w,
        out_h,
    )
}
fn paste_scaled(c: &mut GrayRaster, source: &GrayRaster, x: i32, y: i32, w: i32, h: i32) {
    for yy in 0..h {
        for xx in 0..w {
            let sx = (xx as u64 * source.width as u64 / w as u64)
                .min(source.width.saturating_sub(1) as u64) as u32;
            let sy = (yy as u64 * source.height as u64 / h as u64)
                .min(source.height.saturating_sub(1) as u64) as u32;
            set(
                c,
                x + xx,
                y + yy,
                source.pixels[(sy * source.width + sx) as usize],
            )
        }
    }
}
fn set(c: &mut GrayRaster, x: i32, y: i32, v: u8) {
    if x >= 0 && y >= 0 && (x as u32) < c.width && (y as u32) < c.height {
        c.pixels[(y as u32 * c.width + x as u32) as usize] = v
    }
}
fn line(c: &mut GrayRaster, mut x0: i32, mut y0: i32, x1: i32, y1: i32, t: i32, ink: Ink) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        for yy in -(t / 2)..=(t / 2) {
            for xx in -(t / 2)..=(t / 2) {
                paint(c, x0 + xx, y0 + yy, ink, 255)
            }
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e = 2 * err;
        if e >= dy {
            err += dy;
            x0 += sx
        }
        if e <= dx {
            err += dx;
            y0 += sy
        }
    }
}
#[allow(clippy::too_many_arguments)]
fn rect(c: &mut GrayRaster, x: i32, y: i32, w: i32, h: i32, fill: bool, t: i32, ink: Ink) {
    if fill {
        for yy in y..y + h {
            for xx in x..x + w {
                paint(c, xx, yy, ink, 255)
            }
        }
    } else {
        for i in 0..t {
            line(c, x, y + i, x + w - 1, y + i, 1, ink);
            line(c, x, y + h - 1 - i, x + w - 1, y + h - 1 - i, 1, ink);
            line(c, x + i, y, x + i, y + h - 1, 1, ink);
            line(c, x + w - 1 - i, y, x + w - 1 - i, y + h - 1, 1, ink)
        }
    }
}
#[allow(clippy::too_many_arguments)]
fn ellipse(c: &mut GrayRaster, x: i32, y: i32, w: i32, h: i32, fill: bool, t: i32, ink: Ink) {
    let rx = w as i64;
    let ry = h as i64;
    let cx = 2 * x as i64 + w as i64 - 1;
    let cy = 2 * y as i64 + h as i64 - 1;
    let edge = (t.max(1) * 4) as i64;
    for yy in y..y + h {
        for xx in x..x + w {
            let dx = 2 * xx as i64 - cx;
            let dy = 2 * yy as i64 - cy;
            let lhs = dx * dx * ry * ry + dy * dy * rx * rx;
            let rhs = rx * rx * ry * ry;
            if lhs <= rhs && (fill || rhs - lhs <= edge * (rx * ry).max(1)) {
                paint(c, xx, yy, ink, 255)
            }
        }
    }
}
#[allow(clippy::too_many_arguments)]
fn triangle(c: &mut GrayRaster, x: i32, y: i32, w: i32, h: i32, fill: bool, t: i32, ink: Ink) {
    let a = (x + w / 2, y);
    let b = (x, y + h - 1);
    let d = (x + w - 1, y + h - 1);
    if fill {
        for yy in y..y + h {
            let rel = yy - y;
            let half = (rel * w / 2) / h.max(1);
            for xx in a.0 - half..=a.0 + half {
                paint(c, xx, yy, ink, 255)
            }
        }
    } else {
        line(c, a.0, a.1, b.0, b.1, t, ink);
        line(c, b.0, b.1, d.0, d.1, t, ink);
        line(c, d.0, d.1, a.0, a.1, t, ink)
    }
}
#[derive(Clone, Copy)]
struct TextLayout {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    size: i32,
    horizontal: HorizontalAlign,
    vertical: VerticalAlign,
    overflow: TextOverflow,
    /// Extra advance after every glyph, in dots.
    spacing: i32,
    /// Baseline-to-baseline distance as thousandths of `size`. With one, lines are CSS line
    /// boxes, the glyphs centred on the font's ascent and descent; without (every v4 document),
    /// lines are stacked em boxes with the baseline at their bottom, as v4 always printed.
    line_height_permille: Option<i32>,
    ink: Ink,
    /// Slant the glyphs (a face that is already italic is never slanted again).
    italic: bool,
    underline: bool,
}
/// Synthetic italic shears glyphs by 12 degrees, as browsers do: tan(12°) ≈ 0.213.
const SLANT_PERMILLE: i32 = 213;
fn slant(italic: bool, baseline: i32, y: i32) -> i32 {
    if italic {
        (baseline - y) * SLANT_PERMILLE / 1000
    } else {
        0
    }
}
impl TextLayout {
    /// Baseline-to-baseline distance in dots for the current size.
    fn pitch(&self) -> i32 {
        match self.line_height_permille {
            Some(permille) => (self.size * permille / 1000).max(1),
            None => self.size.max(1),
        }
    }
}
/// A clipped box keeps every line whose baseline lies inside it (at least one), as v4 did;
/// the box then clips what hangs below, such as the last line's descenders.
fn lines_with_baseline_inside(height: i32, baseline: i32, pitch: i32) -> usize {
    if height < baseline {
        1
    } else {
        ((height - baseline) / pitch.max(1) + 1) as usize
    }
}
/// WOFF and WOFF2 are containers around an sfnt font; shaping and rasterising read the sfnt itself,
/// so a web face is unwrapped here rather than rejected as unparseable.
fn sfnt_bytes(bytes: Vec<u8>, limits: &ProcessingLimits) -> Result<Vec<u8>, RenderError> {
    let unwrapped = match bytes.first_chunk::<4>() {
        Some(b"wOFF") => wuff::decompress_woff1(&bytes)
            .map_err(|_| RenderError::Font("cannot decode WOFF face".into()))?,
        Some(b"wOF2") => wuff::decompress_woff2(&bytes)
            .map_err(|_| RenderError::Font("cannot decode WOFF2 face".into()))?,
        _ => return Ok(bytes),
    };
    // A compressed face must not expand past the budget a decoded resource is allowed.
    if unwrapped.len() > limits.max_decoded_resource_bytes {
        return Err(RenderError::Font("decoded face is too large".into()));
    }
    Ok(unwrapped)
}

fn text_embedded(
    c: &mut GrayRaster,
    mut layout: TextLayout,
    s: &str,
    bytes: &[u8],
) -> Result<(), RenderError> {
    let face = rustybuzz::Face::from_slice(bytes, 0)
        .ok_or_else(|| RenderError::Font("cannot parse OpenType face".into()))?;
    let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
        .map_err(|e| RenderError::Font(e.to_string()))?;
    layout.italic = layout.italic && !face.is_italic();
    if matches!(layout.overflow, TextOverflow::ShrinkToFit) {
        while layout.size > 1
            && (embedded_advance(&face, s, layout.size, layout.spacing) > layout.w
                || layout.size > layout.h)
        {
            layout.size -= 1;
        }
    }
    let mut lines = if matches!(
        layout.overflow,
        TextOverflow::WordWrap | TextOverflow::AutoHeight
    ) {
        embedded_wrap(&face, s, layout.size, layout.w, layout.spacing)
    } else {
        vec![s.to_owned()]
    };
    let pitch = layout.pitch();
    // Where the first baseline sits below the top of its line.
    let baseline = match layout.line_height_permille {
        None => layout.size,
        Some(_) => {
            // CSS centres the font's ascent plus descent in the line box (half-leading).
            let units = i64::from(face.units_per_em().max(1));
            let size = i64::from(layout.size);
            let ascent = (i64::from(face.ascender()) * size / units) as i32;
            let descent = (-i64::from(face.descender()) * size / units) as i32;
            (pitch - ascent - descent) / 2 + ascent
        }
    };
    if !matches!(layout.overflow, TextOverflow::AutoHeight) {
        lines.truncate(lines_with_baseline_inside(layout.h, baseline, pitch));
    }
    let total_height = lines.len() as i32 * pitch;
    let top = match layout.vertical {
        VerticalAlign::Top => layout.y,
        VerticalAlign::Middle => layout.y + (layout.h - total_height) / 2,
        VerticalAlign::Bottom => layout.y + layout.h - total_height,
    };
    for (line_index, line) in lines.iter().enumerate() {
        draw_embedded_line(
            c,
            layout,
            &face,
            &font,
            line,
            top + line_index as i32 * pitch + baseline,
        );
    }
    Ok(())
}
fn embedded_advance(face: &rustybuzz::Face<'_>, text: &str, size: i32, spacing: i32) -> i32 {
    let mut buffer = rustybuzz::UnicodeBuffer::new();
    buffer.push_str(text);
    let shaped = rustybuzz::shape(face, &[], buffer);
    let advance: i64 = shaped
        .glyph_positions()
        .iter()
        .map(|position| i64::from(position.x_advance))
        .sum();
    // Letter spacing follows every glyph, the last included, as CSS lays it out.
    round_ratio(
        i128::from(advance) * i128::from(size),
        i128::from(face.units_per_em()),
    ) as i32
        + spacing * shaped.len() as i32
}
fn embedded_wrap(
    face: &rustybuzz::Face<'_>,
    text: &str,
    size: i32,
    width: i32,
    spacing: i32,
) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if embedded_advance(face, &candidate, size, spacing) <= width {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            for character in word.chars() {
                let candidate = format!("{line}{character}");
                if !line.is_empty() && embedded_advance(face, &candidate, size, spacing) > width {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(character);
            }
        }
        lines.push(std::mem::take(&mut line));
    }
    if lines.is_empty() {
        vec![String::new()]
    } else {
        lines
    }
}
fn draw_embedded_line(
    canvas: &mut GrayRaster,
    layout: TextLayout,
    face: &rustybuzz::Face<'_>,
    font: &fontdue::Font,
    text: &str,
    baseline: i32,
) {
    let mut buffer = rustybuzz::UnicodeBuffer::new();
    buffer.push_str(text);
    let shaped = rustybuzz::shape(face, &[], buffer);
    let advance = embedded_advance(face, text, layout.size, layout.spacing);
    let mut pen_units = 0i64;
    let mut pen_spacing = 0i32;
    let origin = match layout.horizontal {
        HorizontalAlign::Left => layout.x,
        HorizontalAlign::Center => layout.x + (layout.w - advance) / 2,
        HorizontalAlign::Right => layout.x + layout.w - advance,
    };
    for (info, position) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
        let scale = |units: i64| {
            round_ratio(
                i128::from(units) * i128::from(layout.size),
                i128::from(face.units_per_em()),
            ) as i32
        };
        let (metrics, bitmap) = font.rasterize_indexed(info.glyph_id as u16, layout.size as f32);
        let gx =
            origin + pen_spacing + scale(pen_units + i64::from(position.x_offset)) + metrics.xmin;
        let gy =
            baseline - scale(i64::from(position.y_offset)) - metrics.height as i32 - metrics.ymin;
        for yy in 0..metrics.height {
            for xx in 0..metrics.width {
                let py = gy + yy as i32;
                let px = gx + xx as i32 + slant(layout.italic, baseline, py);
                if px >= layout.x
                    && px < layout.x + layout.w
                    && py >= layout.y
                    && (matches!(layout.overflow, TextOverflow::AutoHeight)
                        || py < layout.y + layout.h)
                {
                    let alpha = bitmap[yy * metrics.width + xx];
                    if alpha > 0 {
                        paint(canvas, px, py, layout.ink, alpha)
                    }
                }
            }
        }
        pen_units += i64::from(position.x_advance);
        pen_spacing += layout.spacing;
    }
    if layout.underline {
        // The font's own underline (`post` table): top edge below the baseline, and thickness.
        let units = i64::from(face.units_per_em().max(1));
        let (position, thickness) = face
            .underline_metrics()
            .map_or((-units / 10, units / 20), |m| {
                (i64::from(m.position), i64::from(m.thickness))
            });
        let scale = |value: i64| {
            round_ratio(
                i128::from(value) * i128::from(layout.size),
                i128::from(units),
            ) as i32
        };
        let top = baseline - scale(position);
        underline_rule(
            canvas,
            layout,
            origin,
            advance,
            top,
            scale(thickness).max(1),
        );
    }
}
/// Paints an underline of `thickness` rows from `top`, clipped to the text box like the glyphs.
fn underline_rule(
    c: &mut GrayRaster,
    layout: TextLayout,
    x: i32,
    width: i32,
    top: i32,
    thickness: i32,
) {
    for py in top..top + thickness {
        for px in x..x + width {
            if px >= layout.x
                && px < layout.x + layout.w
                && py >= layout.y
                && (matches!(layout.overflow, TextOverflow::AutoHeight) || py < layout.y + layout.h)
            {
                paint(c, px, py, layout.ink, 255)
            }
        }
    }
}
fn text(c: &mut GrayRaster, layout: TextLayout, s: &str) {
    let TextLayout {
        x,
        y,
        w,
        h,
        size,
        horizontal: ha,
        vertical: va,
        overflow,
        spacing,
        line_height_permille,
        ink,
        italic,
        underline,
    } = layout;
    let mut scale = (size / 8).max(1);
    if matches!(overflow, TextOverflow::ShrinkToFit) {
        while scale > 1 && ((s.chars().count() as i32 * 8 * scale) > w || 8 * scale > h) {
            scale -= 1
        }
    }
    // Each character cell is the 8x8 glyph scaled, plus any letter spacing.
    let cell = (8 * scale + spacing).max(1);
    let glyph = 8 * scale;
    let pitch = match line_height_permille {
        Some(permille) => (glyph * permille / 1000).max(1),
        None => glyph,
    };
    let max_chars = (w / cell).max(1) as usize;
    let mut lines = if matches!(overflow, TextOverflow::WordWrap | TextOverflow::AutoHeight) {
        wrap(s, max_chars)
    } else {
        vec![s.chars().take(max_chars).collect()]
    };
    let max_lines = if matches!(overflow, TextOverflow::AutoHeight) {
        usize::MAX
    } else {
        lines_with_baseline_inside(h, (pitch - glyph) / 2 + glyph, pitch)
    };
    lines.truncate(max_lines);
    let total = lines.len() as i32 * pitch;
    // The glyph cell sits in the middle of its line box.
    let mut cy = (pitch - glyph) / 2
        + match va {
            VerticalAlign::Top => y,
            VerticalAlign::Middle => y + (h - total) / 2,
            VerticalAlign::Bottom => y + h - total,
        };
    for line_text in lines {
        let line_width = line_text.chars().count() as i32 * cell;
        let mut cx = match ha {
            HorizontalAlign::Left => x,
            HorizontalAlign::Center => x + (w - line_width) / 2,
            HorizontalAlign::Right => x + w - line_width,
        };
        let line_start = cx;
        // The 8x8 cell has no descender: its bottom is the baseline.
        let baseline = cy + glyph;
        for ch in line_text.chars() {
            let Some(g) = BASIC_FONTS.get(ch) else {
                cx += cell;
                continue;
            };
            for (row, bits) in g.iter().enumerate() {
                for col in 0..8 {
                    if bits & (1 << col) != 0 {
                        for yy in 0..scale {
                            for xx in 0..scale {
                                let py = cy + row as i32 * scale + yy;
                                let px = cx + col * scale + xx + slant(italic, baseline, py);
                                if px >= x
                                    && px < x + w
                                    && py >= y
                                    && (matches!(overflow, TextOverflow::AutoHeight) || py < y + h)
                                {
                                    paint(c, px, py, ink, 255)
                                }
                            }
                        }
                    }
                }
            }
            cx += cell
        }
        if underline {
            underline_rule(c, layout, line_start, line_width, baseline, scale);
        }
        cy += pitch
    }
}
fn wrap(s: &str, max: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in s.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > max {
            lines.push(line);
            line = String::new()
        }
        if !line.is_empty() {
            line.push(' ')
        }
        for ch in word.chars() {
            if line.chars().count() == max {
                lines.push(line);
                line = String::new()
            }
            line.push(ch)
        }
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line)
    }
    lines
}
struct BarcodeLayout {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    symbology: BarcodeSymbology,
    human_readable: bool,
    ink: Ink,
}
fn barcode(c: &mut GrayRaster, layout: BarcodeLayout, data: &str) -> Result<(), RenderError> {
    let BarcodeLayout {
        x,
        y,
        w,
        h,
        symbology: s,
        human_readable,
        ink,
    } = layout;
    let bits = match s {
        BarcodeSymbology::Code39 => code39(data)?,
        BarcodeSymbology::Ean13 => ean(data, 13)?,
        BarcodeSymbology::UpcA => ean(data, 12)?,
        BarcodeSymbology::Code128 => barcoders::sym::code128::Code128::new(format!("Ɓ{data}"))
            .map_err(|e| RenderError::Barcode(e.to_string()))?
            .encode()
            .into_iter()
            .map(|x| x != 0)
            .collect(),
    };
    let module = (w / bits.len() as i32).max(1);
    let total = module * bits.len() as i32;
    let start = x + (w - total) / 2;
    let bar_height = if human_readable { (h - 10).max(1) } else { h };
    for (i, b) in bits.into_iter().enumerate() {
        if b {
            rect(
                c,
                start + i as i32 * module,
                y,
                module,
                bar_height,
                true,
                1,
                ink,
            )
        }
    }
    if human_readable {
        text(
            c,
            TextLayout {
                x,
                y: y + bar_height,
                w,
                h: h - bar_height,
                size: 8,
                horizontal: HorizontalAlign::Center,
                vertical: VerticalAlign::Bottom,
                overflow: TextOverflow::ShrinkToFit,
                spacing: 0,
                line_height_permille: None,
                ink,
                italic: false,
                underline: false,
            },
            data,
        )
    }
    Ok(())
}
fn code39(data: &str) -> Result<Vec<bool>, RenderError> {
    const CHARS: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%*";
    const PAT: [u16; 44] = [
        0x034, 0x121, 0x061, 0x160, 0x031, 0x130, 0x070, 0x025, 0x124, 0x064, 0x109, 0x049, 0x148,
        0x019, 0x118, 0x058, 0x00d, 0x10c, 0x04c, 0x01c, 0x103, 0x043, 0x142, 0x013, 0x112, 0x052,
        0x007, 0x106, 0x046, 0x016, 0x181, 0x0c1, 0x1c0, 0x091, 0x190, 0x0d0, 0x085, 0x184, 0x0c4,
        0x094, 0x0a8, 0x0a2, 0x08a, 0x02a,
    ];
    let full = format!("*{}*", data.to_ascii_uppercase());
    let mut out = Vec::new();
    for (ch_i, ch) in full.chars().enumerate() {
        let idx = CHARS
            .find(ch)
            .ok_or_else(|| RenderError::Barcode(format!("unsupported Code 39 character {ch}")))?;
        let p = PAT[idx];
        for i in 0..9 {
            let wide = p & (1 << (8 - i)) != 0;
            let black = i % 2 == 0;
            out.extend(std::iter::repeat_n(black, if wide { 3 } else { 1 }))
        }
        if ch_i + 1 < full.len() {
            out.push(false)
        }
    }
    Ok(out)
}
fn ean(data: &str, len: usize) -> Result<Vec<bool>, RenderError> {
    if data.len() != len || !data.bytes().all(|b| b.is_ascii_digit()) {
        return Err(RenderError::Barcode(format!("expected {len} digits")));
    }
    let digits: Vec<_> = data.bytes().map(|b| (b - b'0') as usize).collect();
    let check: usize = digits[..len - 1]
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| d * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    if (10 - check % 10) % 10 != digits[len - 1] {
        return Err(RenderError::Barcode("check digit mismatch".into()));
    }
    const L: [&str; 10] = [
        "0001101", "0011001", "0010011", "0111101", "0100011", "0110001", "0101111", "0111011",
        "0110111", "0001011",
    ];
    const G: [&str; 10] = [
        "0100111", "0110011", "0011011", "0100001", "0011101", "0111001", "0000101", "0010001",
        "0001001", "0010111",
    ];
    const R: [&str; 10] = [
        "1110010", "1100110", "1101100", "1000010", "1011100", "1001110", "1010000", "1000100",
        "1001000", "1110100",
    ];
    const PAR: [&str; 10] = [
        "LLLLLL", "LLGLGG", "LLGGLG", "LLGGGL", "LGLLGG", "LGGLLG", "LGGGLL", "LGLGLG", "LGLGGL",
        "LGGLGL",
    ];
    let (first, left, right) = if len == 13 {
        (digits[0], &digits[1..7], &digits[7..])
    } else {
        (0, &digits[..6], &digits[6..])
    };
    let mut s = "101".to_string();
    for (i, &d) in left.iter().enumerate() {
        s.push_str(if len == 13 && PAR[first].as_bytes()[i] == b'G' {
            G[d]
        } else {
            L[d]
        })
    }
    s.push_str("01010");
    for &d in right {
        s.push_str(R[d])
    }
    s.push_str("101");
    Ok(s.bytes().map(|b| b == b'1').collect())
}
#[allow(clippy::too_many_arguments)]
fn qr(
    c: &mut GrayRaster,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    data: &str,
    level: crate::document::QrCorrection,
    quiet_zone: u8,
    ink: Ink,
) -> Result<(), RenderError> {
    let ec = match level {
        crate::document::QrCorrection::L => EcLevel::L,
        crate::document::QrCorrection::M => EcLevel::M,
        crate::document::QrCorrection::Q => EcLevel::Q,
        crate::document::QrCorrection::H => EcLevel::H,
    };
    let q =
        QrCode::with_error_correction_level(data.as_bytes(), ec).map_err(|_| RenderError::Qr)?;
    let n = q.width() as i32;
    let margin = i32::from(quiet_zone.min(16));
    let total = n + 2 * margin;
    let scale = (w.min(h) / total).max(1);
    let ox = x + (w - total * scale) / 2 + margin * scale;
    let oy = y + (h - total * scale) / 2 + margin * scale;
    for yy in 0..n {
        for xx in 0..n {
            if q[(xx as usize, yy as usize)] == qrcode::Color::Dark {
                rect(
                    c,
                    ox + xx * scale,
                    oy + yy * scale,
                    scale,
                    scale,
                    true,
                    1,
                    ink,
                )
            }
        }
    }
    Ok(())
}

/// Spike S3 only: line count and widest line of one paragraph set in an
/// embedded face, shaped with rustybuzz, without rasterising anything. Used to
/// measure what a "templates and text metrics" inline WASM build would weigh.
pub fn spike_measure_text(
    face_bytes: Vec<u8>,
    text: &str,
    size: i32,
    width: i32,
    spacing: i32,
) -> Result<(usize, i32), RenderError> {
    let bytes = sfnt_bytes(face_bytes, &ProcessingLimits::default())?;
    let face = rustybuzz::Face::from_slice(&bytes, 0)
        .ok_or_else(|| RenderError::Font("cannot parse OpenType face".into()))?;
    let lines = embedded_wrap(&face, text, size, width, spacing);
    let widest = lines
        .iter()
        .map(|line| embedded_advance(&face, line, size, spacing))
        .max()
        .unwrap_or(0);
    Ok((lines.len(), widest))
}
