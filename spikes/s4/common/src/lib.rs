// SPDX-License-Identifier: AGPL-3.0-or-later
//! Spike S4: the scene both PDF backends draw, so their output can be compared.
//!
//! This stands in for `mb-studio-render`'s `layout` and `scene` modules (plan 3.2): it breaks
//! text into lines and hands each backend positioned glyphs, so neither backend shapes text.
//! Geometry is in millimetres from the top-left corner of the trim box. Each backend converts
//! to its own coordinates.

use std::ops::Range;

pub use ttf_parser;

pub const PT_PER_MM: f32 = 72.0 / 25.4;
/// A5 portrait, like the leaflet fixture.
pub const TRIM_W: f32 = 148.0;
pub const TRIM_H: f32 = 210.0;
pub const BLEED: f32 = 3.0;

pub const PACKAGE_NAME: &str = "spring-workshop.mbs";
pub const PACKAGE_MIME: &str = "application/vnd.makersbrain.studio+zip";
pub const PACKAGE_DESC: &str = "Makers' Brain Studio package: reopen this PDF in Studio to edit it";
pub const SPOT_NAME: &str = "CutContour";
/// Magenta in CMYK, the usual alternate colour for `CutContour`.
pub const SPOT_ALT_CMYK: [f32; 4] = [0.0, 1.0, 0.0, 0.0];
pub const TITLE: &str = "Spring workshop leaflet";

/// Everything the host hands to the engine, once (plan 3.3 `putResource`).
pub struct Inputs<'a> {
    pub font: &'a [u8],
    pub jpeg: &'a [u8],
    pub png: &'a [u8],
    pub package: &'a [u8],
    pub icc_srgb: &'a [u8],
    /// Optional PDF to place over page 1 (krilla's `pdf` feature); empty when unused.
    pub extra: &'a [u8],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Clone, Copy, Debug)]
pub enum Seg {
    Move(f32, f32),
    Line(f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

#[derive(Clone, Debug)]
pub enum Paint {
    Solid(Rgb),
    /// Axial gradient from (x0, y0) to (x1, y1) in mm, stops as (offset, colour).
    Linear { x0: f32, y0: f32, x1: f32, y1: f32, stops: Vec<(f32, Rgb)> },
}

#[derive(Clone, Copy, Debug)]
pub enum ImageKind {
    Jpeg,
    Png,
}

#[derive(Clone, Debug)]
pub struct Glyph {
    pub id: u16,
    /// Advance in font units, as the layout decided it.
    pub advance: i32,
    /// Bytes of `Line::text` this glyph stands for.
    pub cluster: Range<usize>,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub x: f32,
    pub baseline: f32,
    pub size_pt: f32,
    pub color: Rgb,
    pub text: String,
    pub glyphs: Vec<Glyph>,
}

#[derive(Clone, Debug)]
pub enum Item {
    Fill { path: Vec<Seg>, paint: Paint },
    Stroke { path: Vec<Seg>, color: Rgb, width_pt: f32 },
    Text(Line),
    Image { kind: ImageKind, x: f32, y: f32, w: f32, h: f32 },
    /// A cut line in the `CutContour` separation, 100 % tint, overprinting.
    Cut { path: Vec<Seg>, width_pt: f32 },
}

pub struct Page {
    pub items: Vec<Item>,
}

/// What X5 lets the export do with a font, from OS/2 `fsType`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FontUse {
    /// Embed a subset.
    EmbedSubset,
    /// Embedding allowed but subsetting forbidden (bit 8): embed the whole font.
    EmbedWhole,
    /// Restricted licence (value 2) or bitmap-only (bit 9): draw the glyphs as outlines.
    Outline,
}

pub fn font_use(face: &ttf_parser::Face) -> FontUse {
    use ttf_parser::Permissions;
    match face.permissions() {
        Some(Permissions::Restricted) => FontUse::Outline,
        // Bit 9: only bitmaps may be embedded, so the outline font program may not.
        _ if !face.is_outline_embedding_allowed() => FontUse::Outline,
        _ if !face.is_subsetting_allowed() => FontUse::EmbedWhole,
        _ => FontUse::EmbedSubset,
    }
}

/// Raw OS/2 fsType, for the record.
pub fn fs_type(font: &[u8]) -> Option<u16> {
    let face = ttf_parser::RawFace::parse(font, 0).ok()?;
    let os2 = face.table(ttf_parser::Tag::from_bytes(b"OS/2"))?;
    Some(u16::from_be_bytes([*os2.get(8)?, *os2.get(9)?]))
}

/// One glyph per char from `cmap` and `hmtx`, with pair kerning from `kern` if present.
/// Shaping is S2's question; the backends only need positioned glyphs.
fn glyphs(face: &ttf_parser::Face, text: &str) -> Vec<Glyph> {
    let mut out: Vec<Glyph> = Vec::new();
    for (i, ch) in text.char_indices() {
        let id = face.glyph_index(ch).unwrap_or(ttf_parser::GlyphId(0));
        let advance = face.glyph_hor_advance(id).unwrap_or(0) as i32;
        out.push(Glyph { id: id.0, advance, cluster: i..i + ch.len_utf8() });
    }
    out
}

fn width_mm(face: &ttf_parser::Face, glyphs: &[Glyph], size_pt: f32) -> f32 {
    let units: i32 = glyphs.iter().map(|g| g.advance).sum();
    units as f32 / face.units_per_em() as f32 * size_pt / PT_PER_MM
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Center,
}

/// Greedy word wrap into lines at `size_pt`, starting at `top` (mm).
#[allow(clippy::too_many_arguments)]
fn paragraph(
    face: &ttf_parser::Face,
    text: &str,
    x: f32,
    top: f32,
    width: f32,
    size_pt: f32,
    leading: f32,
    color: Rgb,
    align: Align,
    out: &mut Vec<Item>,
) -> f32 {
    let line_h = size_pt * leading / PT_PER_MM;
    let ascent = face.ascender() as f32 / face.units_per_em() as f32 * size_pt / PT_PER_MM;
    let mut y = top + ascent;
    for hard in text.split('\n') {
        let mut current = String::new();
        let words: Vec<&str> = hard.split(' ').collect();
        let mut i = 0;
        while i <= words.len() {
            let flush = if i == words.len() {
                true
            } else {
                let candidate =
                    if current.is_empty() { words[i].to_string() } else { format!("{current} {}", words[i]) };
                let w = width_mm(face, &glyphs(face, &candidate), size_pt);
                if w > width && !current.is_empty() {
                    true
                } else {
                    current = candidate;
                    i += 1;
                    false
                }
            };
            if flush {
                let g = glyphs(face, &current);
                let w = width_mm(face, &g, size_pt);
                let lx = match align {
                    Align::Left => x,
                    Align::Center => x + (width - w) / 2.0,
                };
                out.push(Item::Text(Line {
                    x: lx,
                    baseline: y,
                    size_pt,
                    color,
                    text: std::mem::take(&mut current),
                    glyphs: g,
                }));
                y += line_h;
                if i == words.len() {
                    break;
                }
            }
        }
    }
    y
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Vec<Seg> {
    vec![Seg::Move(x, y), Seg::Line(x + w, y), Seg::Line(x + w, y + h), Seg::Line(x, y + h), Seg::Close]
}

const KAPPA: f32 = 0.552_284_8;

fn round_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<Seg> {
    let k = r * KAPPA;
    vec![
        Seg::Move(x + r, y),
        Seg::Line(x + w - r, y),
        Seg::Cubic(x + w - r + k, y, x + w, y + r - k, x + w, y + r),
        Seg::Line(x + w, y + h - r),
        Seg::Cubic(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h),
        Seg::Line(x + r, y + h),
        Seg::Cubic(x + r - k, y + h, x, y + h - r + k, x, y + h - r),
        Seg::Line(x, y + r),
        Seg::Cubic(x, y + r - k, x + r - k, y, x + r, y),
        Seg::Close,
    ]
}

fn circle(cx: f32, cy: f32, r: f32) -> Vec<Seg> {
    let k = r * KAPPA;
    vec![
        Seg::Move(cx + r, cy),
        Seg::Cubic(cx + r, cy + k, cx + k, cy + r, cx, cy + r),
        Seg::Cubic(cx - k, cy + r, cx - r, cy + k, cx - r, cy),
        Seg::Cubic(cx - r, cy - k, cx - k, cy - r, cx, cy - r),
        Seg::Cubic(cx + k, cy - r, cx + r, cy - k, cx + r, cy),
        Seg::Close,
    ]
}

const COPPER: Rgb = Rgb(0xB8, 0x73, 0x33);
const SAND: Rgb = Rgb(0xF4, 0xE9, 0xDF);
const INK: Rgb = Rgb(0x1F, 0x1F, 0x1F);
const PAPER: Rgb = Rgb(0xFB, 0xF8, 0xF3);
const TEAL: Rgb = Rgb(0x2E, 0x5E, 0x7E);

/// The two-page test document: a cover with a gradient band, title, photo (JPEG) and a cut line
/// around it, and an inside page with wrapped body text in several sizes, a PNG with alpha and a
/// circular cut line around it.
pub fn scene(font: &[u8]) -> Result<Vec<Page>, String> {
    let face = ttf_parser::Face::parse(font, 0).map_err(|e| format!("font: {e}"))?;
    let bg = |items: &mut Vec<Item>| {
        items.push(Item::Fill {
            path: rect(-BLEED, -BLEED, TRIM_W + 2.0 * BLEED, TRIM_H + 2.0 * BLEED),
            paint: Paint::Solid(PAPER),
        })
    };

    let mut cover = Vec::new();
    bg(&mut cover);
    cover.push(Item::Fill {
        path: rect(-BLEED, -BLEED, TRIM_W + 2.0 * BLEED, 93.0),
        paint: Paint::Linear {
            x0: 0.0,
            y0: -BLEED,
            x1: 0.0,
            y1: 90.0,
            stops: vec![(0.0, COPPER), (0.6, Rgb(0xD9, 0xA0, 0x6E)), (1.0, SAND)],
        },
    });
    paragraph(&face, "Spring workshop", 8.0, 24.0, 132.0, 34.0, 1.2, Rgb(0xFF, 0xFF, 0xFF), Align::Center, &mut cover);
    paragraph(
        &face,
        "Céramique · façonnage à la main",
        8.0,
        42.0,
        132.0,
        13.0,
        1.2,
        Rgb(0xFF, 0xFF, 0xFF),
        Align::Center,
        &mut cover,
    );
    cover.push(Item::Image { kind: ImageKind::Jpeg, x: 19.0, y: 98.0, w: 110.0, h: 73.33 });
    cover.push(Item::Cut { path: round_rect(17.0, 96.0, 114.0, 77.33, 4.0), width_pt: 0.25 });
    // Cut lines over artwork, where knockout and overprint differ clearly: a kiss cut inside the
    // photo and a circle on the gradient band.
    cover.push(Item::Cut { path: round_rect(40.0, 110.0, 68.0, 50.0, 3.0), width_pt: 0.25 });
    cover.push(Item::Cut { path: circle(126.0, 20.0, 10.0), width_pt: 0.25 });
    paragraph(
        &face,
        "Wheel throwing for beginners\nSaturdays in April, 9:00–12:30",
        8.0,
        180.0,
        132.0,
        14.0,
        1.3,
        INK,
        Align::Left,
        &mut cover,
    );

    let mut inside = Vec::new();
    bg(&mut inside);
    let mut y = paragraph(&face, "Four mornings at the wheel", 12.0, 16.0, 124.0, 17.0, 1.3, COPPER, Align::Left, &mut inside);
    y = paragraph(
        &face,
        "Centre, open and pull your first cylinders. Clay, glazes and firing are included. Bring clothes \
         that can get muddy, and an apron if you have one. Each session ends with fifteen minutes of \
         cleaning up together, which is part of the craft. Pieces are bisque fired during the week and \
         glazed on the last morning; collect them two weeks later. Groups are small: eight people at \
         most, so everyone gets time with the teacher. Ages 14 and up; under-18s come with an adult.",
        12.0,
        y,
        124.0,
        10.5,
        1.4,
        INK,
        Align::Left,
        &mut inside,
    );
    paragraph(
        &face,
        "Prix : 160 € les quatre matinées — « tout compris ». Ünïcödé ß Ø Œ ½ © ® ™ →",
        12.0,
        y + 4.0,
        124.0,
        9.0,
        1.4,
        TEAL,
        Align::Left,
        &mut inside,
    );
    inside.push(Item::Stroke { path: vec![Seg::Move(12.0, 140.0), Seg::Line(136.0, 140.0)], color: COPPER, width_pt: 1.4 });
    inside.push(Item::Image { kind: ImageKind::Png, x: 54.0, y: 150.0, w: 40.0, h: 40.0 });
    inside.push(Item::Cut { path: circle(74.0, 170.0, 21.5), width_pt: 0.25 });

    Ok(vec![Page { items: cover }, Page { items: inside }])
}

/// JPEG size and components from its SOF marker, so a backend can pass the bytes through.
pub fn jpeg_info(data: &[u8]) -> Option<(u32, u32, u8)> {
    let mut i = 2;
    while i + 9 < data.len() {
        if data[i] != 0xFF {
            return None;
        }
        let marker = data[i + 1];
        let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
        if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
            let h = u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32;
            let w = u16::from_be_bytes([data[i + 7], data[i + 8]]) as u32;
            return Some((w, h, data[i + 9]));
        }
        i += 2 + len;
    }
    None
}

/// The C ABI both cdylibs export, so the WASM builds need no wasm-bindgen and measure only the
/// backend. The host calls `s4_alloc` for each input, then `s4_generate`, then reads
/// `s4_output_ptr` / `s4_output_len`.
#[macro_export]
macro_rules! export_ffi {
    ($generate:path) => {
        static mut OUTPUT: Vec<u8> = Vec::new();

        #[unsafe(no_mangle)]
        pub extern "C" fn s4_alloc(len: usize) -> *mut u8 {
            let mut v = Vec::<u8>::with_capacity(len);
            let p = v.as_mut_ptr();
            std::mem::forget(v);
            p
        }

        /// # Safety
        /// Each pointer must come from `s4_alloc` with at least the given length.
        #[unsafe(no_mangle)]
        #[allow(clippy::too_many_arguments)]
        pub unsafe extern "C" fn s4_generate(
            font: *const u8,
            font_len: usize,
            jpeg: *const u8,
            jpeg_len: usize,
            png: *const u8,
            png_len: usize,
            package: *const u8,
            package_len: usize,
            icc: *const u8,
            icc_len: usize,
            extra: *const u8,
            extra_len: usize,
        ) -> i32 {
            let inputs = unsafe {
                $crate::Inputs {
                    font: std::slice::from_raw_parts(font, font_len),
                    jpeg: std::slice::from_raw_parts(jpeg, jpeg_len),
                    png: std::slice::from_raw_parts(png, png_len),
                    package: std::slice::from_raw_parts(package, package_len),
                    icc_srgb: std::slice::from_raw_parts(icc, icc_len),
                    extra: if extra_len == 0 { &[] } else { std::slice::from_raw_parts(extra, extra_len) },
                }
            };
            match $generate(&inputs) {
                Ok(pdf) => {
                    unsafe { OUTPUT = pdf };
                    0
                }
                Err(e) => {
                    unsafe { OUTPUT = e.into_bytes() };
                    1
                }
            }
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn s4_output_ptr() -> *const u8 {
            unsafe { (*std::ptr::addr_of!(OUTPUT)).as_ptr() }
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn s4_output_len() -> usize {
            unsafe { (*std::ptr::addr_of!(OUTPUT)).len() }
        }
    };
}

/// Shared native driver: `<bin> <font> <jpeg> <png> <package> <icc> <out.pdf>`.
pub fn native_main(generate: fn(&Inputs) -> Result<Vec<u8>, String>) {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 7 && args.len() != 8 {
        eprintln!("usage: {} <font.ttf> <photo.jpg> <badge.png> <package.mbs> <srgb.icc> <out.pdf> [place.pdf]", args[0]);
        std::process::exit(2);
    }
    let read = |p: &str| std::fs::read(p).unwrap_or_else(|e| panic!("{p}: {e}"));
    let (font, jpeg, png, package, icc) = (read(&args[1]), read(&args[2]), read(&args[3]), read(&args[4]), read(&args[5]));
    let extra = args.get(7).map(|p| read(p)).unwrap_or_default();
    let inputs = Inputs { font: &font, jpeg: &jpeg, png: &png, package: &package, icc_srgb: &icc, extra: &extra };
    let face = ttf_parser::Face::parse(&font, 0).expect("font");
    let t = std::time::Instant::now();
    let pdf = generate(&inputs).unwrap_or_else(|e| {
        eprintln!("error: {e}");
        std::process::exit(1)
    });
    let dt = t.elapsed();
    std::fs::write(&args[6], &pdf).expect("write");
    eprintln!(
        "{}: {} bytes in {:.1} ms; fsType {:#06x} -> {:?}",
        args[6],
        pdf.len(),
        dt.as_secs_f64() * 1e3,
        fs_type(&font).unwrap_or(0),
        font_use(&face)
    );
}
