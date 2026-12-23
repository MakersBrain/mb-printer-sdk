// SPDX-License-Identifier: AGPL-3.0-or-later
//! Text with styled runs (document v5). Character settings (face, size, colour, italic,
//! underline, letter spacing) come from each run, falling back to the element; paragraph
//! settings (alignment, line height, overflow) come from the element. Lines wrap across run
//! boundaries, every run on a line shares one baseline, and a line is as tall as its largest
//! run. Elements without runs never come here, so their output is unchanged.

use super::{
    BASIC_FONTS, Ink, RenderError, TextLayout, embedded_advance, micrometres_to_dots, paint,
    sfnt_bytes, slant, underline_rule,
};
use crate::v5::document::{
    Document, FontStyle, HorizontalAlign, TextOverflow, TextRun, VerticalAlign,
};
use crate::v5::limits::ProcessingLimits;
use font8x8::UnicodeFonts;

/// What a text element contributes beyond its box: the defaults every run falls back to.
pub(super) struct Defaults<'a> {
    pub font_resource: Option<&'a String>,
    pub font_size: i64,
    pub color: Option<&'a String>,
    pub italic: bool,
    pub underline: bool,
    pub letter_spacing: i64,
}

/// The inks a text element's runs print in, each once, in order of first use. Drawing makes
/// one pass per ink so a rotated element can turn each colour onto the canvas separately.
pub(super) fn inks(defaults: &Defaults<'_>, runs: &[TextRun]) -> Vec<Ink> {
    let mut inks: Vec<Ink> = Vec::new();
    for run in runs {
        let ink = Ink::from_colour(run.color.as_ref().or(defaults.color));
        if !inks.contains(&ink) {
            inks.push(ink);
        }
    }
    inks
}

/// Draws the glyphs and underlines of the runs whose ink is `only` (all runs when `None`),
/// painted in `ink`: their own ink for printing, black for a mask or a layer to be rotated.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    canvas: &mut super::GrayRaster,
    layout: TextLayout,
    defaults: &Defaults<'_>,
    runs: &[TextRun],
    doc: &Document,
    limits: &ProcessingLimits,
    only: Option<Ink>,
    ink: Ink,
) -> Result<(), RenderError> {
    let fonts = Fonts::load(defaults, runs, doc, limits)?;
    let faces = fonts.faces()?;
    let styles = styles(defaults, runs, &fonts, &faces, doc.media.dpi);
    let laid = lay_out(layout, runs, &styles, &faces);
    let clip = Clip::of(layout);
    let mut top = match layout.vertical {
        VerticalAlign::Top => layout.y,
        VerticalAlign::Middle => layout.y + (layout.h - laid.height) / 2,
        VerticalAlign::Bottom => layout.y + layout.h - laid.height,
    };
    for line in &laid.lines {
        let baseline = top + line.baseline;
        let mut pen = match layout.horizontal {
            HorizontalAlign::Left => layout.x,
            HorizontalAlign::Center => layout.x + (layout.w - line.width) / 2,
            HorizontalAlign::Right => layout.x + layout.w - line.width,
        };
        for piece in &line.pieces {
            let style = &laid.styles[piece.style];
            let advance = advance(&faces[style.face], style, &piece.text);
            if only.is_none_or(|only| only == style.ink) {
                let painted = TextLayout {
                    size: style.size,
                    spacing: style.spacing,
                    italic: style.italic,
                    ink,
                    ..layout
                };
                match &faces[style.face] {
                    Face::Embedded { shaper, raster } => {
                        draw_embedded(
                            canvas,
                            painted,
                            clip,
                            shaper,
                            raster,
                            &piece.text,
                            pen,
                            baseline,
                        );
                        if style.underline {
                            let units = i64::from(shaper.units_per_em().max(1));
                            let (position, thickness) = shaper
                                .underline_metrics()
                                .map_or((-units / 10, units / 20), |m| {
                                    (i64::from(m.position), i64::from(m.thickness))
                                });
                            let scale = |value: i64| {
                                super::round_ratio(
                                    i128::from(value) * i128::from(style.size),
                                    i128::from(units),
                                ) as i32
                            };
                            underline_rule(
                                canvas,
                                painted,
                                pen,
                                advance,
                                baseline - scale(position),
                                scale(thickness).max(1),
                            );
                        }
                    }
                    Face::Bitmap => {
                        draw_bitmap(canvas, painted, clip, &piece.text, pen, baseline);
                        if style.underline {
                            let scale = (style.size / 8).max(1);
                            underline_rule(canvas, painted, pen, advance, baseline, scale);
                        }
                    }
                }
            }
            pen += advance;
        }
        top += line.pitch;
    }
    Ok(())
}

/// The height the runs need in a box of `width` dots, for auto-height text.
pub(super) fn height(
    layout: TextLayout,
    defaults: &Defaults<'_>,
    runs: &[TextRun],
    doc: &Document,
    limits: &ProcessingLimits,
) -> Result<i32, RenderError> {
    let fonts = Fonts::load(defaults, runs, doc, limits)?;
    let faces = fonts.faces()?;
    let styles = styles(defaults, runs, &fonts, &faces, doc.media.dpi);
    Ok(lay_out(layout, runs, &styles, &faces).height)
}

/// The decoded font resources the runs use, in the order `Style::face` counts them (after the
/// built-in bitmap face at index 0).
struct Fonts {
    ids: Vec<String>,
    bytes: Vec<Vec<u8>>,
}
impl Fonts {
    fn load(
        defaults: &Defaults<'_>,
        runs: &[TextRun],
        doc: &Document,
        limits: &ProcessingLimits,
    ) -> Result<Self, RenderError> {
        let mut fonts = Self {
            ids: Vec::new(),
            bytes: Vec::new(),
        };
        let wanted = defaults.font_resource.into_iter().chain(
            runs.iter()
                .filter_map(|run| run.font_resource.as_ref()?.as_ref()),
        );
        for id in wanted {
            if fonts.ids.contains(id) {
                continue;
            }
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
            fonts.ids.push(id.clone());
            fonts.bytes.push(bytes);
        }
        Ok(fonts)
    }
    fn faces(&self) -> Result<Vec<Face<'_>>, RenderError> {
        let mut faces = vec![Face::Bitmap];
        for bytes in &self.bytes {
            faces.push(Face::Embedded {
                shaper: Box::new(
                    rustybuzz::Face::from_slice(bytes, 0)
                        .ok_or_else(|| RenderError::Font("cannot parse OpenType face".into()))?,
                ),
                raster: Box::new(
                    fontdue::Font::from_bytes(bytes.as_slice(), fontdue::FontSettings::default())
                        .map_err(|e| RenderError::Font(e.to_string()))?,
                ),
            });
        }
        Ok(faces)
    }
    /// Index into `faces()` for a resource id; 0, the bitmap face, when there is none.
    fn index(&self, id: Option<&String>) -> usize {
        id.and_then(|id| self.ids.iter().position(|known| known == id))
            .map_or(0, |at| at + 1)
    }
}

enum Face<'a> {
    Embedded {
        shaper: Box<rustybuzz::Face<'a>>,
        raster: Box<fontdue::Font>,
    },
    /// The built-in 8x8 face of elements without a font resource.
    Bitmap,
}
impl Face<'_> {
    /// Distance above and below the baseline at `size` dots.
    fn extent(&self, size: i32) -> (i32, i32) {
        match self {
            Self::Embedded { shaper, .. } => {
                let units = i64::from(shaper.units_per_em().max(1));
                let size = i64::from(size);
                (
                    (i64::from(shaper.ascender()) * size / units) as i32,
                    (-i64::from(shaper.descender()) * size / units) as i32,
                )
            }
            // The 8x8 cell has no descender: its bottom is the baseline.
            Self::Bitmap => (8 * (size / 8).max(1), 0),
        }
    }
    /// The em box a line of this face takes without a line height, as v4 stacked them.
    fn em(&self, size: i32) -> i32 {
        match self {
            Self::Embedded { .. } => size,
            Self::Bitmap => 8 * (size / 8).max(1),
        }
    }
}

/// A run's settings resolved against the element, in dots.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Style {
    face: usize,
    size: i32,
    ink: Ink,
    /// Slant the glyphs: italic was asked for and the face is upright.
    italic: bool,
    underline: bool,
    spacing: i32,
}
fn styles(
    defaults: &Defaults<'_>,
    runs: &[TextRun],
    fonts: &Fonts,
    faces: &[Face<'_>],
    dpi: u16,
) -> Vec<Style> {
    runs.iter()
        .map(|run| {
            // Absent: the element's face; null: the built-in one.
            let id = match &run.font_resource {
                None => defaults.font_resource,
                Some(id) => id.as_ref(),
            };
            let face = fonts.index(id);
            let italic = run
                .font_style
                .map_or(defaults.italic, |style| style == FontStyle::Italic);
            let upright = match &faces[face] {
                Face::Embedded { shaper, .. } => !shaper.is_italic(),
                Face::Bitmap => true,
            };
            Style {
                face,
                size: micrometres_to_dots(run.font_size.unwrap_or(defaults.font_size), dpi).max(8)
                    as i32,
                ink: Ink::from_colour(run.color.as_ref().or(defaults.color)),
                italic: italic && upright,
                underline: run.underline.unwrap_or(defaults.underline),
                spacing: micrometres_to_dots(
                    run.letter_spacing.unwrap_or(defaults.letter_spacing),
                    dpi,
                ) as i32,
            }
        })
        .collect()
}

/// Text of one style on one line.
#[derive(Clone)]
struct Piece {
    style: usize,
    text: String,
}
struct Line {
    pieces: Vec<Piece>,
    /// Advance of the pieces, without the spaces a wrap left at its end.
    width: i32,
    /// Baseline-to-baseline distance from this line to the next.
    pitch: i32,
    /// Where the baseline sits below the top of the line.
    baseline: i32,
}
struct Laid {
    lines: Vec<Line>,
    height: i32,
    /// The styles the lines were laid out with; shrink-to-fit scales their sizes.
    styles: Vec<Style>,
}

fn advance(face: &Face<'_>, style: &Style, text: &str) -> i32 {
    match face {
        Face::Embedded { shaper, .. } => embedded_advance(shaper, text, style.size, style.spacing),
        Face::Bitmap => {
            text.chars().count() as i32 * (8 * (style.size / 8).max(1) + style.spacing).max(1)
        }
    }
}

fn lay_out(layout: TextLayout, runs: &[TextRun], styles: &[Style], faces: &[Face<'_>]) -> Laid {
    // Runs that resolve to the same style share one index, so they join and shape as one.
    let same: Vec<usize> = styles
        .iter()
        .map(|style| styles.iter().position(|other| other == style).unwrap_or(0))
        .collect();
    let paragraphs = paragraphs(runs, &same);
    let wrap = matches!(
        layout.overflow,
        TextOverflow::WordWrap | TextOverflow::AutoHeight
    );
    let mut styles = styles.to_vec();
    if matches!(layout.overflow, TextOverflow::ShrinkToFit) {
        // Every run shrinks by the same factor, a dot of the largest size at a time.
        let largest = styles.iter().map(|style| style.size).max().unwrap_or(1);
        for target in (1..=largest).rev() {
            let scaled: Vec<Style> = styles
                .iter()
                .map(|style| Style {
                    size: (i64::from(style.size) * i64::from(target) / i64::from(largest)).max(1)
                        as i32,
                    ..*style
                })
                .collect();
            let lines = build_lines(&paragraphs, &scaled, faces, layout.w, false, layout);
            let wide = lines.iter().any(|line| line.width > layout.w);
            let tall = lines.iter().map(|line| line.pitch).sum::<i32>() > layout.h;
            if target == 1 || !(wide || tall) {
                styles = scaled;
                break;
            }
        }
    }
    let mut lines = build_lines(&paragraphs, &styles, faces, layout.w, wrap, layout);
    if !matches!(layout.overflow, TextOverflow::AutoHeight) {
        // A clipped box keeps every line whose baseline lies inside it, and at least one.
        let mut top = 0;
        let mut keep = 0;
        for line in &lines {
            if keep > 0 && top + line.baseline > layout.h {
                break;
            }
            top += line.pitch;
            keep += 1;
        }
        lines.truncate(keep);
    }
    let height = lines.iter().map(|line| line.pitch).sum();
    Laid {
        lines,
        height,
        styles,
    }
}

/// One paragraph per `\n`: its pieces, and the style an empty paragraph takes its height from.
fn paragraphs(runs: &[TextRun], styles: &[usize]) -> Vec<(Vec<Piece>, usize)> {
    let mut paragraphs = vec![(Vec::new(), 0)];
    for (run, style) in runs.iter().zip(styles.iter().copied()) {
        for (index, part) in run.text.split('\n').enumerate() {
            if index > 0 {
                paragraphs.push((Vec::new(), style));
            }
            let current = paragraphs.last_mut().expect("starts with one paragraph");
            if current.0.is_empty() {
                current.1 = style;
            }
            if !part.is_empty() {
                current.0.push(Piece {
                    style,
                    text: part.to_owned(),
                });
            }
        }
    }
    paragraphs
}

/// Words and the spaces between them, each split where the style changes.
fn tokens(pieces: &[Piece]) -> Vec<(bool, Vec<Piece>)> {
    let mut tokens: Vec<(bool, Vec<Piece>)> = Vec::new();
    for piece in pieces {
        for character in piece.text.chars() {
            let space = character.is_whitespace();
            if tokens.last().is_none_or(|(kind, _)| *kind != space) {
                tokens.push((space, Vec::new()));
            }
            let parts = &mut tokens.last_mut().expect("just pushed").1;
            match parts.last_mut() {
                Some(last) if last.style == piece.style => last.text.push(character),
                _ => parts.push(Piece {
                    style: piece.style,
                    text: character.to_string(),
                }),
            }
        }
    }
    tokens
}

fn build_lines(
    paragraphs: &[(Vec<Piece>, usize)],
    styles: &[Style],
    faces: &[Face<'_>],
    width: i32,
    wrap: bool,
    layout: TextLayout,
) -> Vec<Line> {
    let measure = |pieces: &[Piece]| -> i32 {
        pieces
            .iter()
            .map(|piece| {
                let style = &styles[piece.style];
                advance(&faces[style.face], style, &piece.text)
            })
            .sum()
    };
    let mut lines = Vec::new();
    for (pieces, empty_style) in paragraphs {
        let mut rows: Vec<Vec<Piece>> = Vec::new();
        if !wrap {
            let mut row = Vec::new();
            append(&mut row, pieces.clone());
            rows.push(row);
        } else {
            // Spaces are kept inside a line, as `white-space: pre-wrap` does; where a line
            // wraps, the spaces at the break are dropped. Rows are measured whole, as drawn.
            let mut row: Vec<Piece> = Vec::new();
            let mut spaces: Vec<Piece> = Vec::new();
            let mut first = true;
            for (space, parts) in tokens(pieces) {
                if space {
                    spaces = parts;
                    continue;
                }
                let gap = std::mem::take(&mut spaces);
                if first {
                    // The paragraph's leading spaces stay.
                    first = false;
                    append(&mut row, gap);
                    break_word(parts, &mut row, &mut rows, width, &measure);
                    continue;
                }
                let mut candidate = row.clone();
                append(&mut candidate, gap);
                append(&mut candidate, parts.clone());
                if !row.is_empty() && measure(&candidate) <= width {
                    row = candidate;
                    continue;
                }
                if !row.is_empty() {
                    rows.push(std::mem::take(&mut row));
                }
                break_word(parts, &mut row, &mut rows, width, &measure);
            }
            rows.push(row);
        }
        for row in rows {
            let used: Vec<usize> = if row.is_empty() {
                vec![*empty_style]
            } else {
                row.iter().map(|piece| piece.style).collect()
            };
            let size = used.iter().map(|&s| styles[s].size).max().unwrap_or(1);
            let (ascent, descent) = used.iter().fold((0, 0), |(a, d), &s| {
                let (sa, sd) = faces[styles[s].face].extent(styles[s].size);
                (a.max(sa), d.max(sd))
            });
            let (pitch, baseline) = match layout.line_height_permille {
                // CSS centres the tallest ascent plus descent in the line box (half-leading).
                Some(permille) => {
                    let pitch = (size * permille / 1000).max(1);
                    (pitch, (pitch - ascent - descent) / 2 + ascent)
                }
                // Stacked em boxes with the baseline at their bottom, as v4 printed.
                None => {
                    let em = used
                        .iter()
                        .map(|&s| faces[styles[s].face].em(styles[s].size))
                        .max()
                        .unwrap_or(1)
                        .max(1);
                    (em, em)
                }
            };
            let width = measure(&row);
            lines.push(Line {
                pieces: row,
                width,
                pitch,
                baseline,
            });
        }
    }
    lines
}

/// Places a word character by character, starting new rows where it overflows.
fn break_word(
    parts: Vec<Piece>,
    row: &mut Vec<Piece>,
    rows: &mut Vec<Vec<Piece>>,
    width: i32,
    measure: &impl Fn(&[Piece]) -> i32,
) {
    let mut whole = row.clone();
    append(&mut whole, parts.clone());
    if measure(&whole) <= width {
        *row = whole;
        return;
    }
    for piece in parts {
        for character in piece.text.chars() {
            let single = vec![Piece {
                style: piece.style,
                text: character.to_string(),
            }];
            let mut candidate = row.clone();
            append(&mut candidate, single.clone());
            if !row.is_empty() && measure(&candidate) > width {
                rows.push(std::mem::take(row));
                *row = single;
            } else {
                *row = candidate;
            }
        }
    }
}

/// Adds pieces to a row, joining neighbours of one style so they are shaped together.
fn append(row: &mut Vec<Piece>, pieces: Vec<Piece>) {
    for piece in pieces {
        match row.last_mut() {
            Some(last) if last.style == piece.style => last.text.push_str(&piece.text),
            _ => row.push(piece),
        }
    }
}

/// The box glyphs are clipped to; auto-height text may run below it.
#[derive(Clone, Copy)]
struct Clip {
    x: i32,
    y: i32,
    right: i32,
    bottom: Option<i32>,
}
impl Clip {
    fn of(layout: TextLayout) -> Self {
        Self {
            x: layout.x,
            y: layout.y,
            right: layout.x + layout.w,
            bottom: (!matches!(layout.overflow, TextOverflow::AutoHeight))
                .then_some(layout.y + layout.h),
        }
    }
    fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right && y >= self.y && self.bottom.is_none_or(|bottom| y < bottom)
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_embedded(
    canvas: &mut super::GrayRaster,
    layout: TextLayout,
    clip: Clip,
    shaper: &rustybuzz::Face<'_>,
    raster: &fontdue::Font,
    text: &str,
    origin: i32,
    baseline: i32,
) {
    let mut buffer = rustybuzz::UnicodeBuffer::new();
    buffer.push_str(text);
    let shaped = rustybuzz::shape(shaper, &[], buffer);
    let units = i128::from(shaper.units_per_em());
    let scale =
        |value: i64| super::round_ratio(i128::from(value) * i128::from(layout.size), units) as i32;
    let mut pen_units = 0i64;
    let mut pen_spacing = 0i32;
    for (info, position) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
        let (metrics, bitmap) = raster.rasterize_indexed(info.glyph_id as u16, layout.size as f32);
        let gx =
            origin + pen_spacing + scale(pen_units + i64::from(position.x_offset)) + metrics.xmin;
        let gy =
            baseline - scale(i64::from(position.y_offset)) - metrics.height as i32 - metrics.ymin;
        for yy in 0..metrics.height {
            for xx in 0..metrics.width {
                let py = gy + yy as i32;
                let px = gx + xx as i32 + slant(layout.italic, baseline, py);
                let alpha = bitmap[yy * metrics.width + xx];
                if alpha > 0 && clip.contains(px, py) {
                    paint(canvas, px, py, layout.ink, alpha)
                }
            }
        }
        pen_units += i64::from(position.x_advance);
        pen_spacing += layout.spacing;
    }
}

fn draw_bitmap(
    canvas: &mut super::GrayRaster,
    layout: TextLayout,
    clip: Clip,
    text: &str,
    origin: i32,
    baseline: i32,
) {
    let scale = (layout.size / 8).max(1);
    let cell = (8 * scale + layout.spacing).max(1);
    let top = baseline - 8 * scale;
    let mut x = origin;
    for character in text.chars() {
        if let Some(glyph) = BASIC_FONTS.get(character) {
            for (row, bits) in glyph.iter().enumerate() {
                for column in 0..8 {
                    if bits & (1 << column) == 0 {
                        continue;
                    }
                    for yy in 0..scale {
                        for xx in 0..scale {
                            let py = top + row as i32 * scale + yy;
                            let px = x + column * scale + xx + slant(layout.italic, baseline, py);
                            if clip.contains(px, py) {
                                paint(canvas, px, py, layout.ink, 255)
                            }
                        }
                    }
                }
            }
        }
        x += cell;
    }
}
