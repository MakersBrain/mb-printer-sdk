// SPDX-License-Identifier: AGPL-3.0-or-later
//! Spike S4: the test scene through pdf-writer, with subsetter for the font, miniz_oxide for
//! compression, png for decoding and xmp-writer for the PDF/X-4 metadata. Everything krilla does
//! for us is written out here, which is the point of the comparison.

use std::collections::BTreeMap;

use miniz_oxide::deflate::compress_to_vec_zlib;
use pdf_writer::types::{
    AssociationKind, CidFontType, FontFlags, FunctionShadingType, OutputIntentSubtype,
    SystemInfo, TrappingStatus,
};
use pdf_writer::writers::ColorSpace;
use pdf_writer::{Content, Date, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use s4_common::ttf_parser::{self, Face, GlyphId as TtfGlyphId, OutlineBuilder};
use s4_common::{BLEED, FontUse, ImageKind, Inputs, Item, PT_PER_MM, Paint, Rgb, Seg, TRIM_H, TRIM_W};
use subsetter::GlyphRemapper;

s4_common::export_ffi!(generate);

const PAGE_W: f32 = (TRIM_W + 2.0 * BLEED) * PT_PER_MM;
const PAGE_H: f32 = (TRIM_H + 2.0 * BLEED) * PT_PER_MM;

fn px(x: f32) -> f32 {
    (x + BLEED) * PT_PER_MM
}
fn py(y: f32) -> f32 {
    PAGE_H - (y + BLEED) * PT_PER_MM
}
fn c(v: u8) -> f32 {
    v as f32 / 255.0
}
fn deflate(data: &[u8]) -> Vec<u8> {
    compress_to_vec_zlib(data, 6)
}

fn path(content: &mut Content, segs: &[Seg]) {
    for s in segs {
        match *s {
            Seg::Move(x, y) => content.move_to(px(x), py(y)),
            Seg::Line(x, y) => content.line_to(px(x), py(y)),
            Seg::Cubic(a, b, cc, d, e, f) => content.cubic_to(px(a), py(b), px(cc), py(d), px(e), py(f)),
            Seg::Close => content.close_path(),
        };
    }
}

/// Glyph outlines into a content stream, for fonts that X5 says may not be embedded.
struct Outliner<'a> {
    content: &'a mut Content,
    x: f32,
    y: f32,
    scale: f32,
    /// Current point in font units, for the quadratic to cubic conversion.
    cur: (f32, f32),
}
impl Outliner<'_> {
    fn p(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.scale, self.y + y * self.scale)
    }
}
impl OutlineBuilder for Outliner<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let (a, b) = self.p(x, y);
        self.content.move_to(a, b);
        self.cur = (x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (a, b) = self.p(x, y);
        self.content.line_to(a, b);
        self.cur = (x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x0, y0) = self.cur;
        let c1 = self.p(x0 + 2.0 / 3.0 * (x1 - x0), y0 + 2.0 / 3.0 * (y1 - y0));
        let c2 = self.p(x + 2.0 / 3.0 * (x1 - x), y + 2.0 / 3.0 * (y1 - y));
        let e = self.p(x, y);
        self.content.cubic_to(c1.0, c1.1, c2.0, c2.1, e.0, e.1);
        self.cur = (x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, cc, d, e, f) = {
            let (a, b) = self.p(x1, y1);
            let (cc, d) = self.p(x2, y2);
            let (e, f) = self.p(x, y);
            (a, b, cc, d, e, f)
        };
        self.content.cubic_to(a, b, cc, d, e, f);
        self.cur = (x, y);
    }
    fn close(&mut self) {
        self.content.close_path();
    }
}

struct Refs(i32);
impl Refs {
    fn next(&mut self) -> Ref {
        self.0 += 1;
        Ref::new(self.0)
    }
}

fn pdf_date() -> Date {
    Date::new(2026).month(12).day(20).hour(10).minute(0).second(0).utc_offset_hour(0).utc_offset_minute(0)
}

pub fn generate(inputs: &Inputs) -> Result<Vec<u8>, String> {
    let face = Face::parse(inputs.font, 0).map_err(|e| format!("font: {e}"))?;
    let font_use = s4_common::font_use(&face);
    let upem = face.units_per_em() as f32;
    let pages = s4_common::scene(inputs.font)?;

    let mut refs = Refs(0);
    let catalog_id = refs.next();
    let tree_id = refs.next();
    let info_id = refs.next();
    let xmp_id = refs.next();
    let font_id = refs.next();
    let cid_id = refs.next();
    let descriptor_id = refs.next();
    let font_file_id = refs.next();
    let to_unicode_id = refs.next();
    let jpeg_id = refs.next();
    let png_id = refs.next();
    let png_mask_id = refs.next();
    let spot_id = refs.next();
    let overprint_id = refs.next();
    let icc_id = refs.next();
    let filespec_id = refs.next();
    let embedded_id = refs.next();

    let mut pdf = Pdf::new();
    pdf.set_version(1, 6);

    // Glyphs: old glyph id -> new (subset) glyph id, and the text each new glyph stands for.
    let mut remapper = GlyphRemapper::new();
    let mut unicode: BTreeMap<u16, String> = BTreeMap::new();
    let mut page_ids = Vec::new();
    let mut gradient_n = 0;

    for page in &pages {
        let page_id = refs.next();
        let content_id = refs.next();
        page_ids.push(page_id);
        let mut content = Content::new();
        let mut patterns: Vec<(String, Ref)> = Vec::new();
        let (mut uses_font, mut uses_jpeg, mut uses_png, mut uses_spot) = (false, false, false, false);

        for item in &page.items {
            match item {
                Item::Fill { path: segs, paint } => {
                    content.save_state();
                    match paint {
                        Paint::Solid(rgb) => {
                            content.set_fill_rgb(c(rgb.0), c(rgb.1), c(rgb.2));
                        }
                        Paint::Linear { x0, y0, x1, y1, stops } => {
                            gradient_n += 1;
                            let name = format!("P{gradient_n}");
                            let pattern_id = refs.next();
                            let function_id = refs.next();
                            write_stitching(&mut pdf, function_id, stops);
                            let mut pattern = pdf.shading_pattern(pattern_id);
                            let mut shading = pattern.function_shading();
                            shading
                                .shading_type(FunctionShadingType::Axial)
                                .color_space()
                                .device_rgb();
                            shading.coords([px(*x0), py(*y0), px(*x1), py(*y1)]);
                            shading.extend([true, true]);
                            shading.function(function_id);
                            shading.finish();
                            pattern.finish();
                            content.set_fill_color_space(pdf_writer::types::ColorSpaceOperand::Pattern);
                            content.set_fill_pattern(None, Name(name.as_bytes()));
                            patterns.push((name, pattern_id));
                        }
                    }
                    path(&mut content, segs);
                    content.fill_nonzero();
                    content.restore_state();
                }
                Item::Stroke { path: segs, color, width_pt } => {
                    content.save_state();
                    content.set_stroke_rgb(c(color.0), c(color.1), c(color.2));
                    content.set_line_width(*width_pt);
                    content.set_line_cap(pdf_writer::types::LineCapStyle::RoundCap);
                    path(&mut content, segs);
                    content.stroke();
                    content.restore_state();
                }
                Item::Cut { path: segs, width_pt } => {
                    uses_spot = true;
                    content.save_state();
                    content.set_parameters(Name(b"GSop"));
                    content.set_stroke_color_space(Name(b"CSspot"));
                    content.set_stroke_color([1.0]);
                    content.set_line_width(*width_pt);
                    path(&mut content, segs);
                    content.stroke();
                    content.restore_state();
                }
                Item::Image { kind, x, y, w, h } => {
                    let name: &[u8] = match kind {
                        ImageKind::Jpeg => {
                            uses_jpeg = true;
                            b"Im1"
                        }
                        ImageKind::Png => {
                            uses_png = true;
                            b"Im2"
                        }
                    };
                    content.save_state();
                    content.transform([w * PT_PER_MM, 0.0, 0.0, h * PT_PER_MM, px(*x), py(*y + *h)]);
                    content.x_object(Name(name));
                    content.restore_state();
                }
                Item::Text(line) => {
                    let scale = line.size_pt / upem;
                    if font_use == FontUse::Outline {
                        content.save_state();
                        content.set_fill_rgb(c(line.color.0), c(line.color.1), c(line.color.2));
                        let mut pen = px(line.x);
                        for g in &line.glyphs {
                            let mut o = Outliner { content: &mut content, x: pen, y: py(line.baseline), scale, cur: (0.0, 0.0) };
                            face.outline_glyph(TtfGlyphId(g.id), &mut o);
                            pen += g.advance as f32 * scale;
                        }
                        content.fill_nonzero();
                        content.restore_state();
                        continue;
                    }
                    uses_font = true;
                    content.begin_text();
                    content.set_font(Name(b"F1"), line.size_pt);
                    content.set_fill_rgb(c(line.color.0), c(line.color.1), c(line.color.2));
                    content.set_text_matrix([1.0, 0.0, 0.0, 1.0, px(line.x), py(line.baseline)]);
                    let mut shown = content.show_positioned();
                    let mut items = shown.items();
                    let mut run: Vec<u8> = Vec::new();
                    for g in &line.glyphs {
                        // Whole font (fsType bit 8): codes are the original glyph ids.
                        let new = if font_use == FontUse::EmbedWhole { remapper.remap(g.id); g.id } else { remapper.remap(g.id) };
                        unicode.entry(new).or_insert_with(|| line.text[g.cluster.clone()].to_string());
                        run.extend_from_slice(&new.to_be_bytes());
                        // Adjust when the layout's advance differs from the font's (kerning,
                        // justification). TJ adjustments are in thousandths of a text unit.
                        let font_adv = face.glyph_hor_advance(TtfGlyphId(g.id)).unwrap_or(0) as i32;
                        if font_adv != g.advance {
                            items.show(Str(&run));
                            run.clear();
                            items.adjust(-((g.advance - font_adv) as f32) * 1000.0 / upem);
                        }
                    }
                    if !run.is_empty() {
                        items.show(Str(&run));
                    }
                    items.finish();
                    shown.finish();
                    content.end_text();
                }
            }
        }

        pdf.stream(content_id, &deflate(&content.finish())).filter(Filter::FlateDecode);
        let mut p = pdf.page(page_id);
        p.parent(tree_id);
        p.media_box(Rect::new(0.0, 0.0, PAGE_W, PAGE_H));
        p.bleed_box(Rect::new(0.0, 0.0, PAGE_W, PAGE_H));
        p.trim_box(Rect::new(
            BLEED * PT_PER_MM,
            BLEED * PT_PER_MM,
            (BLEED + TRIM_W) * PT_PER_MM,
            (BLEED + TRIM_H) * PT_PER_MM,
        ));
        p.contents(content_id);
        if uses_png {
            // A page with a soft mask gets a transparency group in sRGB (PDF/X-4 expects one).
            p.group().transparency().isolated(false).knockout(false).color_space().icc_based(icc_id);
        }
        let mut res = p.resources();
        if uses_font {
            res.fonts().pair(Name(b"F1"), font_id);
        }
        if uses_jpeg || uses_png {
            let mut x = res.x_objects();
            if uses_jpeg {
                x.pair(Name(b"Im1"), jpeg_id);
            }
            if uses_png {
                x.pair(Name(b"Im2"), png_id);
            }
        }
        if !patterns.is_empty() {
            let mut pats = res.patterns();
            for (name, id) in &patterns {
                pats.pair(Name(name.as_bytes()), *id);
            }
        }
        if uses_spot {
            res.color_spaces().pair(Name(b"CSspot"), spot_id);
            res.ext_g_states().pair(Name(b"GSop"), overprint_id);
        }
        res.finish();
        p.finish();
    }

    // Font: Type0 / CIDFontType2 / Identity-H, subset by subsetter.
    if font_use != FontUse::Outline {
        write_font(
            &mut pdf,
            &face,
            inputs.font,
            font_use,
            &remapper,
            &unicode,
            [font_id, cid_id, descriptor_id, font_file_id, to_unicode_id],
        )?;
    }

    // Images: the JPEG passes through; the PNG is decoded and split into colour and alpha.
    let (jw, jh, comps) = s4_common::jpeg_info(inputs.jpeg).ok_or("jpeg: no SOF")?;
    let mut jpeg = pdf.image_xobject(jpeg_id, inputs.jpeg);
    jpeg.width(jw as i32).height(jh as i32).bits_per_component(8);
    jpeg.filter(Filter::DctDecode);
    match comps {
        1 => jpeg.color_space().device_gray(),
        4 => jpeg.color_space().device_cmyk(),
        _ => jpeg.color_space().device_rgb(),
    };
    jpeg.finish();
    let (pw, ph, rgb, alpha) = decode_png(inputs.png)?;
    let rgb = deflate(&rgb);
    let mut png = pdf.image_xobject(png_id, &rgb);
    png.width(pw as i32).height(ph as i32).bits_per_component(8);
    png.filter(Filter::FlateDecode);
    png.color_space().device_rgb();
    if alpha.is_some() {
        png.s_mask(png_mask_id);
    }
    png.finish();
    if let Some(alpha) = alpha {
        let alpha = deflate(&alpha);
        let mut mask = pdf.image_xobject(png_mask_id, &alpha);
        mask.width(pw as i32).height(ph as i32).bits_per_component(8);
        mask.filter(Filter::FlateDecode);
        mask.color_space().device_gray();
        mask.finish();
    }

    // Spot colour: [/Separation /CutContour /DeviceCMYK {0 1 0 0 at tint 1}], and an
    // ExtGState that makes the cut line overprint instead of knocking out the artwork.
    let mut spot = pdf.indirect(spot_id).start::<ColorSpace>().separation(Name(s4_common::SPOT_NAME.as_bytes()));
    // alternate_device() takes a DeviceColorSpace that pdf-writer 0.16 does not export.
    spot.alternate_color_space().device_cmyk();
    spot.tint_exponential()
        .domain([0.0, 1.0])
        .range([0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0])
        .c0([0.0, 0.0, 0.0, 0.0])
        .c1(s4_common::SPOT_ALT_CMYK)
        .n(1.0);
    spot.finish();
    pdf.ext_graphics(overprint_id).overprint(true).overprint_fill(true).overprint_mode(pdf_writer::types::OverprintMode::IgnoreZeroChannel);

    // OutputIntent (PDF/X) with the sRGB profile as the destination: the spike's stand-in for a
    // print condition such as FOGRA39.
    let icc = deflate(inputs.icc_srgb);
    let mut profile = pdf.icc_profile(icc_id, &icc);
    profile.n(3).alternate().srgb();
    profile.filter(Filter::FlateDecode);
    profile.finish();

    // The Studio package as an associated, embedded file.
    let mut ef = pdf.embedded_file(embedded_id, inputs.package);
    ef.subtype(Name(s4_common::PACKAGE_MIME.as_bytes()));
    ef.params().size(inputs.package.len() as i32).modification_date(pdf_date());
    ef.finish();
    let mut fs = pdf.file_spec(filespec_id);
    fs.path(Str(s4_common::PACKAGE_NAME.as_bytes()))
        .unic_file(TextStr(s4_common::PACKAGE_NAME))
        .description(TextStr(s4_common::PACKAGE_DESC))
        .association_kind(AssociationKind::Source);
    fs.insert(Name(b"EF")).dict().pair(Name(b"F"), embedded_id).pair(Name(b"UF"), embedded_id);
    fs.finish();

    // XMP with the PDF/X-4 identification.
    let xmp = {
        let mut x = xmp_writer::XmpWriter::new();
        let d = xmp_writer::DateTime {
            year: 2026,
            month: Some(12),
            day: Some(20),
            hour: Some(10),
            minute: Some(0),
            second: Some(0),
            timezone: Some(xmp_writer::Timezone::Utc),
        };
        x.title([(None, s4_common::TITLE)]);
        x.creator_tool("Makers' Brain Studio spike S4");
        x.producer("pdf-writer 0.16.0");
        x.create_date(d);
        x.modify_date(d);
        x.metadata_date(d);
        x.pdf_version("1.6");
        x.trapped(false);
        x.pdfx_version("PDF/X-4");
        x.document_id("uuid:5f4b8c3e-0000-4000-8000-000000000000");
        x.instance_id("uuid:5f4b8c3e-0000-4000-8000-000000000001");
        x.version_id("1");
        x.rendition_class(xmp_writer::RenditionClass::Default);
        x.finish(None)
    };
    pdf.metadata(xmp_id, xmp.as_bytes()).finish();

    pdf.document_info(info_id)
        .title(TextStr(s4_common::TITLE))
        .creator(TextStr("Makers' Brain Studio spike S4"))
        .producer(TextStr("pdf-writer 0.16.0"))
        .creation_date(pdf_date())
        .modified_date(pdf_date())
        .trapped(TrappingStatus::NotTrapped)
        .pair(Name(b"GTS_PDFXVersion"), TextStr("PDF/X-4"));

    pdf.pages(tree_id).kids(page_ids.iter().copied()).count(page_ids.len() as i32);
    let mut cat = pdf.catalog(catalog_id);
    cat.pages(tree_id);
    cat.metadata(xmp_id);
    cat.names().embedded_files().names().insert(Str(s4_common::PACKAGE_NAME.as_bytes()), filespec_id);
    cat.insert(Name(b"AF")).array().item(filespec_id);
    let mut intents = cat.output_intents();
    intents
        .push()
        .subtype(OutputIntentSubtype::PDFX)
        .output_condition_identifier(TextStr("sRGB IEC61966-2.1"))
        .output_condition(TextStr("sRGB, stand-in for a print condition"))
        .registry_name(TextStr("http://www.color.org"))
        .info(TextStr("sRGB IEC61966-2.1"))
        .dest_output_profile(icc_id);
    intents.finish();
    cat.finish();

    let id = b"s4-pdf-writer-0001".to_vec();
    pdf.set_file_id((id.clone(), id));
    Ok(pdf.finish())
}

fn write_stitching(pdf: &mut Pdf, id: Ref, stops: &[(f32, Rgb)]) {
    let rgb = |c: Rgb| [c.0 as f32 / 255.0, c.1 as f32 / 255.0, c.2 as f32 / 255.0];
    let mut f = pdf.stitching_function(id);
    f.domain([0.0, 1.0]);
    let mut fns = f.insert(Name(b"Functions")).array();
    for w in stops.windows(2) {
        fns.push()
            .start::<pdf_writer::writers::ExponentialFunction>()
            .domain([0.0, 1.0])
            .c0(rgb(w[0].1))
            .c1(rgb(w[1].1))
            .n(1.0);
    }
    fns.finish();
    f.bounds(stops[1..stops.len() - 1].iter().map(|s| s.0));
    f.encode(stops.windows(2).flat_map(|_| [0.0, 1.0]));
}

fn decode_png(data: &[u8]) -> Result<(u32, u32, Vec<u8>, Option<Vec<u8>>), String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| format!("png: {e}"))?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("png: size")?];
    let info = reader.next_frame(&mut buf).map_err(|e| format!("png: {e}"))?;
    let px = &buf[..info.buffer_size()];
    let n = (info.width * info.height) as usize;
    let (mut rgb, mut alpha) = (Vec::with_capacity(n * 3), Vec::with_capacity(n));
    match info.color_type {
        png::ColorType::Rgba => {
            for p in px.chunks_exact(4) {
                rgb.extend_from_slice(&p[..3]);
                alpha.push(p[3]);
            }
        }
        png::ColorType::Rgb => rgb.extend_from_slice(px),
        png::ColorType::GrayscaleAlpha => {
            for p in px.chunks_exact(2) {
                rgb.extend_from_slice(&[p[0]; 3]);
                alpha.push(p[1]);
            }
        }
        png::ColorType::Grayscale => px.iter().for_each(|&g| rgb.extend_from_slice(&[g; 3])),
        png::ColorType::Indexed => return Err("png: indexed after expansion".into()),
    }
    let alpha = (!alpha.is_empty() && alpha.iter().any(|&a| a != 255)).then_some(alpha);
    Ok((info.width, info.height, rgb, alpha))
}

fn postscript_name(face: &Face) -> String {
    face.names()
        .into_iter()
        .find(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME)
        .and_then(|n| n.to_string().or_else(|| String::from_utf8(n.name.to_vec()).ok()))
        .unwrap_or_else(|| "Font".into())
}

fn write_font(
    pdf: &mut Pdf,
    face: &Face,
    data: &[u8],
    font_use: FontUse,
    remapper: &GlyphRemapper,
    unicode: &BTreeMap<u16, String>,
    [font_id, cid_id, descriptor_id, file_id, cmap_id]: [Ref; 5],
) -> Result<(), String> {
    let upem = face.units_per_em() as f32;
    let to_pdf = |v: f32| v * 1000.0 / upem;

    // X5: fsType bit 8 forbids subsetting, so the whole font goes in and glyph ids stay as they
    // are; otherwise subset and renumber.
    let (program, whole) = match font_use {
        FontUse::EmbedWhole => (data.to_vec(), true),
        _ => (subsetter::subset(data, 0, remapper).map_err(|e| format!("subsetter: {e}"))?, false),
    };

    // Subset tag from the glyph set, as PDF 9.6.4 asks.
    let mut h: u64 = 0xcbf29ce484222325;
    for g in remapper.remapped_gids() {
        h = (h ^ g as u64).wrapping_mul(0x100000001b3);
    }
    let tag: String = (0..6).map(|i| (b'A' + ((h >> (i * 5)) % 26) as u8) as char).collect();
    let base = format!("{tag}+{}", postscript_name(face));

    pdf.type0_font(font_id)
        .base_font(Name(base.as_bytes()))
        .encoding_predefined(Name(b"Identity-H"))
        .descendant_font(cid_id)
        .to_unicode(cmap_id);

    let system_info = SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"Identity"), supplement: 0 };
    let mut cid = pdf.cid_font(cid_id);
    cid.subtype(CidFontType::Type2)
        .base_font(Name(base.as_bytes()))
        .system_info(system_info)
        .font_descriptor(descriptor_id)
        .default_width(0.0);
    cid.cid_to_gid_map_predefined(Name(b"Identity"));
    {
        let mut w = cid.widths();
        for (new, old) in remapper.remapped_gids().enumerate() {
            let adv = face.glyph_hor_advance(TtfGlyphId(old)).unwrap_or(0) as f32;
            let code = if whole { old } else { new as u16 };
            w.consecutive(code, [to_pdf(adv)]);
        }
    }
    cid.finish();

    let bbox = face.global_bounding_box();
    let mut flags = FontFlags::SYMBOLIC;
    flags.set(FontFlags::FIXED_PITCH, face.is_monospaced());
    flags.set(FontFlags::ITALIC, face.is_italic());
    pdf.font_descriptor(descriptor_id)
        .name(Name(base.as_bytes()))
        .flags(flags)
        .bbox(Rect::new(
            to_pdf(bbox.x_min as f32),
            to_pdf(bbox.y_min as f32),
            to_pdf(bbox.x_max as f32),
            to_pdf(bbox.y_max as f32),
        ))
        .italic_angle(face.italic_angle())
        .ascent(to_pdf(face.ascender() as f32))
        .descent(to_pdf(face.descender() as f32))
        .cap_height(to_pdf(face.capital_height().unwrap_or(face.ascender()) as f32))
        .stem_v(10.0 + 0.244 * (face.weight().to_number() as f32 - 50.0))
        .font_file2(file_id);

    let compressed = deflate(&program);
    pdf.stream(file_id, &compressed).filter(Filter::FlateDecode).pair(Name(b"Length1"), program.len() as i32);

    let mut cmap = pdf_writer::types::UnicodeCmap::new(Name(b"Custom"), system_info);
    for (new, text) in unicode {
        cmap.pair_with_multiple(*new, text.chars());
    }
    let cmap = cmap.finish();
    pdf.cmap(cmap_id, &cmap);
    Ok(())
}

/// Page 1's cut lines alone, overprinting, on a page the size of the document: a layer for
/// krilla to place with `draw_pdf_page`, to see whether overprint survives placement.
pub fn cut_layer(inputs: &Inputs) -> Result<Vec<u8>, String> {
    let pages = s4_common::scene(inputs.font)?;
    let mut refs = Refs(0);
    let (catalog_id, tree_id, page_id, content_id, spot_id, op_id) =
        (refs.next(), refs.next(), refs.next(), refs.next(), refs.next(), refs.next());
    let mut pdf = Pdf::new();
    let mut content = Content::new();
    for item in &pages[0].items {
        if let Item::Cut { path: segs, width_pt } = item {
            content.save_state();
            content.set_parameters(Name(b"GSop"));
            content.set_stroke_color_space(Name(b"CSspot"));
            content.set_stroke_color([1.0]);
            content.set_line_width(*width_pt);
            path(&mut content, segs);
            content.stroke();
            content.restore_state();
        }
    }
    pdf.stream(content_id, &content.finish());
    let mut spot = pdf.indirect(spot_id).start::<ColorSpace>().separation(Name(s4_common::SPOT_NAME.as_bytes()));
    spot.alternate_color_space().device_cmyk();
    spot.tint_exponential()
        .domain([0.0, 1.0])
        .range([0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0])
        .c0([0.0, 0.0, 0.0, 0.0])
        .c1(s4_common::SPOT_ALT_CMYK)
        .n(1.0);
    spot.finish();
    pdf.ext_graphics(op_id)
        .overprint(true)
        .overprint_fill(true)
        .overprint_mode(pdf_writer::types::OverprintMode::IgnoreZeroChannel);
    let mut p = pdf.page(page_id);
    p.parent(tree_id).media_box(Rect::new(0.0, 0.0, PAGE_W, PAGE_H)).contents(content_id);
    let mut res = p.resources();
    res.color_spaces().pair(Name(b"CSspot"), spot_id);
    res.ext_g_states().pair(Name(b"GSop"), op_id);
    res.finish();
    p.finish();
    pdf.pages(tree_id).kids([page_id]).count(1);
    pdf.catalog(catalog_id).pages(tree_id);
    Ok(pdf.finish())
}
