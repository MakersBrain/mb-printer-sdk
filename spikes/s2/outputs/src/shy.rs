// SPDX-License-Identifier: AGPL-3.0-or-later
//! `s2-outputs shy [engine...]`: the soft-hyphen check (record follow-up 1).
//!
//! Lays out every frame with a soft hyphen (the stress set's `soft-hyphens` frame and
//! `data/frames-shy.json`) at box widths of 28 to 42 mm in steps of 0.5 mm, in all four
//! alignments, with word wrap, in three font sets: DejaVu Sans (has U+2010), DejaVu without
//! U+2010 in its cmap, and DejaVu without U+2010 and U+002D (`fonts/subset-nohyphen.sh`). For
//! every line that ends at a soft hyphen (a break taken there, not a paragraph's last line) it
//! checks: the line's last glyph is the hyphen (U+2010, else U+002D, else nothing; never glyph 0),
//! in the soft hyphen's style, with the soft hyphen as its cluster; its ink ends inside the box;
//! the line is aligned with the hyphen included (left at 0, right and justified at the box edge,
//! centred with equal gaps); the hyphen follows its word. Every other soft hyphen must draw
//! nothing and take no width; a break at a space after a soft hyphen draws no hyphen. Unwrapped,
//! a frame must lay out alike with and without its soft hyphens, and a paragraph that fits on one
//! line must lay out exactly as with parley 0.14.0. The record's own grid (the `soft-hyphens`
//! frame at 28 to 42 mm in 1 mm steps) is counted first, to tie the numbers to the record.
//!
//! Positions are pen positions; a glyph's extent is its `hmtx` advance (its advance box). A line's
//! end for alignment adds its run's letter spacing, as the engine does; its ink end does not.

use rustybuzz::ttf_parser::{self, GlyphId};
use s2_textlayout::{Align, CharIndex, Element, Engine, Laid, Overflow, new_engine};

const SHY: char = '\u{00AD}';
/// Micrometres: positions are f32 micrometres in boxes of tens of millimetres.
const TOL: f32 = 0.5;

struct Nop;
impl ttf_parser::OutlineBuilder for Nop {
    fn move_to(&mut self, _: f32, _: f32) {}
    fn line_to(&mut self, _: f32, _: f32) {}
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
    fn close(&mut self) {}
}

struct FaceInfo {
    upem: f32,
    advance: Vec<f32>,
    outline: Vec<bool>,
    /// Right edge of the glyph's outline (bounding box x max), font units.
    x_max: Vec<f32>,
    u2010: Option<u32>,
    u002d: Option<u32>,
}

impl FaceInfo {
    fn new(data: &[u8]) -> Self {
        let f = ttf_parser::Face::parse(data, 0).expect("face");
        let n = f.number_of_glyphs();
        let advance = (0..n).map(|g| f32::from(f.glyph_hor_advance(GlyphId(g)).unwrap_or(0))).collect();
        let outline = (0..n).map(|g| f.outline_glyph(GlyphId(g), &mut Nop).is_some()).collect();
        let x_max = (0..n).map(|g| f.glyph_bounding_box(GlyphId(g)).map_or(0.0, |b| f32::from(b.x_max))).collect();
        let cmap = |c| f.glyph_index(c).map(|g| u32::from(g.0));
        Self { upem: f32::from(f.units_per_em()), advance, outline, x_max, u2010: cmap('\u{2010}'), u002d: cmap('-') }
    }
    fn advance(&self, id: u32, size: f32) -> f32 {
        self.advance.get(id as usize).copied().unwrap_or(0.0) * size / self.upem
    }
    fn x_max(&self, id: u32, size: f32) -> f32 {
        self.x_max.get(id as usize).copied().unwrap_or(0.0) * size / self.upem
    }
    fn drawn(&self, id: u32) -> bool {
        self.outline.get(id as usize).copied().unwrap_or(true)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Expect {
    U2010,
    U002d,
    Nothing,
}

struct FontSet {
    name: &'static str,
    data: Vec<Vec<u8>>,
    info: Vec<FaceInfo>,
    expect: Expect,
}

impl FontSet {
    fn new(name: &'static str, data: Vec<Vec<u8>>, expect: Expect) -> Self {
        let info = data.iter().map(|d| FaceInfo::new(d)).collect();
        Self { name, data, info, expect }
    }
    fn hyphen(&self, font: u32) -> Option<u32> {
        let f = &self.info[font as usize];
        match self.expect {
            Expect::U2010 => f.u2010,
            Expect::U002d => f.u002d,
            Expect::Nothing => None,
        }
    }
    fn engine(&self, name: &str) -> Box<dyn Engine> {
        let mut e = new_engine(name).unwrap_or_else(|| panic!("unknown engine {name}"));
        for d in &self.data {
            e.add_font(d.clone());
        }
        e
    }
}

#[derive(Default)]
struct Check {
    total: usize,
    pass: usize,
    /// Largest |deviation| over every case, passing or not.
    worst: f32,
    examples: Vec<String>,
}

/// Checks in print order.
const CHECKS: &[&str] = &[
    "lines ending at a soft hyphen",
    "  (info) of which the break splits an f-ligature",
    "  last glyph is the expected hyphen",
    "  hyphen in the soft hyphen's style",
    "  hyphen's cluster is the soft hyphen",
    "  advance box inside the box",
    "  hyphen's outline inside the box",
    "  reported line width inside the box",
    "  left: starts at 0",
    "  right: ends at the box edge",
    "  centre: equal gaps",
    "  justify (line with a space): ends at the box edge",
    "  (info) justify, line without a space: ends short",
    "  hyphen follows its word (within 0.1 em)",
    "break at a space after a soft hyphen: no hyphen",
    "other soft hyphens: draw nothing",
    "other soft hyphens: take no width",
    "  (info) other soft hyphens inside a shaped cluster",
    "other lines: advance box inside the box",
    "no glyph 0 on any line",
    "unwrapped, same glyphs with and without soft hyphens",
    "one-line paragraphs identical to parley 0.14.0 (raw)",
];

#[derive(Default)]
struct Report {
    checks: Vec<Check>,
    layouts: usize,
}

impl Report {
    fn new() -> Self {
        Self { checks: CHECKS.iter().map(|_| Check::default()).collect(), layouts: 0 }
    }
    fn add(&mut self, name: &str, ok: bool, dev: f32, example: impl FnOnce() -> String) {
        let i = CHECKS.iter().position(|c| *c == name).unwrap_or_else(|| panic!("check {name}"));
        let c = &mut self.checks[i];
        c.total += 1;
        if dev.is_finite() {
            c.worst = c.worst.max(dev.abs());
        }
        if ok {
            c.pass += 1;
        } else if c.examples.len() < examples_cap() && !name.contains("(info)") {
            c.examples.push(example());
        }
    }
    fn count(&mut self, name: &str) {
        self.add(name, true, 0.0, String::new);
    }
    fn print(&self, title: &str) {
        println!("\n## {title} ({} layouts)", self.layouts);
        for (name, c) in CHECKS.iter().zip(&self.checks) {
            if c.total == 0 {
                println!("{name:<56} -");
                continue;
            }
            let fail = c.total - c.pass;
            let worst = if c.worst > 0.0 { format!(" (worst {:.3})", c.worst) } else { String::new() };
            if name.starts_with("lines ending") {
                println!("{name:<56} {}", c.total);
            } else if name.contains("(info)") {
                println!("{name:<56} {} of {}{worst}", c.pass, c.total);
            } else if fail == 0 {
                println!("{name:<56} {} of {} pass{worst}", c.pass, c.total);
            } else {
                println!("{name:<56} {} of {} FAIL{worst}", fail, c.total);
            }
            for e in &c.examples {
                println!("      e.g. {e}");
            }
        }
    }
}

/// Failing cases listed per check: 4, or `S2_SHY_EXAMPLES`.
fn examples_cap() -> usize {
    static CAP: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *CAP.get_or_init(|| std::env::var("S2_SHY_EXAMPLES").ok().and_then(|v| v.parse().ok()).unwrap_or(4))
}

fn with(el: &Element, width: f32, align: Align) -> Element {
    let mut el = el.clone();
    el.width = width;
    el.overflow = Overflow::WordWrap;
    el.defaults.align = Some(align);
    for p in &mut el.paragraphs {
        p.align = None;
    }
    el
}

fn strip_shy(el: &Element) -> Element {
    let mut el = el.clone();
    el.text = el.text.replace(SHY, "");
    for r in &mut el.runs {
        r.text = r.text.replace(SHY, "");
    }
    el
}

fn align_name(a: Align) -> &'static str {
    match a {
        Align::Left => "left",
        Align::Right => "right",
        Align::Center => "centre",
        Align::Justify => "justify",
    }
}

struct Frame<'a> {
    name: &'a str,
}

/// Checks one wrapped layout.
fn analyse(rep: &mut Report, fs: &FontSet, f: &Frame, el: &Element, laid: &Laid, align: Align) {
    rep.layouts += 1;
    let chars: Vec<char> = el.text.chars().collect();
    let runs = el.resolved_runs(1.0);
    let ci = CharIndex::new(&el.text);
    let run_of_char: Vec<usize> = el
        .text
        .char_indices()
        .map(|(b, _)| runs.iter().position(|r| r.start <= b && b < r.end).unwrap_or(runs.len() - 1))
        .collect();
    let para_ends: Vec<u32> = el.paragraphs().iter().map(|p| ci.at(p.end)).collect();
    let w = el.width;
    let ctx = |line: &str| {
        format!("{} {:.1} mm {}: \"{}\"", f.name, w / 1000.0, align_name(align), line.replace(SHY, "~"))
    };
    for line in &laid.lines {
        let gl = &laid.glyphs[line.first_glyph as usize..(line.first_glyph + line.glyph_count) as usize];
        let (s, e) = (line.start as usize, line.end as usize);
        let text: String = chars[s..e].iter().collect();
        let last_in_para = para_ends.contains(&line.end);
        let face = |g: &s2_textlayout::Glyph| &fs.info[g.font as usize];
        let spacing = |g: &s2_textlayout::Glyph| runs[g.run as usize].letter_spacing;
        let notdef = gl.iter().any(|g| g.id == 0);
        rep.add("no glyph 0 on any line", !notdef, 0.0, || ctx(&text));
        let visible: Vec<&s2_textlayout::Glyph> = gl.iter().filter(|g| face(g).drawn(g.id)).collect();
        // Right edges of the last drawn glyph: its advance box, its outline, and for alignment its
        // advance box plus its run's letter spacing, except for a glyph inserted at a soft hyphen
        // (the hyphen, or the wrapper's glyph 0), which parley 0.14.0's wrapper and #999 both set
        // without spacing after it.
        let soft_end = !last_in_para && e > s && chars[e - 1] == SHY;
        let adv_end = visible.last().map(|g| g.x + face(g).advance(g.id, g.size));
        let ink_end = visible.last().map(|g| g.x + face(g).x_max(g.id, g.size));
        let box_end = visible.last().map(|g| {
            let inserted = soft_end && g.cluster as usize == e - 1;
            g.x + face(g).advance(g.id, g.size) + if inserted { 0.0 } else { spacing(g) }
        });
        let mut at_end = None;
        if soft_end {
            let shy = e - 1;
            at_end = Some(shy);
            rep.count("lines ending at a soft hyphen");
            let next = chars.get(e).copied().unwrap_or(' ');
            rep.add("  (info) of which the break splits an f-ligature", s < shy && chars[shy - 1] == 'f' && "fil".contains(next), 0.0, String::new);
            let shy_run = run_of_char[shy];
            let expected = fs.hyphen(runs[shy_run].font);
            let last = gl.last().copied();
            match expected {
                Some(id) => {
                    let ok = last.is_some_and(|g| g.id == id);
                    rep.add("  last glyph is the expected hyphen", ok, 0.0, || {
                        format!("{} (last glyph {:?}, want {id})", ctx(&text), last.map(|g| g.id))
                    });
                    if let Some(h) = last.filter(|_| ok) {
                        rep.add("  hyphen in the soft hyphen's style", h.run as usize == shy_run, 0.0, || {
                            format!("{} (run {}, soft hyphen's {shy_run})", ctx(&text), h.run)
                        });
                        rep.add("  hyphen's cluster is the soft hyphen", h.cluster as usize == shy, 0.0, || {
                            format!("{} (cluster {}, soft hyphen at {shy})", ctx(&text), h.cluster)
                        });
                        // The hyphen sits after the last drawn glyph before it, give or take kerning.
                        if let Some(p) = gl[..gl.len() - 1].iter().rev().find(|g| face(g).drawn(g.id)) {
                            let gap = h.x - (p.x + face(p).advance(p.id, p.size) + spacing(p));
                            rep.add("  hyphen follows its word (within 0.1 em)", gap.abs() <= 0.1 * h.size, gap, || {
                                format!("{} (gap {gap:.0} um)", ctx(&text))
                            });
                        }
                    }
                }
                None => {
                    // No hyphen in the face: nothing drawn for the soft hyphen, no glyph 0.
                    let drawn = gl.iter().any(|g| g.cluster as usize == shy && face(g).drawn(g.id) || g.id == 0);
                    rep.add("  last glyph is the expected hyphen", !drawn, 0.0, || {
                        format!("{} (a glyph drawn for the soft hyphen)", ctx(&text))
                    });
                }
            }
            if let (Some(adv), Some(ink), Some(end)) = (adv_end, ink_end, box_end) {
                rep.add("  advance box inside the box", adv <= w + TOL, (adv - w).max(0.0), || {
                    format!("{} (advance ends {:.0} um past the box)", ctx(&text), adv - w)
                });
                // The outline of a glyph inserted at the soft hyphen (a letter's own overhang is
                // not the hyphen's business).
                if visible.last().is_some_and(|g| g.cluster as usize == shy) {
                    rep.add("  hyphen's outline inside the box", ink <= w + TOL, (ink - w).max(0.0), || {
                        format!("{} (outline ends {:.0} um past the box)", ctx(&text), ink - w)
                    });
                }
                let reported = line.x + line.width;
                rep.add("  reported line width inside the box", reported <= w + TOL, (reported - w).max(0.0), || {
                    format!("{} (x + width {:.0} um past the box)", ctx(&text), reported - w)
                });
                let first = gl.first().map_or(0.0, |g| g.x);
                // Justification stretches spaces only: a line without one stays at the start.
                let spaced = text.trim_end_matches([' ', SHY]).contains([' ', '\u{00A0}']);
                let (name, dev) = match align {
                    Align::Left => ("  left: starts at 0", first),
                    Align::Right => ("  right: ends at the box edge", end - w),
                    Align::Center => ("  centre: equal gaps", (first - (w - end)) / 2.0),
                    Align::Justify if spaced => ("  justify (line with a space): ends at the box edge", end - w),
                    Align::Justify => ("  (info) justify, line without a space: ends short", first),
                };
                rep.add(name, dev.abs() <= TOL, dev, || format!("{} (off by {dev:.0} um)", ctx(&text)));
            }
        } else if !last_in_para && e > s && chars[e - 1] == ' ' && text.trim_end_matches(' ').ends_with(SHY) {
            let shy = s + text.trim_end_matches(' ').chars().count() - 1;
            at_end = Some(shy);
            let drawn = gl.iter().any(|g| g.cluster as usize == shy && face(g).drawn(g.id));
            rep.add("break at a space after a soft hyphen: no hyphen", !drawn, 0.0, || ctx(&text));
        } else if let Some(adv) = adv_end {
            rep.add("other lines: advance box inside the box", adv <= w + TOL, (adv - w).max(0.0), || {
                format!("{} (advance ends {:.0} um past the box)", ctx(&text), adv - w)
            });
        }
        // Every other soft hyphen on the line: no ink, no advance.
        for i in s..e {
            if chars[i] != SHY || at_end == Some(i) {
                continue;
            }
            let own: Vec<usize> = (0..gl.len()).filter(|&k| gl[k].cluster as usize == i).collect();
            rep.add("  (info) other soft hyphens inside a shaped cluster", own.is_empty(), 0.0, String::new);
            for &k in &own {
                let g = gl[k];
                rep.add("other soft hyphens: draw nothing", !face(&g).drawn(g.id), 0.0, || {
                    format!("{} (glyph {} at {i})", ctx(&text), g.id)
                });
                if let Some(n) = gl.get(k + 1) {
                    let adv = n.x - g.x;
                    rep.add("other soft hyphens: take no width", adv.abs() <= TOL, adv, || {
                        format!("{} (advance {adv:.0} um at {i})", ctx(&text))
                    });
                }
            }
        }
    }
}

/// Drawn glyphs as (id, x, y) after removing the soft hyphens' own glyphs.
fn drawn_glyphs(fs: &FontSet, laid: &Laid) -> Vec<(u32, f32, f32)> {
    laid.glyphs.iter().filter(|g| fs.info[g.font as usize].drawn(g.id)).map(|g| (g.id, g.x, g.y)).collect()
}

fn same_laid(a: &Laid, b: &Laid) -> Result<(), String> {
    if a.lines.len() != b.lines.len() || a.glyphs.len() != b.glyphs.len() {
        return Err(format!("{} vs {} lines, {} vs {} glyphs", a.lines.len(), b.lines.len(), a.glyphs.len(), b.glyphs.len()));
    }
    for (x, y) in a.lines.iter().zip(&b.lines) {
        if (x.start, x.end, x.first_glyph, x.glyph_count) != (y.start, y.end, y.first_glyph, y.glyph_count)
            || (x.x - y.x).abs() > 1e-3
            || (x.width - y.width).abs() > 1e-3
            || (x.baseline - y.baseline).abs() > 1e-3
            || (x.height - y.height).abs() > 1e-3
        {
            return Err(format!("line {:?} vs {:?}", (x.start, x.end, x.x, x.width), (y.start, y.end, y.x, y.width)));
        }
    }
    for (x, y) in a.glyphs.iter().zip(&b.glyphs) {
        if (x.id, x.cluster, x.run, x.font) != (y.id, y.cluster, y.run, y.font) || (x.x - y.x).abs() > 1e-3 || (x.y - y.y).abs() > 1e-3 {
            return Err(format!("glyph {:?} vs {:?}", (x.id, x.x, x.cluster), (y.id, y.x, y.cluster)));
        }
    }
    Ok(())
}

fn load_frames(path: &str) -> Vec<(String, Element)> {
    let raw = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let values: Vec<serde_json::Value> = serde_json::from_slice(&raw).expect("json");
    let elements: Vec<Element> = serde_json::from_slice(&raw).expect("frames");
    values
        .iter()
        .zip(elements)
        .filter(|(_, el)| el.text.contains(SHY))
        .map(|(v, el)| (v.get("name").and_then(|n| n.as_str()).unwrap_or("?").to_string(), el))
        .collect()
}

/// `widths`: (first, last, step) in micrometres for the main grid.
pub fn run(engines: &[String], data: &str, fonts: &[&[u8]], widths: (f32, f32, f32)) {
    let mut frames = load_frames(&format!("{data}/frames-stress.json"));
    let record: Vec<(String, Element)> = frames.iter().filter(|(n, _)| n == "soft-hyphens").cloned().collect();
    frames.extend(load_frames(&format!("{data}/frames-shy.json")));
    let generated = concat!(env!("CARGO_MANIFEST_DIR"), "/../fonts/gen");
    let mut sets = vec![FontSet::new("DejaVu Sans", fonts.iter().map(|f| f.to_vec()).collect(), Expect::U2010)];
    for (name, suffix, expect) in [
        ("DejaVu Sans without U+2010", "no2010", Expect::U002d),
        ("DejaVu Sans without U+2010 and U+002D", "nohyphen", Expect::Nothing),
    ] {
        let read = |w: u32| std::fs::read(format!("{generated}/dejavu-sans-{w}-{suffix}.ttf"));
        match (read(400), read(700)) {
            (Ok(a), Ok(b)) => sets.push(FontSet::new(name, vec![a, b], expect)),
            _ => println!("(skipping {name}: run fonts/subset-nohyphen.sh first)"),
        }
    }
    let aligns = [Align::Left, Align::Right, Align::Center, Align::Justify];
    let shy_count: usize = frames.iter().map(|(_, el)| el.text.chars().filter(|&c| c == SHY).count()).sum();
    let (w0, w1, dw) = widths;
    let steps = ((w1 - w0) / dw).round() as usize;
    println!(
        "# Soft-hyphen check: {} frames ({} soft hyphens), box widths {} to {} mm by {} mm, 4 alignments, {} font sets; tolerance {TOL} um",
        frames.len(),
        shy_count,
        w0 / 1000.0,
        w1 / 1000.0,
        dw / 1000.0,
        sets.len()
    );

    for name in engines {
        // The record's grid: the stress frame at 28..42 mm by 1 mm, ink past the box per alignment.
        let mut e = sets[0].engine(name);
        let mut line = String::new();
        for align in aligns {
            let mut rep = Report::new();
            for (fname, el) in &record {
                for mm in 28..=42 {
                    let el = with(el, mm as f32 * 1000.0, align);
                    let laid = e.lay_out(&el);
                    analyse(&mut rep, &sets[0], &Frame { name: fname }, &el, &laid, align);
                }
            }
            let c = |n: &str| &rep.checks[CHECKS.iter().position(|c| *c == n).unwrap()];
            let (a, o) = (c("  advance box inside the box"), c("  hyphen's outline inside the box"));
            line += &format!("\n  {:<8} {} of {} by advance, {} by outline", align_name(align), a.total - a.pass, a.total, o.total - o.pass);
        }
        println!("\n# {name}: the record's grid (soft-hyphens frame, 28..42 mm by 1 mm), lines ending at a soft hyphen that pass the box:{line}");

        for fs in &sets {
            let mut rep = Report::new();
            let mut e = fs.engine(name);
            let mut base = (name != "parley" && name != "parley-raw").then(|| fs.engine("parley-raw"));
            for (fname, el) in &frames {
                let f = Frame { name: fname };
                for step in 0..=steps {
                    let width = w0 + step as f32 * dw;
                    for align in aligns {
                        let el = with(el, width, align);
                        let laid = e.lay_out(&el);
                        analyse(&mut rep, fs, &f, &el, &laid, align);
                    }
                }
                // Unwrapped: the soft hyphens add nothing.
                let mut nowrap = with(el, el.width, Align::Left);
                nowrap.overflow = Overflow::NoWrap;
                let a = drawn_glyphs(fs, &e.lay_out(&nowrap));
                let b = drawn_glyphs(fs, &e.lay_out(&strip_shy(&nowrap)));
                let dev = if a.len() == b.len() {
                    a.iter().zip(&b).map(|(x, y)| if x.0 == y.0 { (x.1 - y.1).abs().max((x.2 - y.2).abs()) } else { f32::INFINITY }).fold(0.0, f32::max)
                } else {
                    f32::INFINITY
                };
                rep.add("unwrapped, same glyphs with and without soft hyphens", dev <= TOL, dev, || {
                    format!("{fname}: {} vs {} drawn glyphs, worst {dev:.1} um", a.len(), b.len())
                });
                // One line per paragraph: exactly as parley 0.14.0 lays it out.
                if let Some(base) = base.as_mut() {
                    for align in aligns {
                        let el = with(el, 2_000_000.0, align);
                        let r = same_laid(&e.lay_out(&el), &base.lay_out(&el));
                        let ok = r.is_ok();
                        rep.add("one-line paragraphs identical to parley 0.14.0 (raw)", ok, 0.0, || {
                            format!("{fname} {}: {}", align_name(align), r.err().unwrap_or_default())
                        });
                    }
                }
            }
            rep.print(&format!("{name}, {}", fs.name));
        }
    }
}
