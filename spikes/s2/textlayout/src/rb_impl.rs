// SPDX-License-Identifier: AGPL-3.0-or-later
//! Candidate 3: rustybuzz shaping (as the SDK uses today) plus UAX #14 break opportunities from
//! unicode-linebreak and our own greedy line filler. CSS-like rules: spaces at a wrap hang,
//! a word too long for the line breaks between clusters (`overflow-wrap: anywhere`), a break
//! after a soft hyphen shows a hyphen, line boxes use half-leading.

use crate::{Align, CharIndex, Element, Engine, Glyph, Laid, Line, Run};

#[derive(Default)]
pub struct RbEngine {
    faces: Vec<rustybuzz::Face<'static>>,
}

struct Cluster {
    start: usize,
    end: usize,
    /// Glyph advances plus letter spacing, micrometres.
    adv: f32,
    g0: usize,
    g1: usize,
    space: bool,
    run: usize,
    /// A break is allowed before this cluster.
    break_before: bool,
}

struct Shaped {
    id: u32,
    adv: f32,
    dx: f32,
    dy: f32,
}

const SHY: char = '\u{00AD}';

impl RbEngine {
    fn scale(&self, font: u32, size: f32) -> f32 {
        size / self.faces[font as usize].units_per_em() as f32
    }
    /// Ascent and descent after half-leading, for one run's inline box.
    fn extent(&self, run: &Run, line_height: f32) -> (f32, f32) {
        let face = &self.faces[run.font as usize];
        let k = self.scale(run.font, run.size);
        let ascent = f32::from(face.ascender()) * k;
        let descent = -f32::from(face.descender()) * k;
        let half = (run.size * line_height - (ascent + descent)) / 2.0;
        (ascent + half, descent + half)
    }
    fn hyphen(&self, run: &Run) -> (u32, f32) {
        let face = &self.faces[run.font as usize];
        let ch = if face.glyph_index('\u{2010}').is_some() { '\u{2010}' } else { '-' };
        let id = face.glyph_index(ch).map_or(0, |g| g.0);
        let adv = face.glyph_hor_advance(rustybuzz::ttf_parser::GlyphId(id as u16)).unwrap_or(0);
        (u32::from(id), f32::from(adv) * self.scale(run.font, run.size) + run.letter_spacing)
    }
}

impl Engine for RbEngine {
    fn name(&self) -> &'static str {
        "rb"
    }
    fn add_font(&mut self, bytes: Vec<u8>) -> u32 {
        let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        self.faces.push(rustybuzz::Face::from_slice(bytes, 0).expect("font"));
        (self.faces.len() - 1) as u32
    }

    fn lay_out_scaled(&mut self, element: &Element, scale: f32, wrap: bool) -> Laid {
        let text = element.text.as_str();
        let chars = CharIndex::new(text);
        let runs = element.resolved_runs(scale);
        let max = element.width;
        let mut laid = Laid { scale: 1.0, ..Laid::default() };
        let mut top = 0.0f32;
        for para in element.paragraphs() {
            let ptext = &text[para.start..para.end];
            // Shape each style segment of the paragraph once.
            let mut glyphs: Vec<Shaped> = Vec::new();
            let mut clusters: Vec<Cluster> = Vec::new();
            for (ri, run) in runs.iter().enumerate() {
                let s = run.start.max(para.start);
                let e = run.end.min(para.end);
                if s >= e {
                    continue;
                }
                let face = &self.faces[run.font as usize];
                let k = self.scale(run.font, run.size);
                let mut buffer = rustybuzz::UnicodeBuffer::new();
                buffer.push_str(&text[s..e]);
                buffer.set_direction(rustybuzz::Direction::LeftToRight);
                let out = rustybuzz::shape(face, &[], buffer);
                let infos = out.glyph_infos();
                let pos = out.glyph_positions();
                let mut i = 0;
                while i < infos.len() {
                    let c = infos[i].cluster;
                    let g0 = glyphs.len();
                    let mut adv = 0.0;
                    while i < infos.len() && infos[i].cluster == c {
                        let a = pos[i].x_advance as f32 * k;
                        glyphs.push(Shaped {
                            id: infos[i].glyph_id,
                            adv: a,
                            dx: pos[i].x_offset as f32 * k,
                            dy: pos[i].y_offset as f32 * k,
                        });
                        adv += a;
                        i += 1;
                    }
                    let start = s + c as usize;
                    let end = if i < infos.len() { s + infos[i].cluster as usize } else { e };
                    let soft = text[start..end].starts_with(SHY);
                    clusters.push(Cluster {
                        start,
                        end,
                        // A soft hyphen is invisible and takes no letter spacing.
                        adv: if soft { 0.0 } else { adv + run.letter_spacing },
                        g0,
                        g1: glyphs.len(),
                        space: text[start..end].chars().all(|ch| ch == ' '),
                        run: ri,
                        break_before: false,
                    });
                }
            }
            if wrap {
                let mut it = clusters.iter_mut().peekable();
                for (at, _) in unicode_linebreak::linebreaks(ptext) {
                    let at = para.start + at;
                    while let Some(c) = it.peek() {
                        if c.start < at {
                            it.next();
                        } else {
                            break;
                        }
                    }
                    if let Some(c) = it.peek_mut() {
                        if c.start == at {
                            c.break_before = true;
                        }
                    }
                }
            }
            // Greedy fill: (first cluster, end cluster, ends at a soft hyphen).
            let mut rows: Vec<(usize, usize, bool)> = Vec::new();
            let mut a = 0usize;
            while a < clusters.len() || rows.is_empty() {
                if a >= clusters.len() {
                    rows.push((a, a, false));
                    break;
                }
                let mut x = 0.0f32;
                let mut ink = 0.0f32;
                // Candidate breaks in this row: (end cluster, width without trailing spaces).
                let mut best: Option<(usize, bool)> = None;
                let mut b = a;
                let mut over = false;
                while b < clusters.len() {
                    let c = &clusters[b];
                    if b > a && c.break_before {
                        let soft = text[clusters[b - 1].start..].starts_with(SHY);
                        let w = if soft { ink + self.hyphen(&runs[clusters[b - 1].run]).1 } else { ink };
                        if w <= max + 0.01 {
                            best = Some((b, soft));
                        }
                    }
                    x += c.adv;
                    if !c.space {
                        ink = x;
                    }
                    if wrap && ink > max + 0.01 {
                        over = true;
                        break;
                    }
                    b += 1;
                }
                if !over {
                    rows.push((a, clusters.len(), false));
                    break;
                }
                match best {
                    Some((end, soft)) => {
                        rows.push((a, end, soft));
                        a = end;
                    }
                    None => {
                        // Emergency break between clusters; at least one cluster per line.
                        let end = b.max(a + 1);
                        rows.push((a, end, false));
                        a = end;
                    }
                }
            }
            let last_row = rows.len() - 1;
            for (ri, &(a, b, soft)) in rows.iter().enumerate() {
                // Line box from the runs on the line (the paragraph's first run when empty).
                let mut on_line: Vec<usize> = clusters[a..b].iter().map(|c| c.run).collect();
                if on_line.is_empty() {
                    let r = runs
                        .iter()
                        .position(|r| r.start <= para.start && para.start < r.end.max(r.start + 1))
                        .unwrap_or(runs.len() - 1);
                    on_line.push(r);
                }
                on_line.dedup();
                let (mut asc, mut desc) = (0.0f32, 0.0f32);
                for &r in &on_line {
                    let (ra, rd) = self.extent(&runs[r], para.line_height);
                    asc = asc.max(ra);
                    desc = desc.max(rd);
                }
                let baseline = top + asc;
                let mut width = 0.0f32;
                let mut x = 0.0f32;
                for c in &clusters[a..b] {
                    x += c.adv;
                    if !c.space {
                        width = x;
                    }
                }
                let hy = if soft { Some(self.hyphen(&runs[clusters[b - 1].run])) } else { None };
                if let Some((_, w)) = hy {
                    width += w;
                }
                let free = max - width;
                let spaces = clusters[a..b]
                    .iter()
                    .rev()
                    .skip_while(|c| c.space)
                    .filter(|c| c.space)
                    .count();
                let (offset, extra) = match para.align {
                    Align::Left => (0.0, 0.0),
                    Align::Center => (free / 2.0, 0.0),
                    Align::Right => (free, 0.0),
                    Align::Justify if ri != last_row && spaces > 0 && free > 0.0 => {
                        (0.0, free / spaces as f32)
                    }
                    Align::Justify => (0.0, 0.0),
                };
                let first_glyph = laid.glyphs.len() as u32;
                let mut pen = offset;
                let ink_end = clusters[a..b].iter().rposition(|c| !c.space).map_or(a, |p| a + p + 1);
                for (ci, c) in clusters[a..b].iter().enumerate() {
                    let run = &runs[c.run];
                    let cluster = chars.at(c.start);
                    for g in &glyphs[c.g0..c.g1] {
                        if !text[c.start..].starts_with(SHY) {
                            laid.glyphs.push(Glyph {
                                id: g.id,
                                x: pen + g.dx,
                                y: baseline - g.dy,
                                run: c.run as u32,
                                cluster,
                                font: run.font,
                                size: run.size,
                            });
                        }
                        pen += g.adv;
                    }
                    if !text[c.start..].starts_with(SHY) {
                        pen += run.letter_spacing;
                    }
                    if c.space && a + ci < ink_end {
                        pen += extra;
                    }
                }
                if let Some((id, _)) = hy {
                    let c = &clusters[b - 1];
                    let run = &runs[c.run];
                    laid.glyphs.push(Glyph {
                        id,
                        x: offset + width - self.hyphen(run).1,
                        y: baseline,
                        run: c.run as u32,
                        cluster: chars.at(c.start),
                        font: run.font,
                        size: run.size,
                    });
                }
                let (start, end) = if a < b {
                    (chars.at(clusters[a].start), chars.at(clusters[b - 1].end))
                } else {
                    let p = chars.at(para.start);
                    (p, p)
                };
                laid.lines.push(Line {
                    start,
                    end,
                    x: offset,
                    baseline,
                    width,
                    height: asc + desc,
                    first_glyph,
                    glyph_count: laid.glyphs.len() as u32 - first_glyph,
                });
                top += asc + desc;
            }
        }
        laid.height = top;
        laid
    }
}
