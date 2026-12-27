// SPDX-License-Identifier: AGPL-3.0-or-later
// Candidate 1: parley (linebender). One `Layout` per paragraph, because parley aligns a whole
// layout and v6 sets alignment per paragraph. Units are micrometres; quantisation is off.
//
// Included by `lib.rs` once per parley source (`parley_impl`, `parley_raw_impl`, `parley_shy_impl`,
// `parley_827_impl`): the including
// module brings `parley` (the crate), `NAME`, `WRAPPER_HYPHEN` and `after_break` (aligns after
// breaking for a parley older than 0.14, a no-op otherwise) into scope.

use crate::{Align, CharIndex, Element, Engine, FAMILY, Glyph, Laid, Line};
use parley::fontique::{Blob, Collection, CollectionOptions, SourceCache};
use parley::{
    Alignment, AlignmentOptions, FontContext, FontFamily, FontStyle, FontWeight, LayoutContext,
    LineHeight, OverflowWrap, PositionedLayoutItem, StyleProperty,
};
use std::sync::Arc;

pub struct ParleyEngine {
    fcx: FontContext,
    lcx: LayoutContext<u32>,
    weights: Vec<f32>,
    hyphens: std::collections::HashMap<(u32, u32), (u32, f32)>,
}

impl ParleyEngine {
    pub fn new() -> Self {
        let fcx = FontContext {
            collection: Collection::new(CollectionOptions { shared: false, system_fonts: false }),
            source_cache: SourceCache::default(),
        };
        Self { fcx, lcx: LayoutContext::new(), weights: Vec::new(), hyphens: Default::default() }
    }
}

impl ParleyEngine {
    /// Glyph and advance of U+2010 HYPHEN in a face at a size, shaped by parley itself.
    fn hyphen(&mut self, font: u32, size: f32) -> (u32, f32) {
        let key = (font, size.to_bits());
        if let Some(v) = self.hyphens.get(&key) {
            return *v;
        }
        let text = "\u{2010}";
        let mut b = self.lcx.ranged_builder(&mut self.fcx, text, 1.0, false);
        b.push_default(StyleProperty::FontFamily(FontFamily::named(FAMILY)));
        b.push_default(StyleProperty::FontSize(size));
        b.push_default(StyleProperty::FontWeight(FontWeight::new(self.weights[font as usize])));
        let mut layout = b.build(text);
        layout.break_all_lines(None);
        let mut v = (0, 0.0);
        if let Some(line) = layout.lines().next() {
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(gr) = item {
                    if let Some(g) = gr.glyphs().next() {
                        v = (g.id, g.advance);
                    }
                }
            }
        }
        self.hyphens.insert(key, v);
        v
    }
}

impl Default for ParleyEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine for ParleyEngine {
    fn name(&self) -> &'static str {
        NAME
    }
    fn add_font(&mut self, bytes: Vec<u8>) -> u32 {
        let added = self.fcx.collection.register_fonts(Blob::new(Arc::new(bytes)), None);
        let weight = added
            .first()
            .and_then(|(_, fonts)| fonts.first())
            .map_or(400.0, |f| f.weight().value());
        self.weights.push(weight);
        (self.weights.len() - 1) as u32
    }

    fn lay_out_scaled(&mut self, element: &Element, scale: f32, wrap: bool) -> Laid {
        let text = element.text.as_str();
        let chars = CharIndex::new(text);
        let runs = element.resolved_runs(scale);
        let mut laid = Laid { scale: 1.0, ..Laid::default() };
        let mut top = 0.0f32;
        for para in element.paragraphs() {
            let ptext = &text[para.start..para.end];
            let first = runs
                .iter()
                .position(|r| r.start <= para.start && para.start < r.end.max(r.start + 1))
                .unwrap_or(runs.len() - 1);
            let mut b = self.lcx.ranged_builder(&mut self.fcx, ptext, 1.0, false);
            b.push_default(StyleProperty::FontFamily(FontFamily::named(FAMILY)));
            b.push_default(StyleProperty::FontSize(runs[first].size));
            b.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(para.line_height)));
            b.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere));
            b.push_default(StyleProperty::Brush(first as u32));
            for (ri, run) in runs.iter().enumerate() {
                let s = run.start.max(para.start);
                let e = run.end.min(para.end);
                if s >= e {
                    continue;
                }
                let range = (s - para.start)..(e - para.start);
                b.push(StyleProperty::Brush(ri as u32), range.clone());
                b.push(StyleProperty::FontSize(run.size), range.clone());
                b.push(
                    StyleProperty::FontWeight(FontWeight::new(self.weights[run.font as usize])),
                    range.clone(),
                );
                if run.italic {
                    b.push(StyleProperty::FontStyle(FontStyle::Italic), range.clone());
                }
                if run.letter_spacing != 0.0 {
                    b.push(StyleProperty::LetterSpacing(run.letter_spacing), range.clone());
                }
            }
            let mut layout = b.build(ptext);
            let alignment = match para.align {
                Align::Left => Alignment::Left,
                Align::Center => Alignment::Center,
                Align::Right => Alignment::Right,
                Align::Justify => Alignment::Justify,
            };
            layout.set_alignment(alignment, AlignmentOptions::default());
            layout.break_all_lines(if wrap { Some(element.width) } else { None });
            if !wrap {
                // Unwrapped text aligns in the box, not in its own widest line.
                layout.break_all_lines(None);
            }
            after_break(&mut layout, alignment);
            for line in layout.lines() {
                let m = line.metrics();
                let range = line.text_range();
                let first_glyph = laid.glyphs.len() as u32;
                // A shaping run can hold several styles, so several glyph runs share it: walk its
                // clusters once per line and hand each glyph run the next ones.
                let mut taken: Vec<(usize, usize)> = Vec::new();
                for item in line.items() {
                    let PositionedLayoutItem::GlyphRun(gr) = item else { continue };
                    let ri = gr.style().brush;
                    let run = &runs[ri as usize];
                    let skip = match taken.iter_mut().find(|(run, _)| *run == gr.run().index()) {
                        Some((_, n)) => *n,
                        None => {
                            taken.push((gr.run().index(), 0));
                            0
                        }
                    };
                    let clusters: Vec<usize> = gr
                        .run()
                        .visual_clusters()
                        .filter(|c| c.text_range().start >= range.start && c.text_range().end <= range.end)
                        .flat_map(|c| {
                            let n = c.glyphs().count();
                            std::iter::repeat_n(c.text_range().start, n)
                        })
                        .skip(skip)
                        .collect();
                    let count = gr.glyphs().count();
                    if let Some((_, n)) = taken.iter_mut().find(|(run, _)| *run == gr.run().index()) {
                        *n += count;
                    }
                    for (gi, g) in gr.positioned_glyphs().enumerate() {
                        let at = clusters.get(gi).copied().unwrap_or(range.start);
                        laid.glyphs.push(Glyph {
                            id: g.id,
                            x: g.x,
                            y: top + g.y,
                            run: ri,
                            cluster: chars.at(para.start + at),
                            font: run.font,
                            size: run.size,
                        });
                    }
                }
                let offset = if wrap {
                    m.offset
                } else {
                    // Without wrapping parley aligns to the widest line; align to the box instead.
                    let w = m.advance - m.hanging_advance;
                    match para.align {
                        Align::Center => (element.width - w) / 2.0,
                        Align::Right => element.width - w,
                        _ => 0.0,
                    }
                };
                if !wrap && offset != m.offset {
                    let shift = offset - m.offset;
                    for g in &mut laid.glyphs[first_glyph as usize..] {
                        g.x += shift;
                    }
                }
                // Parley breaks after a soft hyphen but draws no hyphen; CSS (hyphens: manual)
                // shows one. Add it here. Spike workaround with known defects, not a fix: the
                // breaker did not count the hyphen's width, so a line can overrun the box by one
                // hyphen (right-aligned lines always do); centred and right-aligned lines are not
                // re-aligned; on a justified line the hyphen sits at the line's natural end, not
                // at the box edge; and a face without U+2010 gets glyph 0. The real fix belongs
                // in parley's line breaker, which must measure the hyphen when it breaks.
                let mut width = m.advance - m.hanging_advance;
                // (parley before 0.14 can report 0..1 for an empty paragraph.)
                let line_text = &ptext[range.start.min(ptext.len())..range.end.min(ptext.len())];
                if WRAPPER_HYPHEN && wrap && line_text.trim_end_matches(' ').ends_with('\u{00AD}') {
                    if let Some(last) = laid.glyphs[first_glyph as usize..].last().copied() {
                        let run = &runs[last.run as usize];
                        let (id, adv) = self.hyphen(run.font, run.size);
                        // Its cluster is the soft hyphen, so drawing and PDF text map it there.
                        let shy = range.start + line_text.trim_end_matches(' ').len() - 2;
                        let cluster = chars.at(para.start + shy);
                        laid.glyphs.push(Glyph { id, x: offset + width, cluster, ..last });
                        width += adv;
                    }
                }
                laid.lines.push(Line {
                    start: chars.at(para.start + range.start),
                    end: chars.at(para.start + range.end),
                    x: offset,
                    baseline: top + m.baseline,
                    width,
                    height: m.line_height,
                    first_glyph,
                    glyph_count: laid.glyphs.len() as u32 - first_glyph,
                });
            }
            top += layout.height();
        }
        laid.height = top;
        laid
    }
}
