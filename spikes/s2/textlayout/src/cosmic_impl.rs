// SPDX-License-Identifier: AGPL-3.0-or-later
//! Candidate 2: cosmic-text (System76). One `Buffer` per frame; cosmic splits paragraphs at
//! line feeds and aligns each `BufferLine`. Per-run size and line height use `Attrs::metrics`.

use crate::{Align, CharIndex, Element, Engine, FAMILY, Glyph, Laid, Line};
use cosmic_text::{
    Align as CAlign, Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style, Weight, Wrap,
    fontdb,
};

pub struct CosmicEngine {
    fs: FontSystem,
    weights: Vec<u16>,
}

impl CosmicEngine {
    pub fn new() -> Self {
        let fs = FontSystem::new_with_locale_and_db("en-US".into(), fontdb::Database::new());
        Self { fs, weights: Vec::new() }
    }
}

impl Default for CosmicEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine for CosmicEngine {
    fn name(&self) -> &'static str {
        "cosmic"
    }
    fn add_font(&mut self, bytes: Vec<u8>) -> u32 {
        let before = self.fs.db().len();
        self.fs.db_mut().load_font_data(bytes);
        let weight = self.fs.db().faces().nth(before).map_or(400, |f| f.weight.0);
        self.weights.push(weight);
        (self.weights.len() - 1) as u32
    }

    fn lay_out_scaled(&mut self, element: &Element, scale: f32, wrap: bool) -> Laid {
        let text = element.text.as_str();
        let chars = CharIndex::new(text);
        let runs = element.resolved_runs(scale);
        let paras = element.paragraphs();
        let base = &runs[0];
        let lh0 = paras[0].line_height;
        let mut buffer = Buffer::new(&mut self.fs, Metrics::new(base.size, base.size * lh0));
        buffer.set_wrap(if wrap { Wrap::WordOrGlyph } else { Wrap::None });
        buffer.set_size(Some(element.width), None);
        // Spans: runs cut at paragraph boundaries so each carries its paragraph's line height.
        let mut spans: Vec<(&str, Attrs)> = Vec::new();
        for (ri, run) in runs.iter().enumerate() {
            for p in &paras {
                let s = run.start.max(p.start);
                // Include the line feed that ends the paragraph in the run that holds it.
                let e = run.end.min(p.end + 1).min(text.len());
                if s >= e {
                    continue;
                }
                let attrs = Attrs::new()
                    .family(Family::Name(FAMILY))
                    .weight(Weight(self.weights[run.font as usize]))
                    .style(if run.italic { Style::Italic } else { Style::Normal })
                    .metrics(Metrics::new(run.size, run.size * p.line_height))
                    .letter_spacing(run.letter_spacing / run.size)
                    .metadata(ri);
                spans.push((&text[s..e], attrs));
            }
        }
        let defaults = Attrs::new().family(Family::Name(FAMILY));
        buffer.set_rich_text(spans, &defaults, Shaping::Advanced, None);
        for (i, line) in buffer.lines.iter_mut().enumerate() {
            let align = match paras.get(i).map_or(Align::Left, |p| p.align) {
                Align::Left => CAlign::Left,
                Align::Center => CAlign::Center,
                Align::Right => CAlign::Right,
                Align::Justify => CAlign::Justified,
            };
            line.set_align(Some(align));
        }
        buffer.shape_until_scroll(&mut self.fs, false);
        let mut laid = Laid { scale: 1.0, ..Laid::default() };
        let mut height = 0.0f32;
        for lr in buffer.layout_runs() {
            let pstart = paras.get(lr.line_i).map_or(0, |p| p.start);
            let first_glyph = laid.glyphs.len() as u32;
            let (mut start, mut end) = (usize::MAX, 0usize);
            let mut min_x = f32::MAX;
            for g in lr.glyphs {
                start = start.min(g.start);
                end = end.max(g.end);
                min_x = min_x.min(g.x);
                let ri = g.metadata;
                laid.glyphs.push(Glyph {
                    id: u32::from(g.glyph_id),
                    x: g.x + g.font_size * g.x_offset,
                    y: lr.line_y - g.font_size * g.y_offset,
                    run: ri as u32,
                    cluster: chars.at(pstart + g.start),
                    font: runs[ri].font,
                    size: g.font_size,
                });
            }
            if lr.glyphs.is_empty() {
                start = 0;
            }
            laid.lines.push(Line {
                start: chars.at(pstart + start),
                end: chars.at(pstart + end),
                x: if min_x == f32::MAX { 0.0 } else { min_x },
                baseline: lr.line_y,
                width: lr.line_w,
                height: lr.line_height,
                first_glyph,
                glyph_count: laid.glyphs.len() as u32 - first_glyph,
            });
            height = height.max(lr.line_top + lr.line_height);
        }
        laid.height = height;
        laid
    }
}
