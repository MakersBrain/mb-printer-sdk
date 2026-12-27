// SPDX-License-Identifier: AGPL-3.0-or-later
//! Spike S2: lay out v6 text frames with three candidate engines and return line breaks and
//! glyph positions in micrometres, so one result can drive the canvas, a PDF and a thermal raster.
//!
//! Input is a JSON array of frames shaped like the v6 draft (a story plus the frame's box and
//! overflow). Output is a flat `f32` array, see [`write_element`].

use serde::Deserialize;

#[cfg(feature = "cosmic")]
pub mod cosmic_impl;
/// parley 0.14.0 from crates.io; the wrapper draws a hyphen at a soft-hyphen break itself
/// (the spike's workaround, with the defects the record lists).
#[cfg(feature = "parley")]
pub mod parley_impl {
    use parley_014 as parley;
    const NAME: &str = "parley";
    const WRAPPER_HYPHEN: bool = true;
    fn after_break<B: parley::Brush>(_: &mut parley::Layout<B>, _: parley::Alignment) {}
    include!("parley_impl.rs");
}
/// parley 0.14.0 as it is: no hyphen at a soft-hyphen break (the baseline for comparisons).
#[cfg(feature = "parley-raw")]
pub mod parley_raw_impl {
    use parley_014 as parley;
    const NAME: &str = "parley-raw";
    const WRAPPER_HYPHEN: bool = false;
    fn after_break<B: parley::Brush>(_: &mut parley::Layout<B>, _: parley::Alignment) {}
    include!("parley_impl.rs");
}
/// parley at the head of linebender/parley#827, the alternative fix, on a pre-0.14.0 parley that
/// aligns after breaking (`Layout::align`) where 0.14.0 sets the alignment before (`set_alignment`).
#[cfg(feature = "parley-827")]
pub mod parley_827_impl {
    use parley_827 as parley;
    const NAME: &str = "parley-827";
    const WRAPPER_HYPHEN: bool = false;
    trait SetAlignment {
        fn set_alignment(&mut self, alignment: parley::Alignment, options: parley::AlignmentOptions);
    }
    impl<B: parley::Brush> SetAlignment for parley::Layout<B> {
        fn set_alignment(&mut self, _: parley::Alignment, _: parley::AlignmentOptions) {}
    }
    fn after_break<B: parley::Brush>(layout: &mut parley::Layout<B>, alignment: parley::Alignment) {
        layout.align(alignment, parley::AlignmentOptions::default());
    }
    include!("parley_impl.rs");
}
/// parley at the head of linebender/parley#999: parley's breaker counts and draws the hyphen, so
/// the same wrapper code runs without its own hyphen.
#[cfg(feature = "parley-shy")]
pub mod parley_shy_impl {
    use parley_shy as parley;
    const NAME: &str = "parley-shy";
    const WRAPPER_HYPHEN: bool = false;
    fn after_break<B: parley::Brush>(_: &mut parley::Layout<B>, _: parley::Alignment) {}
    include!("parley_impl.rs");
}
#[cfg(feature = "rb")]
pub mod rb_impl;

#[cfg(target_arch = "wasm32")]
mod ffi;

/// Registered faces: index 0 is DejaVu Sans 400, index 1 DejaVu Sans 700 in every harness.
pub const FAMILY: &str = "DejaVu Sans";

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Overflow {
    NoWrap,
    #[default]
    WordWrap,
    Clip,
    ShrinkToFit,
    AutoHeight,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

/// Character and paragraph settings, every field optional as in v6 `charStyle` + `paragraphStyle`.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct StyleIn {
    /// Index of a registered face.
    pub font: Option<u32>,
    /// Micrometres.
    pub size: Option<f32>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    /// Micrometres.
    pub letter_spacing: Option<f32>,
    pub align: Option<Align>,
    /// Permille of the font size.
    pub line_height: Option<u32>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct RunIn {
    pub text: String,
    #[serde(flatten)]
    pub style: StyleIn,
}

/// One text frame and its story.
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Element {
    /// Box width and height in micrometres (inset already removed).
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub overflow: Overflow,
    pub defaults: StyleIn,
    pub text: String,
    #[serde(default)]
    pub runs: Vec<RunIn>,
    #[serde(default)]
    pub paragraphs: Vec<StyleIn>,
}

/// A run resolved against the story defaults, with its byte range in the story text.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub start: usize,
    pub end: usize,
    pub font: u32,
    pub size: f32,
    pub italic: bool,
    pub underline: bool,
    pub letter_spacing: f32,
}

#[derive(Clone, Debug)]
pub struct Para {
    pub start: usize,
    pub end: usize,
    pub align: Align,
    /// Line height as a factor of the font size.
    pub line_height: f32,
}

/// The default line height when neither the story nor the paragraph sets one (the editor's 1.2).
pub const DEFAULT_LINE_HEIGHT: u32 = 1200;

impl Element {
    pub fn wraps(&self) -> bool {
        matches!(self.overflow, Overflow::WordWrap | Overflow::AutoHeight)
    }
    /// Runs resolved against the defaults; `scale` multiplies sizes (shrink-to-fit).
    pub fn resolved_runs(&self, scale: f32) -> Vec<Run> {
        let d = &self.defaults;
        let resolve = |start: usize, end: usize, s: &StyleIn| Run {
            start,
            end,
            font: s.font.or(d.font).unwrap_or(0),
            size: s.size.or(d.size).unwrap_or(4000.0) * scale,
            italic: s.italic.or(d.italic).unwrap_or(false),
            underline: s.underline.or(d.underline).unwrap_or(false),
            letter_spacing: s.letter_spacing.or(d.letter_spacing).unwrap_or(0.0),
        };
        if self.runs.is_empty() {
            return vec![resolve(0, self.text.len(), &StyleIn::default())];
        }
        let mut at = 0;
        self.runs
            .iter()
            .map(|r| {
                let run = resolve(at, at + r.text.len(), &r.style);
                at += r.text.len();
                run
            })
            .collect()
    }
    pub fn paragraphs(&self) -> Vec<Para> {
        let mut out = Vec::new();
        let mut start = 0;
        for (i, part) in self.text.split('\n').enumerate() {
            let p = self.paragraphs.get(i);
            out.push(Para {
                start,
                end: start + part.len(),
                align: p.and_then(|p| p.align).or(self.defaults.align).unwrap_or_default(),
                line_height: p
                    .and_then(|p| p.line_height)
                    .or(self.defaults.line_height)
                    .unwrap_or(DEFAULT_LINE_HEIGHT) as f32
                    / 1000.0,
            });
            start += part.len() + 1;
        }
        out
    }
}

/// One laid-out line. Character offsets count Unicode scalar values in the story text.
#[derive(Clone, Debug, Default)]
pub struct Line {
    pub start: u32,
    pub end: u32,
    /// Left edge of the line's first glyph, after alignment, micrometres from the box's left.
    pub x: f32,
    /// Baseline, micrometres from the top of the text block.
    pub baseline: f32,
    /// Advance without hanging trailing spaces.
    pub width: f32,
    /// Line box height.
    pub height: f32,
    pub first_glyph: u32,
    pub glyph_count: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Glyph {
    pub id: u32,
    /// Pen position of the glyph origin, micrometres from the box's left and the block's top.
    pub x: f32,
    pub y: f32,
    /// Index of the resolved run that styles it.
    pub run: u32,
    /// First character of its cluster.
    pub cluster: u32,
    pub font: u32,
    pub size: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Laid {
    pub lines: Vec<Line>,
    pub glyphs: Vec<Glyph>,
    pub height: f32,
    /// Shrink-to-fit factor applied to the sizes (1 otherwise).
    pub scale: f32,
}

pub trait Engine {
    fn name(&self) -> &'static str;
    fn add_font(&mut self, bytes: Vec<u8>) -> u32;
    /// Lays out with sizes multiplied by `scale`, wrapping at `width` when `wrap`.
    fn lay_out_scaled(&mut self, element: &Element, scale: f32, wrap: bool) -> Laid;

    /// The frame's overflow rule on top of the engine: shrink-to-fit lays out once unwrapped,
    /// then again at the factor that fits, as the SDK shrinks every run alike.
    fn lay_out(&mut self, element: &Element) -> Laid {
        if element.overflow != Overflow::ShrinkToFit {
            return self.lay_out_scaled(element, 1.0, element.wraps());
        }
        let first = self.lay_out_scaled(element, 1.0, false);
        let widest = first.lines.iter().map(|l| l.width).fold(0.0f32, f32::max);
        let mut scale = 1.0f32;
        if widest > element.width {
            scale = scale.min(element.width / widest);
        }
        if first.height > element.height {
            scale = scale.min(element.height / first.height);
        }
        if scale >= 1.0 {
            return first;
        }
        let mut laid = self.lay_out_scaled(element, scale, false);
        laid.scale = scale;
        laid
    }
}

/// Byte offset to character offset for a story text.
pub struct CharIndex(Vec<u32>);
impl CharIndex {
    pub fn new(text: &str) -> Self {
        let mut map = vec![0u32; text.len() + 1];
        let mut chars = 0u32;
        for (b, c) in text.char_indices() {
            for k in 0..c.len_utf8() {
                map[b + k] = chars;
            }
            chars += 1;
        }
        map[text.len()] = chars;
        Self(map)
    }
    pub fn at(&self, byte: usize) -> u32 {
        self.0[byte.min(self.0.len() - 1)]
    }
}

pub const LINE_FIELDS: usize = 8;
pub const GLYPH_FIELDS: usize = 7;

/// Flat output: `[lines, glyphs, height, scale]`, then 8 numbers per line, then 7 per glyph.
pub fn write_element(laid: &Laid, out: &mut Vec<f32>) {
    out.extend_from_slice(&[
        laid.lines.len() as f32,
        laid.glyphs.len() as f32,
        laid.height,
        laid.scale,
    ]);
    for l in &laid.lines {
        out.extend_from_slice(&[
            l.start as f32,
            l.end as f32,
            l.x,
            l.baseline,
            l.width,
            l.height,
            l.first_glyph as f32,
            l.glyph_count as f32,
        ]);
    }
    for g in &laid.glyphs {
        out.extend_from_slice(&[
            g.id as f32,
            g.x,
            g.y,
            g.run as f32,
            g.cluster as f32,
            g.font as f32,
            g.size,
        ]);
    }
}

/// Parses a JSON array of elements and lays each out.
pub fn lay_out_json(engine: &mut dyn Engine, json: &[u8], out: &mut Vec<f32>) -> Result<(), String> {
    let elements: Vec<Element> = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    out.clear();
    out.push(elements.len() as f32);
    for element in &elements {
        let laid = engine.lay_out(element);
        write_element(&laid, out);
    }
    Ok(())
}

/// Builds the engine this binary was compiled for (wasm builds enable exactly one).
pub fn new_engine(name: &str) -> Option<Box<dyn Engine>> {
    match name {
        #[cfg(feature = "rb")]
        "rb" => Some(Box::new(rb_impl::RbEngine::default())),
        #[cfg(feature = "parley")]
        "parley" => Some(Box::new(parley_impl::ParleyEngine::new())),
        #[cfg(feature = "parley-raw")]
        "parley-raw" => Some(Box::new(parley_raw_impl::ParleyEngine::new())),
        #[cfg(feature = "parley-827")]
        "parley-827" => Some(Box::new(parley_827_impl::ParleyEngine::new())),
        #[cfg(feature = "parley-shy")]
        "parley-shy" => Some(Box::new(parley_shy_impl::ParleyEngine::new())),
        #[cfg(feature = "cosmic")]
        "cosmic" => Some(Box::new(cosmic_impl::CosmicEngine::new())),
        _ => None,
    }
}

/// Glyph runs grouped by line and style for drawing: (line index, run index, glyph range).
pub fn pieces(laid: &Laid) -> Vec<(usize, u32, std::ops::Range<usize>)> {
    let mut out = Vec::new();
    for (li, line) in laid.lines.iter().enumerate() {
        let start = line.first_glyph as usize;
        let end = start + line.glyph_count as usize;
        let mut i = start;
        while i < end {
            let run = laid.glyphs[i].run;
            let mut j = i + 1;
            while j < end && laid.glyphs[j].run == run {
                j += 1;
            }
            out.push((li, run, i..j));
            i = j;
        }
    }
    out
}
