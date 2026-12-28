// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rasters at the printer's dots: grey, colour and one-bit rasters, the
//! dithering that turns grey levels into dots, and the head geometry
//! (rotation, placement, packing).
//!
//! Dithering happens here (plan 3.2). [`prepare`] turns rendered pages,
//! colour, grey or already one-bit, into the packed one-bit pages that
//! [`crate::page::plan_pages`] plans: a colour page is converted to grey
//! with [`grey_of`] over white paper, the page is dithered with the
//! output's [`RasterSettings`], and each [`RasterRegion`], an image with its
//! own setting, is dithered again inside its rectangle only (story E4-20).
//! mb-studio-render keeps a copy of [`GrayRaster::dither`] for its v5
//! renderer until that renderer goes, held to the same dots by its
//! `tests/dither_copies.rs`.
use crate::page::{MediaSpec, Page};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrayRaster {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonoRaster {
    pub width: u32,
    pub height: u32,
    /// One byte per pixel: 0 for white and 1 for black.
    pub pixels: Vec<u8>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dither {
    Auto,
    Threshold(u8),
    Bayer2,
    Bayer4,
    FloydSteinberg,
    Atkinson,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rotation {
    Zero,
    Clockwise90,
    Half,
    CounterClockwise90,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Left,
    Center,
    Right,
}
#[derive(Debug, Clone, Copy, Error, PartialEq, Eq)]
pub enum RasterError {
    #[error("pixel buffer has the wrong length")]
    Length,
    #[error("head width must be positive")]
    HeadWidth,
    #[error("raster dimensions overflow or exceed the configured limit")]
    Dimensions,
    #[error("raster placement is outside the destination")]
    Placement,
}

fn checked_pixel_len(width: u32, height: u32, max_pixels: u64) -> Result<usize, RasterError> {
    if width == 0 || height == 0 {
        return Err(RasterError::Dimensions);
    }
    let pixels = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or(RasterError::Dimensions)?;
    if pixels > max_pixels {
        return Err(RasterError::Dimensions);
    }
    usize::try_from(pixels).map_err(|_| RasterError::Dimensions)
}

impl GrayRaster {
    pub fn try_new(
        width: u32,
        height: u32,
        white: u8,
        max_pixels: u64,
    ) -> Result<Self, RasterError> {
        let len = checked_pixel_len(width, height, max_pixels)?;
        Ok(Self {
            width,
            height,
            pixels: vec![white; len],
        })
    }

    pub fn new(width: u32, height: u32, white: u8) -> Self {
        Self {
            width,
            height,
            pixels: vec![white; width as usize * height as usize],
        }
    }
    /// A raster of `pixels`, one grey level per pixel, 0 black to 255 white,
    /// rows top to bottom, checked against its size and `max_pixels`.
    pub fn from_pixels(
        width: u32,
        height: u32,
        pixels: Vec<u8>,
        max_pixels: u64,
    ) -> Result<Self, RasterError> {
        if checked_pixel_len(width, height, max_pixels)? != pixels.len() {
            return Err(RasterError::Length);
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }
    pub fn validate(&self) -> Result<(), RasterError> {
        let expected = checked_pixel_len(self.width, self.height, u64::MAX)?;
        if self.pixels.len() == expected {
            Ok(())
        } else {
            Err(RasterError::Length)
        }
    }
    /// The raster's dots in `mode`: 1 where a dot prints.
    pub fn dither(&self, mode: Dither) -> Result<MonoRaster, RasterError> {
        self.validate()?;
        let mut out = vec![0; self.pixels.len()];
        let whole = Area {
            x: 0,
            y: 0,
            width: self.width as usize,
            height: self.height as usize,
        };
        dither_area(self, mode, whole, &mut out);
        Ok(MonoRaster {
            width: self.width,
            height: self.height,
            pixels: out,
        })
    }

    /// The raster's dots as a page of an output prints them: the whole
    /// raster dithered with `settings`, then each region in order, with its
    /// own settings, inside the part of its rectangle that is on the raster,
    /// over the dots before it. Without regions this is
    /// [`dither`](Self::dither) of `settings`' mode. A region changes no dot
    /// outside its rectangle.
    pub fn dither_regions(
        &self,
        settings: RasterSettings,
        regions: &[RasterRegion],
    ) -> Result<MonoRaster, RasterError> {
        let mut dots = self.dither(settings.mode())?;
        for region in regions {
            if let Some(area) = region.area(self.width, self.height) {
                dither_area(
                    self,
                    region.settings(settings).mode(),
                    area,
                    &mut dots.pixels,
                );
            }
        }
        Ok(dots)
    }
}

/// A rectangle of a raster, in pixels, wholly inside it and not empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Area {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

/// The 4 x 4 ordered matrix of `Dither::Auto` and `Dither::Bayer4`.
const BAYER4: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// Dithers `area` of `r` in `mode` into `out`, one byte per pixel of the
/// whole raster, 1 where a dot prints, and writes no byte outside the area.
/// The ordered matrices keep the phase of the whole raster, so an area
/// dithers as the same mode does there across the raster. An error
/// diffusion starts at the area's top-left corner and drops what it would
/// carry outside the area, as it does at the raster's edges. For the whole
/// raster this is the dithering of story E2-12, dot for dot.
fn dither_area(r: &GrayRaster, mode: Dither, area: Area, out: &mut [u8]) {
    let stride = r.width as usize;
    match mode {
        Dither::Auto | Dither::Bayer4 => ordered(r, out, &BAYER4, 16, area),
        Dither::Bayer2 => ordered(r, out, &[[0, 2], [3, 1]], 4, area),
        Dither::Threshold(t) => {
            for y in area.y..area.y + area.height {
                let start = y * stride + area.x;
                let end = start + area.width;
                for (dot, &value) in out[start..end].iter_mut().zip(&r.pixels[start..end]) {
                    *dot = (value < t) as u8
                }
            }
        }
        Dither::FloydSteinberg => {
            let mut work = area_work(r, area, 16);
            let w = area.width;
            let h = area.height;
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    let old = work[i].clamp(0, 4080);
                    let new = if old < 2048 { 0 } else { 4080 };
                    out[(area.y + y) * stride + area.x + x] = (new == 0) as u8;
                    let e = old - new;
                    if x + 1 < w {
                        work[i + 1] += e * 7 / 16
                    }
                    if y + 1 < h {
                        if x > 0 {
                            work[i + w - 1] += e * 3 / 16
                        }
                        work[i + w] += e * 5 / 16;
                        if x + 1 < w {
                            work[i + w + 1] += e / 16
                        }
                    }
                }
            }
        }
        Dither::Atkinson => {
            let mut work = area_work(r, area, 8);
            let w = area.width;
            let h = area.height;
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    let old = work[i].clamp(0, 2040);
                    let new = if old < 1024 { 0 } else { 2040 };
                    out[(area.y + y) * stride + area.x + x] = (new == 0) as u8;
                    let error = (old - new) / 8;
                    for (dx, dy) in [(1, 0), (2, 0), (-1, 1), (0, 1), (1, 1), (0, 2)] {
                        let nx = x as isize + dx;
                        let ny = y as isize + dy;
                        if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                            work[ny as usize * w + nx as usize] += error
                        }
                    }
                }
            }
        }
    }
}

/// The grey levels of `area`, row by row, each times `scale`: the working
/// values of an error diffusion.
fn area_work(r: &GrayRaster, area: Area, scale: i32) -> Vec<i32> {
    let stride = r.width as usize;
    let mut work = Vec::with_capacity(area.width * area.height);
    for y in area.y..area.y + area.height {
        let start = y * stride + area.x;
        work.extend(
            r.pixels[start..start + area.width]
                .iter()
                .map(|&value| i32::from(value) * scale),
        );
    }
    work
}

fn ordered<const N: usize>(
    r: &GrayRaster,
    out: &mut [u8],
    m: &[[u8; N]; N],
    levels: u16,
    area: Area,
) {
    let stride = r.width as usize;
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            let threshold = ((m[y % N][x % N] as u16 * 256 + 128) / levels) as u8;
            out[y * stride + x] = (r.pixels[y * stride + x] < threshold) as u8
        }
    }
}
impl MonoRaster {
    pub fn try_new(width: u32, height: u32, max_pixels: u64) -> Result<Self, RasterError> {
        let len = checked_pixel_len(width, height, max_pixels)?;
        Ok(Self {
            width,
            height,
            pixels: vec![0; len],
        })
    }

    /// Copy a complete source raster at a non-negative destination origin.
    pub fn blit(&mut self, source: &Self, x: u32, y: u32) -> Result<(), RasterError> {
        self.validate()?;
        source.validate()?;
        let right = x.checked_add(source.width).ok_or(RasterError::Placement)?;
        let bottom = y.checked_add(source.height).ok_or(RasterError::Placement)?;
        if right > self.width || bottom > self.height {
            return Err(RasterError::Placement);
        }
        let source_width = usize::try_from(source.width).map_err(|_| RasterError::Dimensions)?;
        let destination_width = usize::try_from(self.width).map_err(|_| RasterError::Dimensions)?;
        let x = usize::try_from(x).map_err(|_| RasterError::Dimensions)?;
        for row in 0..usize::try_from(source.height).map_err(|_| RasterError::Dimensions)? {
            let source_start = row
                .checked_mul(source_width)
                .ok_or(RasterError::Dimensions)?;
            let destination_start = usize::try_from(y)
                .map_err(|_| RasterError::Dimensions)?
                .checked_add(row)
                .and_then(|value| value.checked_mul(destination_width))
                .and_then(|value| value.checked_add(x))
                .ok_or(RasterError::Dimensions)?;
            self.pixels[destination_start..destination_start + source_width]
                .copy_from_slice(&source.pixels[source_start..source_start + source_width]);
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<(), RasterError> {
        let expected = checked_pixel_len(self.width, self.height, u64::MAX)?;
        if self.pixels.len() == expected && self.pixels.iter().all(|&x| x <= 1) {
            Ok(())
        } else {
            Err(RasterError::Length)
        }
    }
    pub fn rotate(&self, r: Rotation) -> Self {
        match r {
            Rotation::Zero => self.clone(),
            Rotation::Half => {
                let mut p = self.pixels.clone();
                p.reverse();
                Self {
                    width: self.width,
                    height: self.height,
                    pixels: p,
                }
            }
            Rotation::Clockwise90 | Rotation::CounterClockwise90 => {
                let mut o = Self {
                    width: self.height,
                    height: self.width,
                    pixels: vec![0; self.pixels.len()],
                };
                for y in 0..self.height {
                    for x in 0..self.width {
                        let (nx, ny) = if r == Rotation::Clockwise90 {
                            (self.height - 1 - y, x)
                        } else {
                            (y, self.width - 1 - x)
                        };
                        o.pixels[(ny * o.width + nx) as usize] =
                            self.pixels[(y * self.width + x) as usize]
                    }
                }
                o
            }
        }
    }
    pub fn fit_head(&self, head_width: u32, align: Fit) -> Result<Self, RasterError> {
        self.place_on_head(head_width, align, 0, 0)
    }
    /// Match the legacy/native printer contract, whose head alignment is
    /// calculated in packed-byte columns before applying dot offsets.
    pub fn place_on_head_byte_aligned(
        &self,
        head_width: u32,
        align: Fit,
        offset_x: i32,
        offset_y: i32,
    ) -> Result<Self, RasterError> {
        if head_width == 0 || self.width > head_width {
            return Err(RasterError::HeadWidth);
        }
        let packed_width = self.width.div_ceil(8) * 8;
        let base = match align {
            Fit::Left => 0,
            Fit::Center => ((head_width / 8 - packed_width / 8) / 2) * 8,
            Fit::Right => head_width - packed_width,
        };
        self.place_on_head(head_width, Fit::Left, base as i32 + offset_x, offset_y)
    }
    pub fn place_on_head(
        &self,
        head_width: u32,
        align: Fit,
        offset_x: i32,
        offset_y: i32,
    ) -> Result<Self, RasterError> {
        if head_width == 0 {
            return Err(RasterError::HeadWidth);
        }
        let height = self.height + offset_y.max(0) as u32;
        let mut o = Self {
            width: head_width,
            height,
            pixels: vec![0; head_width as usize * height as usize],
        };
        let copy = self.width.min(head_width);
        let src = match align {
            Fit::Left => 0,
            Fit::Center => (self.width - copy) / 2,
            Fit::Right => self.width - copy,
        };
        let dst = match align {
            Fit::Left => 0,
            Fit::Center => (head_width - copy) / 2,
            Fit::Right => head_width - copy,
        };
        for y in 0..self.height {
            for x in 0..copy {
                let sx = src + x;
                let dx = dst as i64 + x as i64 + offset_x as i64;
                let dy = y as i64 + offset_y as i64;
                if dx >= 0 && dy >= 0 && dx < head_width as i64 && dy < height as i64 {
                    o.pixels[(dy as u32 * head_width + dx as u32) as usize] =
                        self.pixels[(y * self.width + sx) as usize]
                }
            }
        }
        Ok(o)
    }
    pub fn mirror_horizontal(&self) -> Self {
        let mut o = self.clone();
        for y in 0..self.height {
            for x in 0..self.width {
                o.pixels[(y * self.width + x) as usize] =
                    self.pixels[(y * self.width + self.width - 1 - x) as usize]
            }
        }
        o
    }
    pub fn pad_rows(&self, before: u32, after: u32) -> Self {
        let height = before + self.height + after;
        let mut o = Self {
            width: self.width,
            height,
            pixels: vec![0; (self.width * height) as usize],
        };
        let start = (before * self.width) as usize;
        o.pixels[start..start + self.pixels.len()].copy_from_slice(&self.pixels);
        o
    }
    pub fn pack_msb(&self) -> Result<Vec<u8>, RasterError> {
        self.validate()?;
        let stride = self.width.div_ceil(8);
        let mut out = vec![0; stride as usize * self.height as usize];
        for y in 0..self.height {
            for x in 0..self.width {
                if self.pixels[(y * self.width + x) as usize] != 0 {
                    out[(y * stride + x / 8) as usize] |= 0x80 >> (x % 8)
                }
            }
        }
        Ok(out)
    }
}

/// Validated one-bit rows, most-significant bit first, with black bits set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackedMonoRaster {
    width: u32,
    height: u32,
    stride: u32,
    bytes: Vec<u8>,
}

impl PackedMonoRaster {
    pub fn try_new(
        width: u32,
        height: u32,
        bytes: Vec<u8>,
        max_pixels: u64,
    ) -> Result<Self, RasterError> {
        checked_pixel_len(width, height, max_pixels)?;
        let stride = width.checked_add(7).ok_or(RasterError::Dimensions)? / 8;
        let expected = u64::from(stride)
            .checked_mul(u64::from(height))
            .and_then(|value| usize::try_from(value).ok())
            .ok_or(RasterError::Dimensions)?;
        if bytes.len() != expected {
            return Err(RasterError::Length);
        }
        Ok(Self {
            width,
            height,
            stride,
            bytes,
        })
    }

    pub fn from_mono(raster: &MonoRaster, max_pixels: u64) -> Result<Self, RasterError> {
        Self::try_new(raster.width, raster.height, raster.pack_msb()?, max_pixels)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn stride(&self) -> u32 {
        self.stride
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The rows one byte per pixel, 0 for white and 1 for black, as
    /// [`MonoRaster::pack_msb`] packed them. The padding bits at the end of
    /// each row are ignored.
    pub fn unpack(&self) -> MonoRaster {
        let width = self.width as usize;
        let mut pixels = Vec::with_capacity(width * self.height as usize);
        for row in self.bytes.chunks_exact(self.stride as usize) {
            pixels.extend((0..width).map(|x| (row[x / 8] >> (7 - x % 8)) & 1));
        }
        MonoRaster {
            width: self.width,
            height: self.height,
            pixels,
        }
    }

    pub fn validate(&self) -> Result<(), RasterError> {
        checked_pixel_len(self.width, self.height, u64::MAX)?;
        let stride = self.width.checked_add(7).ok_or(RasterError::Dimensions)? / 8;
        let expected = u64::from(stride)
            .checked_mul(u64::from(self.height))
            .and_then(|value| usize::try_from(value).ok())
            .ok_or(RasterError::Dimensions)?;
        if self.stride == stride && self.bytes.len() == expected {
            Ok(())
        } else {
            Err(RasterError::Length)
        }
    }
}

/// A colour raster: sRGB with straight alpha, four bytes per pixel (red,
/// green, blue, alpha), rows top to bottom without padding, as `ImageData`
/// holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaRaster {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl RgbaRaster {
    /// A raster of `pixels`, four bytes per pixel, checked against its size
    /// and `max_pixels`.
    pub fn from_pixels(
        width: u32,
        height: u32,
        pixels: Vec<u8>,
        max_pixels: u64,
    ) -> Result<Self, RasterError> {
        let raster = Self {
            width,
            height,
            pixels,
        };
        raster.checked_len(max_pixels)?;
        Ok(raster)
    }

    fn checked_len(&self, max_pixels: u64) -> Result<(), RasterError> {
        let expected = checked_pixel_len(self.width, self.height, max_pixels)?
            .checked_mul(4)
            .ok_or(RasterError::Dimensions)?;
        if self.pixels.len() == expected {
            Ok(())
        } else {
            Err(RasterError::Length)
        }
    }

    pub fn validate(&self) -> Result<(), RasterError> {
        self.checked_len(u64::MAX)
    }

    /// The grey raster a printer prints of it: each pixel's grey
    /// ([`grey_of`]) over white paper by its alpha ([`grey_over_white`]),
    /// since paper takes no transparency.
    pub fn to_grey(&self) -> Result<GrayRaster, RasterError> {
        self.validate()?;
        Ok(GrayRaster {
            width: self.width,
            height: self.height,
            pixels: self
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&[red, green, blue, alpha]| grey_over_white(red, green, blue, alpha))
                .collect(),
        })
    }
}

/// The grey a colour prints as: its Rec. 709 luminance,
/// `(2126 red + 7152 green + 722 blue) / 10000`, truncated. It is the
/// conversion of v5's renderer (`rec709_luma` in mb-studio-render), and the
/// Studio module's grey conversion is held to it by the shared test vector
/// `fixtures/grey-vector.json`, kept in both SDKs (stories E4-19 and E4-20).
pub const fn grey_of(red: u8, green: u8, blue: u8) -> u8 {
    ((2126 * red as u32 + 7152 * green as u32 + 722 * blue as u32) / 10_000) as u8
}

/// The grey of a colour with straight alpha over white paper:
/// `(grey * alpha + 255 * (255 - alpha) + 127) / 255` with the grey of
/// [`grey_of`], the integer rule of v5's renderer for translucent images
/// (`flatten_on_white` in mb-studio-render). An opaque colour gives its grey
/// and a transparent one white.
pub const fn grey_over_white(red: u8, green: u8, blue: u8, alpha: u8) -> u8 {
    let grey = grey_of(red, green, blue) as u32;
    let alpha = alpha as u32;
    ((grey * alpha + 255 * (255 - alpha) + 127) / 255) as u8
}

/// How grey levels become dots, as the Studio v6 schema names the
/// algorithms of an output profile's `raster` and an image's `rasterHint`
/// (`$defs/dither`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DitherAlgorithm {
    /// Ordered dithering on the 4 x 4 matrix, the schema's default.
    #[default]
    Auto,
    /// A dot wherever the grey is below the threshold.
    Threshold,
    /// Ordered dithering on the 4 x 4 Bayer matrix.
    Bayer,
    /// Floyd-Steinberg error diffusion.
    FloydSteinberg,
    /// Atkinson error diffusion.
    Atkinson,
}

/// How a page of a monochrome output becomes dots: an output profile's
/// `raster` in the Studio v6 schema. A member left out takes the schema's
/// default, `auto` and 128.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RasterSettings {
    #[serde(default)]
    pub dither: DitherAlgorithm,
    /// The grey level below which `threshold` prints a dot; the other
    /// algorithms do not read it.
    #[serde(default = "default_threshold")]
    pub threshold: u8,
}

const fn default_threshold() -> u8 {
    128
}

impl Default for RasterSettings {
    fn default() -> Self {
        Self {
            dither: DitherAlgorithm::Auto,
            threshold: default_threshold(),
        }
    }
}

impl RasterSettings {
    /// The mode [`GrayRaster::dither`] takes, as v5's renderer reads the same
    /// names (`options_for_document` in mb-studio-render): `bayer` is the
    /// 4 x 4 matrix, and only `threshold` reads the threshold.
    pub const fn mode(self) -> Dither {
        match self.dither {
            DitherAlgorithm::Auto => Dither::Auto,
            DitherAlgorithm::Threshold => Dither::Threshold(self.threshold),
            DitherAlgorithm::Bayer => Dither::Bayer4,
            DitherAlgorithm::FloydSteinberg => Dither::FloydSteinberg,
            DitherAlgorithm::Atkinson => Dither::Atkinson,
        }
    }
}

/// An area of a grey or colour page that dithers with settings of its own:
/// an image whose `rasterHint` differs from the output's `raster` (Studio v6
/// schema). The rectangle is in dots from the page's top-left corner; the
/// part of it outside the page is ignored. A setting left out is the page's,
/// as a hint's member left out is the profile's; a setting is never `null`,
/// which the schema's `rasterHint` does not allow either.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RasterRegion {
    pub x: i64,
    pub y: i64,
    pub width: u32,
    pub height: u32,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub dither: Option<DitherAlgorithm>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub threshold: Option<u8>,
}

/// A member that is there: its value, never `null`. A member left out is
/// `None` through `#[serde(default)]`.
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

impl RasterRegion {
    /// The region's settings on a page dithered with `page`.
    pub fn settings(&self, page: RasterSettings) -> RasterSettings {
        RasterSettings {
            dither: self.dither.unwrap_or(page.dither),
            threshold: self.threshold.unwrap_or(page.threshold),
        }
    }

    /// The dots of the rectangle on a page of `width` by `height`, the part
    /// of it the region dithers: none when it is outside the page.
    pub fn dots_on(&self, width: u32, height: u32) -> u64 {
        self.area(width, height)
            .map_or(0, |area| area.width as u64 * area.height as u64)
    }

    /// The part of the rectangle on a raster of `width` by `height`, or
    /// `None` when none of it is.
    fn area(&self, width: u32, height: u32) -> Option<Area> {
        let span = |start: i64, length: u32, size: u32| {
            let from = start.clamp(0, i64::from(size));
            let to = start
                .saturating_add(i64::from(length))
                .clamp(0, i64::from(size));
            (from < to).then(|| (from as usize, (to - from) as usize))
        };
        let (x, width) = span(self.x, self.width, width)?;
        let (y, height) = span(self.y, self.height, height)?;
        Some(Area {
            x,
            y,
            width,
            height,
        })
    }
}

/// A rendered page as the printer side takes it (plan 3.2, `PrinterPage`):
/// its pixels in one of three forms, its dpi and the media it was rendered
/// for, which [`prepare`] keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrinterPage {
    pub form: PageForm,
    pub dpi: u16,
    pub media: MediaSpec,
}

/// The pixels of a [`PrinterPage`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageForm {
    /// A colour page and the regions that dither with their own settings.
    Rgba {
        raster: RgbaRaster,
        regions: Vec<RasterRegion>,
    },
    /// A grey page and the regions that dither with their own settings.
    Grey {
        raster: GrayRaster,
        regions: Vec<RasterRegion>,
    },
    /// A page that is dots already.
    Mono(PackedMonoRaster),
}

/// Why [`prepare`] refused a page: the page's index and the raster's error.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
#[error("page {page}: {source}")]
pub struct PrepareError {
    pub page: usize,
    pub source: RasterError,
}

/// Each page as the packed one-bit page a plan prints
/// ([`crate::page::plan_pages`]), with its dpi and media: a colour page is
/// converted to grey over white paper ([`RgbaRaster::to_grey`]), a grey
/// page, or that grey, is dithered with `settings` and its regions
/// ([`GrayRaster::dither_regions`]), and a one-bit page is kept as it is.
/// A grey page without regions gives the dots of [`GrayRaster::dither`] of
/// `settings`' mode, so v5's grey page and its document's setting give the
/// page v5 prints.
///
/// # Errors
///
/// The first page whose pixels do not match its size.
pub fn prepare(pages: &[PrinterPage], settings: RasterSettings) -> Result<Vec<Page>, PrepareError> {
    pages
        .iter()
        .enumerate()
        .map(|(index, page)| {
            prepare_page(page, settings).map_err(|source| PrepareError {
                page: index,
                source,
            })
        })
        .collect()
}

/// One page of [`prepare`].
///
/// # Errors
///
/// The raster's error when its pixels do not match its size.
pub fn prepare_page(page: &PrinterPage, settings: RasterSettings) -> Result<Page, RasterError> {
    let raster = match &page.form {
        PageForm::Rgba { raster, regions } => PackedMonoRaster::from_mono(
            &raster.to_grey()?.dither_regions(settings, regions)?,
            u64::MAX,
        )?,
        PageForm::Grey { raster, regions } => {
            PackedMonoRaster::from_mono(&raster.dither_regions(settings, regions)?, u64::MAX)?
        }
        PageForm::Mono(raster) => {
            raster.validate()?;
            raster.clone()
        }
    };
    Ok(Page {
        raster,
        dpi: page.dpi,
        media: page.media,
    })
}
