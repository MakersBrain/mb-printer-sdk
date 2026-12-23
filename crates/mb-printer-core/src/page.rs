// SPDX-License-Identifier: AGPL-3.0-or-later
//! The head fitting: the printer work on a rendered page.
use crate::document::Document;
use crate::limits::ProcessingLimits;
use crate::raster::MonoRaster;
use crate::render::RenderError;
use crate::{
    capabilities::{Alignment, PrinterDefinition, Protocol},
    media, protocol,
};

pub(crate) fn fit_to_head(
    mut raster: MonoRaster,
    doc: &Document,
    printer: &PrinterDefinition,
    limits: &ProcessingLimits,
) -> Result<protocol::Raster, RenderError> {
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
