// SPDX-License-Identifier: AGPL-3.0-or-later
//! The page boundary: a rendered page as the printer side takes it, and the
//! head fitting that turns it into the raster a plan prints.
//!
//! A page is a one-bit raster at the printer's dpi with the media it was
//! rendered for. The printer side never sees the document: everything it
//! reads of it, the media's width, height and continuous flag in
//! micrometres, travels with the page as a [`MediaSpec`], because rows at a
//! dpi cannot give the micrometres back exactly.
//!
//! This module reads no document module, so that it stays with the printers
//! when the document code moves out of this crate.
use crate::limits::PlanLimits;
use crate::raster::{MonoRaster, PackedMonoRaster};
use crate::{
    capabilities::{Alignment, PrinterDefinition, Protocol},
    media, protocol,
};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use thiserror::Error;

/// The media a page was rendered for, as the head fitting and the plan read
/// it: the width and height in micrometres, and whether it is a continuous
/// roll, whose height is the length to feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaSpec {
    pub width_um: i64,
    pub height_um: i64,
    pub continuous: bool,
}

/// A rendered page as it crosses to the printer side: its one-bit rows,
/// packed most significant bit first, its dpi and its media.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub raster: PackedMonoRaster,
    pub dpi: u16,
    pub media: MediaSpec,
}

/// Why a page cannot be fitted to a printer's head.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum PageError {
    /// The page's pixels do not match its width and height, or are not 0 or 1.
    #[error("page is not a one-bit raster of its width and height")]
    InvalidPage,
    /// The page, fitted to the head, is over a limit, or the fitting failed.
    #[error("canvas is too large")]
    TooLarge,
    /// The printer's head width depends on the media loaded, which this
    /// fitting cannot know.
    #[error("printer has media-dependent head width")]
    MediaDependentHeadWidth,
}

/// Fits a rendered page to the printer's head and packs it for planning.
///
/// For a Brother printer whose presets name `media`, the page is first
/// resampled into that preset's printable strip and placed at its right
/// offset. A printer mounted sideways gets the page turned a quarter
/// clockwise. The page is then placed on the head with the printer's
/// alignment, in whole bytes, and packed eight dots to a byte, most
/// significant bit first. The fitted page must stay within
/// `limits.max_page_pixels` and `limits.max_total_pixels`.
///
/// # Errors
///
/// - [`PageError::InvalidPage`] when the page's pixels do not match its width
///   and height or are not 0 or 1.
/// - [`PageError::MediaDependentHeadWidth`] when the printer's head width
///   depends on the media loaded.
/// - [`PageError::TooLarge`] when the Brother printable strip cannot hold
///   the page, the page is wider than the head, the fitted page is over
///   `limits.max_page_pixels` or `limits.max_total_pixels`, or the placement
///   or the packing fails.
pub fn fit_to_head(
    page: &MonoRaster,
    printer: &PrinterDefinition,
    media: &MediaSpec,
    limits: &PlanLimits,
) -> Result<protocol::Raster, PageError> {
    page.validate().map_err(|_| PageError::InvalidPage)?;
    let mut raster = Cow::Borrowed(page);
    let brother_media = (printer.protocol == Protocol::Brother)
        .then(|| {
            media::match_media(
                printer,
                media.width_um as f64 / 1_000.,
                if media.continuous {
                    0.
                } else {
                    media.height_um as f64 / 1_000.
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
        raster = Cow::Owned(fit_mono_to_box(&raster, printable_width, printable_height)?);
    }
    if printer.rotated {
        raster = Cow::Owned(raster.rotate(crate::raster::Rotation::Clockwise90));
    }
    let head = printer
        .width_px()
        .ok_or(PageError::MediaDependentHeadWidth)?;
    let fit = match printer.alignment {
        Alignment::Left => crate::raster::Fit::Left,
        Alignment::Center => crate::raster::Fit::Center,
        Alignment::Right => crate::raster::Fit::Right,
    };
    let fitted_pixels = u64::from(head)
        .checked_mul(u64::from(raster.height))
        .ok_or(PageError::TooLarge)?;
    if fitted_pixels > limits.max_page_pixels || fitted_pixels > limits.max_total_pixels {
        return Err(PageError::TooLarge);
    }
    let fitted = if let Some(offset_right) = brother_media
        .as_ref()
        .and_then(|preset| preset.offset_right_dots)
    {
        let offset_right = i32::try_from(offset_right).map_err(|_| PageError::TooLarge)?;
        raster.place_on_head(head, crate::raster::Fit::Right, -offset_right, 0)
    } else {
        raster.place_on_head_byte_aligned(head, fit, 0, 0)
    }
    .map_err(|_| PageError::TooLarge)?;
    let data = fitted.pack_msb().map_err(|_| PageError::TooLarge)?;
    Ok(protocol::Raster {
        width_bytes: head.div_ceil(8) as u16,
        height: fitted.height,
        data,
    })
}

fn fit_mono_to_box(image: &MonoRaster, width: u32, height: u32) -> Result<MonoRaster, PageError> {
    if width == 0 || height == 0 || image.width == 0 || image.height == 0 {
        return Err(PageError::TooLarge);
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
    .map_err(|_| PageError::TooLarge)?;
    for y in 0..scaled.height {
        for x in 0..scaled.width {
            let source_x = u64::from(x) * u64::from(image.width) / u64::from(scaled.width);
            let source_y = u64::from(y) * u64::from(image.height) / u64::from(scaled.height);
            scaled.pixels[(y * scaled.width + x) as usize] =
                image.pixels[(source_y as u32 * image.width + source_x as u32) as usize];
        }
    }
    let mut output = MonoRaster::try_new(width, height, u64::from(width) * u64::from(height))
        .map_err(|_| PageError::TooLarge)?;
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
