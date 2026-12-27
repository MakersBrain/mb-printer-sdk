// SPDX-License-Identifier: AGPL-3.0-or-later
//! Native side of spike S2.
//!
//! - `lines <engine> <frames.json>`: line breaks as JSON (`[[start, end], ...]` per frame).
//! - `bench <engine> <frames.json> <runs>`: native layout timings.
//! - `pdf <engine> <frames.json> <out.pdf>`: draws every frame's glyphs at the engine's
//!   positions with krilla (embedded subset, real text).
//! - `thermal <engine> <frames.json> <dpi> <out.png>`: a 1-bit raster from the same positions.
//! - `sdk5 <frames.json> <dpi>`: line breaks as today's SDK (v5 runs layout) makes them at `dpi`.
//! - `shy [--widths first,last,step] [engine...]`: the soft-hyphen check (see `shy.rs`); run
//!   from `spikes/s2`.
//! - `diff <engine a> <engine b> <frames.json>`: per frame, whether lines and glyphs are
//!   identical, the breaks equal but glyphs moved, or the breaks differ.
//!
//! Frames may carry `x`, `y` (micrometres on the page) and `page`; `pageWidth` and `pageHeight`
//! on the first frame size every page.

use s2_textlayout::{Element, Engine, Laid, new_engine, pieces};

mod shy;
use serde_json::Value;
use std::time::Instant;

const FONTS: [&[u8]; 2] = [
    include_bytes!("../../fonts/dejavu-sans-400.ttf"),
    include_bytes!("../../fonts/dejavu-sans-700.ttf"),
];

fn engine(name: &str) -> Box<dyn Engine> {
    let mut e = new_engine(name).unwrap_or_else(|| panic!("unknown engine {name}"));
    for f in FONTS {
        e.add_font(f.to_vec());
    }
    e
}

fn load(path: &str) -> (Vec<Element>, Vec<Value>) {
    let raw = std::fs::read(path).expect("read frames");
    let values: Vec<Value> = serde_json::from_slice(&raw).expect("json");
    let elements = serde_json::from_slice(&raw).expect("frames");
    (elements, values)
}

fn num(v: &Value, k: &str, d: f32) -> f32 {
    v.get(k).and_then(Value::as_f64).map_or(d, |x| x as f32)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("lines") => {
            let mut e = engine(&args[2]);
            let (elements, _) = load(&args[3]);
            let out: Vec<Value> = elements
                .iter()
                .map(|el| {
                    let laid = e.lay_out(el);
                    serde_json::json!({
                        "lines": laid.lines.iter().map(|l| [l.start, l.end]).collect::<Vec<_>>(),
                        "widths": laid.lines.iter().map(|l| l.width).collect::<Vec<_>>(),
                        "height": laid.height,
                        "scale": laid.scale,
                    })
                })
                .collect();
            println!("{}", serde_json::to_string(&out).unwrap());
        }
        Some("bench") => {
            let mut e = engine(&args[2]);
            let (elements, _) = load(&args[3]);
            let n: usize = args[4].parse().unwrap();
            let mut all = Vec::new();
            for _ in 0..n {
                let t = Instant::now();
                for el in &elements {
                    std::hint::black_box(e.lay_out(el));
                }
                all.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            all.sort_by(f64::total_cmp);
            println!(
                "{} {} frames: median {:.3} ms, p95 {:.3} ms, min {:.3} ms",
                e.name(),
                elements.len(),
                all[all.len() / 2],
                all[(all.len() * 95 / 100).min(all.len() - 1)],
                all[0]
            );
        }
        Some("pdf") => pdf(&args[2], &args[3], &args[4]),
        Some("thermal") => thermal(&args[2], &args[3], args[4].parse().unwrap(), &args[5]),
        Some("sdk5") => {
            let (elements, _) = load(&args[2]);
            let dpi: i64 = args[3].parse().unwrap();
            let out: Vec<Value> = elements.iter().map(|el| serde_json::json!(sdk5::lines(el, dpi))).collect();
            println!("{}", serde_json::to_string(&out).unwrap());
        }
        Some("shy") => {
            // Optional `--widths first,last,step` in millimetres (default 28,42,0.5).
            let mut rest = &args[2..];
            let mut widths = (28_000.0, 42_000.0, 500.0);
            if rest.first().is_some_and(|a| a == "--widths") {
                let v: Vec<f32> = rest[1].split(',').map(|x| x.parse::<f32>().unwrap() * 1000.0).collect();
                widths = (v[0], v[1], v[2]);
                rest = &rest[2..];
            }
            let engines: Vec<String> = if rest.is_empty() { vec!["parley".into(), "parley-shy".into()] } else { rest.to_vec() };
            shy::run(&engines, "data", &FONTS, widths);
        }
        Some("diff") => diff(&args[2], &args[3], &args[4]),
        _ => eprintln!("usage: see the module comment"),
    }
}

/// Compares two engines frame by frame: identical (lines and glyphs within 0.001 um), the same
/// breaks with glyphs moved (worst move), or different breaks.
fn diff(a: &str, b: &str, path: &str) {
    let (mut ea, mut eb) = (engine(a), engine(b));
    let (elements, values) = load(path);
    let (mut same, mut moved, mut broke) = (0, 0, 0);
    let mut worst = 0.0f32;
    for (el, v) in elements.iter().zip(&values) {
        let (x, y) = (ea.lay_out(el), eb.lay_out(el));
        let name = v.get("name").and_then(Value::as_str).unwrap_or("?");
        let breaks = |l: &Laid| l.lines.iter().map(|l| (l.start, l.end)).collect::<Vec<_>>();
        if breaks(&x) != breaks(&y) {
            broke += 1;
            println!("  breaks differ: {name}");
            continue;
        }
        let mut dev = 0.0f32;
        let mut ids = x.glyphs.len() == y.glyphs.len();
        for (p, q) in x.glyphs.iter().zip(&y.glyphs) {
            ids &= p.id == q.id && p.cluster == q.cluster;
            dev = dev.max((p.x - q.x).abs()).max((p.y - q.y).abs());
        }
        for (p, q) in x.lines.iter().zip(&y.lines) {
            dev = dev.max((p.x - q.x).abs()).max((p.width - q.width).abs()).max((p.baseline - q.baseline).abs());
        }
        dev = dev.max((x.height - y.height).abs()).max((x.scale - y.scale).abs() * 1000.0);
        if ids && dev <= 1e-3 {
            same += 1;
        } else {
            moved += 1;
            worst = worst.max(dev);
            println!("  moved: {name} (glyph ids and clusters {}, worst {dev:.3} um)", if ids { "equal" } else { "differ" });
        }
    }
    println!("{a} vs {b}, {path}: {} frames, {same} identical, {moved} same breaks but moved (worst {worst:.3} um), {broke} different breaks", elements.len());
}

/// Byte offset of a character index.
fn byte_of(text: &str, ch: u32) -> usize {
    text.char_indices().nth(ch as usize).map_or(text.len(), |(b, _)| b)
}

fn pdf(name: &str, path: &str, out: &str) {
    use krilla::Document;
    use krilla::geom::Point;
    use krilla::page::PageSettings;
    use krilla::text::{Font, GlyphId, KrillaGlyph};
    let mut e = engine(name);
    let (elements, values) = load(path);
    let pt = |um: f32| um / 25_400.0 * 72.0;
    let pw = num(&values[0], "pageWidth", 148_000.0);
    let ph = num(&values[0], "pageHeight", 210_000.0);
    let fonts: Vec<Font> = FONTS.iter().map(|b| Font::new(b.to_vec().into(), 0).unwrap()).collect();
    let raster: Vec<fontdue::Font> =
        FONTS.iter().map(|b| fontdue::Font::from_bytes(*b, fontdue::FontSettings::default()).unwrap()).collect();
    let pages = values.iter().map(|v| num(v, "page", 0.0) as usize).max().unwrap_or(0) + 1;
    let mut doc = Document::new();
    for page_index in 0..pages {
        let mut page = doc.start_page_with(PageSettings::from_wh(pt(pw), pt(ph)).unwrap());
        let mut surface = page.surface();
        for (el, v) in elements.iter().zip(&values) {
            if num(v, "page", 0.0) as usize != page_index {
                continue;
            }
            let (fx, fy) = (num(v, "x", 0.0), num(v, "y", 0.0));
            let laid = e.lay_out(el);
            for (_, _, range) in pieces(&laid) {
                let gs = &laid.glyphs[range];
                let first = gs[0];
                let size = first.size;
                let mut glyphs = Vec::new();
                for (i, g) in gs.iter().enumerate() {
                    let adv = match gs.get(i + 1) {
                        Some(n) => n.x - g.x,
                        None => raster[g.font as usize].metrics_indexed(g.id as u16, size).advance_width,
                    };
                    let start = byte_of(&el.text, g.cluster);
                    let end = gs
                        .get(i + 1)
                        .filter(|n| n.cluster > g.cluster)
                        .map_or_else(|| start + el.text[start..].chars().next().map_or(0, char::len_utf8), |n| byte_of(&el.text, n.cluster));
                    glyphs.push(KrillaGlyph::new(
                        GlyphId::new(g.id),
                        adv / size,
                        0.0,
                        (first.y - g.y) / size,
                        0.0,
                        start..end.max(start),
                        None,
                    ));
                }
                surface.draw_glyphs(
                    Point::from_xy(pt(fx + first.x), pt(fy + first.y)),
                    &glyphs,
                    fonts[first.font as usize].clone(),
                    &el.text,
                    pt(size),
                    false,
                );
            }
        }
        surface.finish();
        page.finish();
    }
    std::fs::write(out, doc.finish().unwrap()).unwrap();
}

fn thermal(name: &str, path: &str, dpi: f32, out: &str) {
    let mut e = engine(name);
    let (elements, values) = load(path);
    let dots = |um: f32| um / 25_400.0 * dpi;
    let pw = num(&values[0], "pageWidth", 148_000.0);
    let ph = num(&values[0], "pageHeight", 210_000.0);
    let page_index = 0usize;
    let (w, h) = (dots(pw).round() as usize, dots(ph).round() as usize);
    let mut ink = vec![false; w * h];
    let raster: Vec<fontdue::Font> =
        FONTS.iter().map(|b| fontdue::Font::from_bytes(*b, fontdue::FontSettings::default()).unwrap()).collect();
    let mut summary = Vec::new();
    for (el, v) in elements.iter().zip(&values) {
        if num(v, "page", 0.0) as usize != page_index {
            continue;
        }
        let (fx, fy) = (num(v, "x", 0.0), num(v, "y", 0.0));
        let laid: Laid = e.lay_out(el);
        summary.push(laid.lines.iter().map(|l| [l.start, l.end]).collect::<Vec<_>>());
        for g in &laid.glyphs {
            let size = dots(g.size);
            let (m, bitmap) = raster[g.font as usize].rasterize_indexed(g.id as u16, size);
            let ox = dots(fx + g.x).round() as i64 + i64::from(m.xmin);
            let oy = dots(fy + g.y).round() as i64 - m.height as i64 - i64::from(m.ymin);
            for yy in 0..m.height {
                for xx in 0..m.width {
                    let (px, py) = (ox + xx as i64, oy + yy as i64);
                    if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h && bitmap[yy * m.width + xx] >= 128 {
                        ink[py as usize * w + px as usize] = true;
                    }
                }
            }
        }
    }
    // 1-bit PNG, black ink on white.
    let stride = w.div_ceil(8);
    let mut packed = vec![0xFFu8; stride * h];
    for y in 0..h {
        for x in 0..w {
            if ink[y * w + x] {
                packed[y * stride + x / 8] &= !(0x80 >> (x % 8));
            }
        }
    }
    let file = std::fs::File::create(out).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Grayscale);
    enc.set_depth(png::BitDepth::One);
    enc.write_header().unwrap().write_image_data(&packed).unwrap();
    println!("{}", serde_json::to_string(&summary).unwrap());
}

/// Today's SDK line breaking (mb-printer-core `render/runs.rs`, v5 runs layout), reduced to
/// what decides the breaks: words split at whitespace, each candidate row shaped whole in
/// integer dots at the printer's dpi, a word wider than the box broken character by character.
mod sdk5 {
    use super::FONTS;
    use s2_textlayout::{CharIndex, Element};

    fn dots(um: f32, dpi: i64) -> i64 {
        let n = um.round() as i128 * dpi as i128;
        ((n + 12_700) / 25_400) as i64
    }

    pub fn lines(el: &Element, dpi: i64) -> Vec<[u32; 2]> {
        let faces: Vec<rustybuzz::Face> = FONTS.iter().map(|b| rustybuzz::Face::from_slice(b, 0).unwrap()).collect();
        let runs = el.resolved_runs(1.0);
        let chars = CharIndex::new(&el.text);
        // Every run's size and spacing in dots, as `styles()` resolves them.
        let size_of = |r: &s2_textlayout::Run| dots(r.size, dpi).max(8);
        let advance = |r: &s2_textlayout::Run, s: &str| -> i64 {
            let face = &faces[r.font as usize];
            let mut b = rustybuzz::UnicodeBuffer::new();
            b.push_str(s);
            let shaped = rustybuzz::shape(face, &[], b);
            let units: i64 = shaped.glyph_positions().iter().map(|p| i64::from(p.x_advance)).sum();
            let upem = i64::from(face.units_per_em());
            (units * size_of(r) + upem / 2) / upem + dots(r.letter_spacing, dpi) * shaped.len() as i64
        };
        let run_at = |byte: usize| runs.iter().position(|r| r.start <= byte && byte < r.end).unwrap_or(0);
        // Width of a byte range, measured per style piece as the SDK measures a row.
        let measure = |a: usize, b: usize| -> i64 {
            let mut w = 0;
            let mut s = a;
            while s < b {
                let r = run_at(s);
                let e = runs[r].end.min(b);
                w += advance(&runs[r], &el.text[s..e]);
                s = e;
            }
            w
        };
        let width = dots(el.width, dpi);
        let wrap = el.wraps();
        let mut out = Vec::new();
        for para in el.paragraphs() {
            if !wrap {
                out.push([chars.at(para.start), chars.at(para.end)]);
                continue;
            }
            let text = &el.text[para.start..para.end];
            // Tokens: (start, end, is_space) in story bytes.
            let mut tokens: Vec<(usize, usize, bool)> = Vec::new();
            for (i, c) in text.char_indices() {
                let space = c.is_whitespace();
                let at = para.start + i;
                match tokens.last_mut() {
                    Some(t) if t.2 == space => t.1 = at + c.len_utf8(),
                    _ => tokens.push((at, at + c.len_utf8(), space)),
                }
            }
            let mut row: Option<(usize, usize)> = None;
            let mut gap: Option<(usize, usize)> = None;
            let mut first = true;
            let push_row = |out: &mut Vec<[u32; 2]>, r: (usize, usize)| out.push([chars.at(r.0), chars.at(r.1)]);
            for (s, e, space) in tokens {
                if space {
                    gap = Some((s, e));
                    continue;
                }
                let g = gap.take();
                if first {
                    first = false;
                    let start = g.map_or(s, |g| g.0);
                    row = Some((start, start));
                }
                if let Some((rs, re)) = row {
                    if re > rs {
                        if measure(rs, e) <= width {
                            row = Some((rs, e));
                            continue;
                        }
                        push_row(&mut out, (rs, re));
                        row = Some((s, s));
                    }
                }
                // break_word
                let (rs, _) = row.unwrap();
                if measure(rs, e) <= width {
                    row = Some((rs, e));
                    continue;
                }
                let mut cur = (rs, rs.max(s));
                for (i, c) in el.text[s..e].char_indices() {
                    let at = s + i;
                    let next = at + c.len_utf8();
                    if cur.1 > cur.0 && measure(cur.0, next) > width {
                        push_row(&mut out, cur);
                        cur = (at, next);
                    } else {
                        cur.1 = next;
                    }
                }
                row = Some(cur);
            }
            push_row(&mut out, row.unwrap_or((para.start, para.start)));
        }
        out
    }
}
