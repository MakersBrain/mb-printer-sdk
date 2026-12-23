// SPDX-License-Identifier: AGPL-3.0-or-later
//! The page boundary: a rendered page as the printer side takes it, the
//! head fitting that turns it into the raster a plan prints, and the plan of
//! a job made of pages.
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
    capabilities::{
        Alignment, ContinuousCutMode, ContinuousMediaCapabilities, PrinterDefinition, Protocol,
    },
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

/// Why a page cannot be fitted to a printer's head, or a job of pages cannot
/// be planned.
///
/// [`fit_to_head`] fails with the first three only. The others are
/// [`plan_pages`]' and read as the print exports' errors read before they
/// planned from pages, word for word.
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
    /// A job that is not a batch was given no page or more than one.
    #[error("a job that is not a batch plans exactly one page")]
    SinglePageCount,
    /// A batch was given no page or more than
    /// [`PlanLimits::max_batch_pages`].
    #[error("batch document count exceeds processing limit")]
    BatchPageCount,
    /// A batch was asked of a printer that is not a Brother, the only
    /// protocol with a native batch of variable rasters.
    #[error("printer protocol does not support native variable-raster batches")]
    BatchUnsupported,
    /// The pages of a batch differ from the first page in media width, dpi
    /// or continuous flag.
    #[error("batch documents must use the same roll width, DPI, and media mode")]
    MixedBatch,
    /// The copies times the pages of a batch is 0 or over 255, which one
    /// firmware cut counter cannot count.
    #[error("batch label count exceeds cut-every range")]
    BatchLabelCount,
    /// A page is on continuous media and the printer has no qualified
    /// continuous-media support.
    #[error("printer does not support qualified continuous-media jobs")]
    ContinuousMediaUnsupported,
    /// A page on continuous media is shorter or longer than the printer
    /// feeds.
    #[error("continuous document length is outside the printer capability range")]
    ContinuousLength,
    /// The options carry a continuous job and the page is not on continuous
    /// media.
    #[error("continuous print options require continuous media")]
    ContinuousOptionsWithoutContinuousMedia,
    /// The printer cannot cut as the continuous job asks.
    #[error("requested continuous cut mode is unsupported by this printer")]
    CutModeUnsupported,
    /// The continuous job chains copies and the printer cannot.
    #[error("printer does not support chained continuous rasters")]
    ChainedRasterUnsupported,
    /// An extra feed of the continuous job is negative or outside the
    /// printer's range.
    #[error("continuous extra feed is outside the printer capability range")]
    ExtraFeedOutOfRange,
    /// The copies are over 255, which the cut counter cannot count.
    #[error("copy count exceeds cut-every range")]
    CutEveryRange,
    /// The media is too large for the TSPL label size, in tenths of a
    /// millimetre.
    #[error("TSPL media dimension is outside range")]
    TsplMediaRange,
    /// The media is too large for the Brother media, in millimetres.
    #[error("Brother media dimension is outside range")]
    BrotherMediaRange,
    /// The protocol cannot plan the job.
    #[error(transparent)]
    Plan(#[from] protocol::PlanError),
}

/// A continuous job: how the printer cuts the roll, the operator's extra
/// feed before and after each label, and whether the copies of a label are
/// chained into one raster. Every field is required.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContinuousJobOptions {
    pub cut_mode: ContinuousCutMode,
    pub extra_feed_before_um: i64,
    pub extra_feed_after_um: i64,
    pub chain_copies: bool,
}

/// The options of a job planned from pages: the protocol options, the
/// continuous job and whether the pages are one batch.
///
/// [`JobOptions::from_json`] reads the options JSON the print exports have
/// always taken, plus `batch`.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct JobOptions {
    /// The protocol options. Copies are the copies of each page.
    pub options: protocol::Options,
    /// The continuous job, when the options name one.
    pub continuous: Option<ContinuousJobOptions>,
    /// Plan the pages as one Brother native batch instead of one page.
    pub batch: bool,
}

impl JobOptions {
    /// Reads the options JSON of the print exports: the fields of
    /// [`protocol::Options`], `continuous` either as that boolean or as a
    /// [`ContinuousJobOptions`] object, and `batch`, false when absent.
    ///
    /// # Errors
    ///
    /// The JSON error, with the text the exports gave for it, when the text
    /// is not JSON, a field is unknown or a value has the wrong type.
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        Self::from_value(serde_json::from_str(text)?)
    }

    /// Reads options already parsed as JSON, as [`JobOptions::from_json`]
    /// does.
    ///
    /// # Errors
    ///
    /// The JSON error when a field is unknown or a value has the wrong type.
    pub fn from_value(mut value: serde_json::Value) -> Result<Self, serde_json::Error> {
        let fields = value.as_object_mut();
        let (batch, continuous) = match fields {
            Some(fields) => {
                let batch = fields.remove("batch");
                // Only an object is a continuous job; `continuous: true` is
                // the protocol option.
                let continuous = if fields.get("continuous").is_some_and(|job| job.is_object()) {
                    fields.remove("continuous")
                } else {
                    None
                };
                (batch, continuous)
            }
            None => (None, None),
        };
        let options = serde_json::from_value(value)?;
        let continuous = continuous.map(serde_json::from_value).transpose()?;
        let batch = batch
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or(false);
        Ok(Self {
            options,
            continuous,
            batch,
        })
    }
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

/// Plans a job from pages, each fitted to the head with its own media.
///
/// Without `batch`, the job is one page: it is fitted to the head, then the
/// options are checked against the printer and the page's media, and the
/// protocol plans it with the options' copies. A TSPL printer gets the
/// label size from the media unless the options give it. A Brother printer
/// gets the page's continuous flag and, unless the options give one, the
/// media in millimetres, a label within 1.5 mm of 62 x 29 mm (either way
/// round) as that DK label.
///
/// With `batch`, the pages are one Brother native batch with one firmware
/// cut counter: at most [`PlanLimits::max_batch_pages`] pages, each with the
/// first page's media width, dpi and continuous flag and each checked
/// against the printer's continuous range, at most 255 labels, copies
/// included. The options are checked with the labels as the copies, the
/// Brother media is the first page's in millimetres, without the 62 x 29 mm
/// inference, and only then is each page fitted to the head, in order.
///
/// The page's dpi is read only to compare the pages of a batch: the head
/// fitting places the page's dots as they are, whatever the printer's dpi.
///
/// # Errors
///
/// A [`PageError`]: the head fitting's, the checks' above, or
/// [`PageError::Plan`] when the protocol cannot plan the job.
pub fn plan_pages(
    printer: &PrinterDefinition,
    pages: &[Page],
    options: &JobOptions,
    limits: &PlanLimits,
) -> Result<protocol::Plan, PageError> {
    if options.batch {
        plan_batch(printer, pages, options, limits)
    } else {
        plan_single(printer, pages, options, limits)
    }
}

fn plan_single(
    printer: &PrinterDefinition,
    pages: &[Page],
    job: &JobOptions,
    limits: &PlanLimits,
) -> Result<protocol::Plan, PageError> {
    let [page] = pages else {
        return Err(PageError::SinglePageCount);
    };
    let raster = fit_to_head(&page.raster.unpack(), printer, &page.media, limits)?;
    let media = &page.media;
    let mut options = protocol_options(job, job.options.copies, media, printer)?;
    if printer.protocol == Protocol::Tspl {
        let tenths_mm = |value: i64| {
            u16::try_from(value.saturating_add(50) / 100).map_err(|_| PageError::TsplMediaRange)
        };
        if options.label_width_tenths_mm.is_none() {
            options.label_width_tenths_mm = Some(tenths_mm(media.width_um)?);
        }
        if options.label_height_tenths_mm.is_none() {
            options.label_height_tenths_mm = Some(tenths_mm(media.height_um)?);
        }
    }
    if printer.protocol == Protocol::Brother {
        let brother_62x29 = (media.width_um.abs_diff(62_000) <= 1_500
            && media.height_um.abs_diff(29_000) <= 1_500)
            || (media.width_um.abs_diff(29_000) <= 1_500
                && media.height_um.abs_diff(62_000) <= 1_500);
        options.continuous = media.continuous;
        if options.brother_media.is_none() {
            options.brother_media = Some(protocol::BrotherMedia {
                width_mm: if brother_62x29 {
                    62
                } else {
                    millimetres(media.width_um)?
                },
                length_mm: if media.continuous {
                    0
                } else if brother_62x29 {
                    29
                } else {
                    millimetres(media.height_um)?
                },
                continuous: media.continuous,
                feed_margin: 0,
            });
        }
    }
    Ok(protocol::plan_with(printer, &raster, &options, limits)?)
}

fn plan_batch(
    printer: &PrinterDefinition,
    pages: &[Page],
    job: &JobOptions,
    limits: &PlanLimits,
) -> Result<protocol::Plan, PageError> {
    let Some(first) = pages
        .first()
        .filter(|_| pages.len() <= limits.max_batch_pages)
    else {
        return Err(PageError::BatchPageCount);
    };
    if printer.protocol != Protocol::Brother {
        return Err(PageError::BatchUnsupported);
    }
    if pages.iter().any(|page| {
        page.media.continuous != first.media.continuous
            || page.media.width_um != first.media.width_um
            || page.dpi != first.dpi
    }) {
        return Err(PageError::MixedBatch);
    }
    for page in pages {
        continuous_capabilities(&page.media, printer)?;
    }
    let copies = job.options.copies;
    let labels = u64::try_from(pages.len())
        .ok()
        .and_then(|pages| pages.checked_mul(u64::from(copies)))
        .filter(|labels| (1..=u64::from(u8::MAX)).contains(labels))
        .ok_or(PageError::BatchLabelCount)?;
    // At most 255, so the labels fit the copies.
    let mut options = protocol_options(job, labels as u16, &first.media, printer)?;
    if job.continuous.is_some_and(|continuous| {
        continuous.chain_copies && continuous.cut_mode == ContinuousCutMode::AfterEach
    }) {
        options.cut_every = u8::try_from(copies).map_err(|_| PageError::CutEveryRange)?;
    }
    options.copies = 1;
    options.continuous = first.media.continuous;
    options.brother_media = Some(protocol::BrotherMedia {
        width_mm: millimetres(first.media.width_um)?,
        length_mm: if first.media.continuous {
            0
        } else {
            millimetres(first.media.height_um)?
        },
        continuous: first.media.continuous,
        feed_margin: 0,
    });
    let mut rasters = Vec::with_capacity(labels as usize);
    for page in pages {
        let raster = fit_to_head(&page.raster.unpack(), printer, &page.media, limits)?;
        for _ in 0..copies {
            rasters.push(raster.clone());
        }
    }
    Ok(protocol::plan_batch_with(
        printer, &rasters, &options, limits,
    )?)
}

/// A Brother media dimension in whole millimetres, rounded half up.
fn millimetres(value_um: i64) -> Result<u8, PageError> {
    u8::try_from(value_um.saturating_add(500) / 1000).map_err(|_| PageError::BrotherMediaRange)
}

/// The protocol options of a job with `copies` copies, its continuous job
/// checked against the printer's continuous-media capabilities and turned
/// into the cut and the cut counter.
fn protocol_options(
    job: &JobOptions,
    copies: u16,
    media: &MediaSpec,
    printer: &PrinterDefinition,
) -> Result<protocol::Options, PageError> {
    let mut options = job.options.clone();
    options.copies = copies;
    let capabilities = continuous_capabilities(media, printer)?;
    let Some(continuous) = &job.continuous else {
        return Ok(options);
    };
    let capabilities = capabilities.ok_or(PageError::ContinuousOptionsWithoutContinuousMedia)?;
    if !capabilities.cut_modes.contains(&continuous.cut_mode) {
        return Err(PageError::CutModeUnsupported);
    }
    if continuous.chain_copies && !capabilities.supports_chained_raster {
        return Err(PageError::ChainedRasterUnsupported);
    }
    let feeds = [
        continuous.extra_feed_before_um,
        continuous.extra_feed_after_um,
    ];
    if feeds.iter().any(|feed| *feed < 0)
        || feeds.iter().any(|feed| {
            (*feed as f64) < capabilities.minimum_extra_feed_mm * 1_000.0
                || (*feed as f64) > capabilities.maximum_extra_feed_mm * 1_000.0
        })
    {
        return Err(PageError::ExtraFeedOutOfRange);
    }
    let cut_every_copies = || u8::try_from(copies).map_err(|_| PageError::CutEveryRange);
    options.cut = continuous.cut_mode != ContinuousCutMode::None;
    options.cut_every = match continuous.cut_mode {
        ContinuousCutMode::AfterEach if continuous.chain_copies => cut_every_copies()?,
        ContinuousCutMode::AfterEach => 1,
        ContinuousCutMode::AfterJob => cut_every_copies()?,
        ContinuousCutMode::None => 1,
    };
    options.continuous = true;
    Ok(options)
}

/// The printer's continuous-media capabilities when the media is
/// continuous, after checking that the printer has them and feeds the
/// media's length; `None` for media that is not continuous.
fn continuous_capabilities<'a>(
    media: &MediaSpec,
    printer: &'a PrinterDefinition,
) -> Result<Option<&'a ContinuousMediaCapabilities>, PageError> {
    if !media.continuous {
        return Ok(None);
    }
    let capabilities = printer
        .continuous_media
        .as_ref()
        .filter(|capabilities| capabilities.supported)
        .ok_or(PageError::ContinuousMediaUnsupported)?;
    let length_mm = media.height_um as f64 / 1_000.0;
    if length_mm < capabilities.minimum_length_mm || length_mm > capabilities.maximum_length_mm {
        return Err(PageError::ContinuousLength);
    }
    Ok(Some(capabilities))
}
