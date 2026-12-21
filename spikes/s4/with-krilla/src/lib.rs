// SPDX-License-Identifier: AGPL-3.0-or-later
//! Spike S4: the test scene through krilla.

use krilla::color::{cmyk, rgb, separation};
use krilla::configure::{Archival, ConfigurationBuilder};
use krilla::embed::{AssociationKind, EmbeddedFile, MimeType};
use krilla::geom::{PathBuilder, Point, Rect, Size};
use krilla::image::Image;
use krilla::metadata::{DateTime, Metadata};
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::{Fill, LineCap, LinearGradient, Paint as KPaint, SpreadMethod, Stop, Stroke};
use krilla::text::{Font, GlyphId, KrillaGlyph};
use krilla::{Data, Document, SerializeSettings};
use s4_common::{BLEED, FontUse, Inputs, Item, PT_PER_MM, Paint, Rgb, Seg, TRIM_H, TRIM_W};

s4_common::export_ffi!(generate);

fn pt(v: f32) -> f32 {
    (v + BLEED) * PT_PER_MM
}

fn color(c: Rgb) -> rgb::Color {
    rgb::Color::new(c.0, c.1, c.2)
}

fn path(segs: &[Seg]) -> Option<krilla::geom::Path> {
    let mut pb = PathBuilder::new();
    for s in segs {
        match *s {
            Seg::Move(x, y) => pb.move_to(pt(x), pt(y)),
            Seg::Line(x, y) => pb.line_to(pt(x), pt(y)),
            Seg::Cubic(a, b, c, d, e, f) => pb.cubic_to(pt(a), pt(b), pt(c), pt(d), pt(e), pt(f)),
            Seg::Close => pb.close(),
        }
    }
    pb.finish()
}

fn date() -> DateTime {
    DateTime::new(2026).month(12).day(20).hour(10).minute(0).second(0).utc_offset_hour(0).utc_offset_minute(0)
}

pub fn generate(inputs: &Inputs) -> Result<Vec<u8>, String> {
    generate_with(inputs, false)
}

/// `pdfa3`: also ask krilla's PDF/A-3b validator, the only standard krilla can check that
/// allows an embedded file; it adds krilla's own sRGB OutputIntent.
pub fn generate_with(inputs: &Inputs, pdfa3: bool) -> Result<Vec<u8>, String> {
    generate_opts(inputs, pdfa3, false)
}

/// `ignore_fstype`: embed even when X5 says outline, to see what krilla itself does.
pub fn generate_opts(inputs: &Inputs, pdfa3: bool, ignore_fstype: bool) -> Result<Vec<u8>, String> {
    let mut settings = SerializeSettings::default();
    if pdfa3 {
        settings.configuration =
            ConfigurationBuilder::new().with_archival_validator(Archival::A3_B).finish().map_err(|e| format!("{e:?}"))?;
    }
    let mut doc = Document::new_with(settings);
    doc.set_metadata(
        Metadata::new()
            .title(s4_common::TITLE.to_string())
            .creator("Makers' Brain Studio spike S4".to_string())
            .producer("krilla 0.8.2".to_string())
            .creation_date(date()),
    );

    // X5: krilla only checks fsType (value 2) as a PDF/A or PDF/UA validation error, so the
    // engine checks it first and asks krilla to outline the glyphs itself.
    let face = s4_common::ttf_parser::Face::parse(inputs.font, 0).map_err(|e| format!("font: {e}"))?;
    // krilla always subsets, so a font that forbids subsetting (fsType bit 8) is outlined too.
    let outline = !ignore_fstype && s4_common::font_use(&face) != FontUse::EmbedSubset;
    let upem = face.units_per_em() as f32;
    let font = Font::new(Data::from(inputs.font.to_vec()), 0).ok_or("krilla: font")?;
    let jpeg = Image::from_jpeg(Data::from(inputs.jpeg.to_vec()), !pdfa3)?;
    let png = Image::from_png(Data::from(inputs.png.to_vec()), !pdfa3)?;

    let spot = separation::SeparationSpace::new(
        separation::SeparationColorant::Custom(s4_common::SPOT_NAME.to_string()),
        // PDF/A needs a CMYK ICC profile for a CMYK fallback; use an RGB magenta there.
        if pdfa3 { rgb::Color::new(236, 0, 140).into() } else { cmyk::Color::new(0, 255, 0, 0).into() },
    );

    let (w, h) = ((TRIM_W + 2.0 * BLEED) * PT_PER_MM, (TRIM_H + 2.0 * BLEED) * PT_PER_MM);
    let trim = Rect::from_xywh(BLEED * PT_PER_MM, BLEED * PT_PER_MM, TRIM_W * PT_PER_MM, TRIM_H * PT_PER_MM);
    // `pdf` feature: place page 1 of `inputs.extra` over page 1, in place of krilla's own cut
    // lines (to test a pdf-writer cut layer drawn through draw_pdf_page).
    #[cfg(feature = "pdf")]
    let placed = if inputs.extra.is_empty() {
        None
    } else {
        let pdf = krilla::pdf::Pdf::new(inputs.extra.to_vec()).map_err(|e| format!("placed pdf: {e:?}"))?;
        Some(krilla::pdf::PdfDocument::new(std::sync::Arc::new(pdf)))
    };
    #[cfg(not(feature = "pdf"))]
    let placed: Option<()> = None;
    for (page_index, page_scene) in s4_common::scene(inputs.font)?.into_iter().enumerate() {
        let settings = PageSettings::new(Size::from_wh(w, h).unwrap())
            .with_bleed_box(Rect::from_xywh(0.0, 0.0, w, h))
            .with_trim_box(trim);
        let mut page = doc.start_page_with(settings);
        let mut surface = page.surface();
        for item in &page_scene.items {
            match item {
                Item::Fill { path: segs, paint } => {
                    let paint: KPaint = match paint {
                        Paint::Solid(c) => color(*c).into(),
                        Paint::Linear { x0, y0, x1, y1, stops } => LinearGradient {
                            x1: pt(*x0),
                            y1: pt(*y0),
                            x2: pt(*x1),
                            y2: pt(*y1),
                            transform: Default::default(),
                            spread_method: SpreadMethod::Pad,
                            stops: stops
                                .iter()
                                .map(|(o, c)| Stop {
                                    offset: NormalizedF32::new(*o).unwrap(),
                                    color: color(*c).into(),
                                    opacity: NormalizedF32::ONE,
                                })
                                .collect(),
                            anti_alias: false,
                        }
                        .into(),
                    };
                    surface.set_fill(Some(Fill { paint, ..Default::default() }));
                    surface.set_stroke(None);
                    surface.draw_path(&path(segs).ok_or("path")?);
                }
                Item::Stroke { path: segs, color: c, width_pt } => {
                    surface.set_fill(None);
                    surface.set_stroke(Some(Stroke {
                        paint: color(*c).into(),
                        width: *width_pt,
                        line_cap: LineCap::Round,
                        ..Default::default()
                    }));
                    surface.draw_path(&path(segs).ok_or("path")?);
                }
                Item::Cut { .. } if placed.is_some() && page_index == 0 => {}
                Item::Cut { path: segs, width_pt } => {
                    // No overprint in krilla 0.8.2: the cut line knocks out what is under it,
                    // unless built against the patched krilla (`overprint` feature).
                    #[cfg(feature = "overprint")]
                    surface.push_overprint(true, true);
                    surface.set_fill(None);
                    surface.set_stroke(Some(Stroke {
                        paint: krilla::color::Color::from(separation::Color::new(255, spot.clone())).into(),
                        width: *width_pt,
                        ..Default::default()
                    }));
                    surface.draw_path(&path(segs).ok_or("path")?);
                    #[cfg(feature = "overprint")]
                    surface.pop();
                }
                Item::Image { kind, x, y, w, h } => {
                    let img = match kind {
                        s4_common::ImageKind::Jpeg => jpeg.clone(),
                        s4_common::ImageKind::Png => png.clone(),
                    };
                    surface.push_transform(&krilla::geom::Transform::from_translate(pt(*x), pt(*y)));
                    surface.draw_image(img, Size::from_wh(w * PT_PER_MM, h * PT_PER_MM).unwrap());
                    surface.pop();
                }
                Item::Text(line) => {
                    let glyphs: Vec<KrillaGlyph> = line
                        .glyphs
                        .iter()
                        .map(|g| {
                            KrillaGlyph::new(
                                GlyphId::new(g.id as u32),
                                g.advance as f32 / upem,
                                0.0,
                                0.0,
                                0.0,
                                g.cluster.clone(),
                                None,
                            )
                        })
                        .collect();
                    surface.set_stroke(None);
                    surface.set_fill(Some(Fill { paint: color(line.color).into(), ..Default::default() }));
                    surface.draw_glyphs(
                        Point::from_xy(pt(line.x), pt(line.baseline)),
                        &glyphs,
                        font.clone(),
                        &line.text,
                        line.size_pt,
                        outline,
                    );
                }
            }
        }
        #[cfg(feature = "pdf")]
        if let (Some(doc), 0) = (&placed, page_index) {
            surface.draw_pdf_page(doc, Size::from_wh(w, h).unwrap(), 0);
        }
        surface.finish();
        page.finish();
    }

    doc.embed_file(EmbeddedFile {
        path: s4_common::PACKAGE_NAME.to_string(),
        mime_type: MimeType::new(s4_common::PACKAGE_MIME),
        description: Some(s4_common::PACKAGE_DESC.to_string()),
        association_kind: AssociationKind::Source,
        data: Data::from(inputs.package.to_vec()),
        modification_date: Some(date()),
        compress: Some(false),
        location: None,
    })
    .ok_or("krilla: embed_file refused")?;

    doc.finish().map_err(|e| format!("krilla: {e:?}"))
}
