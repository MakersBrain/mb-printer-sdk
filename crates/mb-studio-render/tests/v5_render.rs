// SPDX-License-Identifier: AGPL-3.0-or-later
use mb_printer_core::{
    capabilities,
    limits::PlanLimits,
    page, protocol,
    raster::{Fit, PackedMonoRaster, Rotation},
};
use mb_studio_render::v5::{
    Document, export,
    raster::{Dither, GrayRaster},
    render,
};
const DOC: &str = r#"{
 "version":4,"name":"render fixture",
 "media":{"width":50000,"height":30000,"unit":"micrometre","dpi":203,"orientation":"landscape","printableBounds":{"x":0,"y":0,"width":50000,"height":30000},"shape":"rectangle"},
 "coordinateSystem":{"unit":"micrometre","origin":"top-left","rounding":"half-away-from-zero"},
 "elements":[
  {"type":"rectangle","id":"border","transform":{"x":1000,"y":1000,"width":48000,"height":28000},"zOrder":0,"strokeWidth":250,"fill":false},
  {"type":"text","id":"text","transform":{"x":3000,"y":3000,"width":18000,"height":6000},"zOrder":1,"text":"MB 42","fontSize":3000,"horizontalAlign":"left","verticalAlign":"top","overflow":"clip"},
  {"type":"barcode","id":"code39","transform":{"x":3000,"y":12000,"width":24000,"height":12000},"zOrder":2,"data":"MB-42","symbology":"code39","humanReadable":false},
  {"type":"qr-code","id":"qr","transform":{"x":31000,"y":4000,"width":15000,"height":15000},"zOrder":3,"data":"makersbrain:42","errorCorrection":"M"}
 ],"resources":[],"fields":[],"extensions":{}
}"#;
const DEMO_FONT: &str = "AAEAAAAHAEAAAgAwY21hcAAJAHYAAAEAAAAALGdseWbxy2aYAAABNAAAAFxoZWFk8jXd+AAAAHwAAAA2aGhlYQZhAMoAAAC0AAAAJGhtdHgEdABqAAAA+AAAAAhsb2NhAC4AFAAAASwAAAAGbWF4cAAFAAsAAADYAAAAIAABAAAAAQAA9ZwpRF8PPPUAAgPoAAAAALSS9AAAAAAA3C+mXAAGAAACWAK8AAAAAwACAAAAAAAAAAEAAAQA/nAAAAJYAAb//wJYAAEAAAAAAAAAAAAAAAAAAAACAAEAAAACAAsAAgAAAAAAAAAAAAAAAAAAAAAAAAAAAAACWABkAhwABgAAAAEAAAADAAAADAAEACAAAAAEAAQAAQAAAEH//wAAAEH////AAAEAAAAAAAAAFAAuAAAAAgBkAAACWAK8AAMABwAAMxEhESUhESFkAfT+NAGk/lwCvP1EKAJsAAIABgAAAh0CkAACAAoAABMzAwETMxMjJyMHrcRj/vjaYN1ZPu9CAQsBQP21ApD9cMjIAA==";
#[test]
fn fixed_point_rounding_is_explicit() {
    assert_eq!(render::micrometres_to_dots(12_700, 203), 102);
    assert_eq!(render::micrometres_to_dots(-12_700, 203), -102)
}
#[test]
fn dithers_rotation_fitting_and_packing_are_stable() {
    let g = GrayRaster {
        width: 3,
        height: 2,
        pixels: vec![0, 64, 255, 127, 128, 200],
    };
    for d in [
        Dither::Threshold(128),
        Dither::Auto,
        Dither::Bayer2,
        Dither::Bayer4,
        Dither::FloydSteinberg,
        Dither::Atkinson,
    ] {
        let m = g.dither(d).unwrap();
        assert_eq!(m.pack_msb().unwrap().len(), 2);
        // The rotation and the head fitting are the printer side's.
        let m = mb_printer_core::raster::MonoRaster {
            width: m.width,
            height: m.height,
            pixels: m.pixels,
        };
        let r = m.rotate(Rotation::Clockwise90);
        assert_eq!((r.width, r.height), (2, 3));
        assert_eq!(r.fit_head(8, Fit::Center).unwrap().width, 8)
    }
}
#[test]
fn mirror_padding_and_offsets_are_deterministic() {
    let m = mb_printer_core::raster::MonoRaster {
        width: 3,
        height: 1,
        pixels: vec![1, 0, 0],
    };
    assert_eq!(m.mirror_horizontal().pixels, vec![0, 0, 1]);
    assert_eq!(
        m.pad_rows(1, 2).pixels,
        vec![0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    let placed = m.place_on_head(5, Fit::Center, 1, 0).unwrap();
    assert_eq!(placed.pixels, vec![0, 0, 1, 0, 0])
}
#[test]
fn document_render_and_exports_are_byte_deterministic() {
    let d = Document::from_json(DOC).unwrap();
    let a = render::render(&d, Default::default()).unwrap();
    let b = render::render(&d, Default::default()).unwrap();
    assert_eq!(a, b);
    assert!(a.pixels.contains(&1));
    let png1 = export::png(&a, d.media.dpi).unwrap();
    let png2 = export::png(&a, d.media.dpi).unwrap();
    assert_eq!(png1, png2);
    assert!(png1.starts_with(b"\x89PNG\r\n\x1a\n"));
    let pdf1 = export::pdf(&a, d.media.dpi).unwrap();
    let pdf2 = export::pdf(&a, d.media.dpi).unwrap();
    assert_eq!(pdf1, pdf2);
    assert!(pdf1.starts_with(b"%PDF-1.4"))
}
#[test]
fn multi_page_pdf_is_deterministic() {
    let d = Document::from_json(DOC).unwrap();
    let raster = render::render(&d, Default::default()).unwrap();
    let pages = [(&raster, d.media.dpi), (&raster, 300)];
    let first = export::pdf_pages(&pages).unwrap();
    let second = export::pdf_pages(&pages).unwrap();
    assert_eq!(first, second);
    assert!(String::from_utf8_lossy(&first).contains("/Count 2"));
    assert!(export::pdf_pages(&[]).is_err());
}
#[test]
fn physical_pdf_uses_authoritative_media_geometry() {
    let raster = mb_studio_render::v5::raster::MonoRaster {
        width: 64,
        height: 8,
        pixels: vec![0; 512],
    };
    let exact = export::pdf_physical(&raster, 8_000, 1_000).unwrap();
    let text = String::from_utf8_lossy(&exact);
    assert!(text.contains("/MediaBox [0 0 22.677165 2.834646]"));
    assert!(text.contains("22.677165 0 0 2.834646 0 0 cm"));
    let stamp = export::pdf_physical(&raster, 63_500, 33_900).unwrap();
    let text = String::from_utf8_lossy(&stamp);
    assert!(text.contains("/MediaBox [0 0 180.000000 96.094488]"));
    assert!(export::pdf_physical(&raster, 0, 1_000).is_err());
}
#[test]
fn embedded_ttf_is_shaped_and_rasterized_deterministically() {
    // ttf-parser's AGPL-compatible 400-byte demo font, embedded to keep the test hermetic.
    let source = DOC
        .replace("\"text\":\"MB 42\",", "\"text\":\"A\",\"fontResource\":\"demo-font\",")
        .replace(
            "\"resources\":[]",
            &format!("\"resources\":[{{\"id\":\"demo-font\",\"mediaType\":\"font/ttf\",\"sha256\":\"cb40a3b0aed56dbd2465355ff5ac53ea5e6b567877132844d8f780fd600bdade\",\"dataBase64\":\"{DEMO_FONT}\"}}]"),
        );
    let document = Document::from_json(&source).unwrap();
    let first = render::render(&document, Default::default()).unwrap();
    let second = render::render(&document, Default::default()).unwrap();
    assert_eq!(first, second);
}
#[test]
fn embedded_fonts_implement_every_overflow_mode() {
    let base = DOC
        .replace(
            "\"text\":\"MB 42\",",
            "\"text\":\"A A A A\",\"fontResource\":\"demo-font\",",
        )
        .replace("\"width\":18000,\"height\":6000", "\"width\":5000,\"height\":6000")
        .replace(
            "\"resources\":[]",
            &format!("\"resources\":[{{\"id\":\"demo-font\",\"mediaType\":\"font/ttf\",\"sha256\":\"cb40a3b0aed56dbd2465355ff5ac53ea5e6b567877132844d8f780fd600bdade\",\"dataBase64\":\"{DEMO_FONT}\"}}]"),
        );
    let mut rendered = Vec::new();
    for mode in [
        "no-wrap",
        "word-wrap",
        "clip",
        "shrink-to-fit",
        "auto-height",
    ] {
        let source = base.replace("\"overflow\":\"clip\"", &format!("\"overflow\":\"{mode}\""));
        let document = Document::from_json(&source).unwrap();
        let first = render::render(&document, Default::default()).unwrap();
        assert_eq!(
            first,
            render::render(&document, Default::default()).unwrap()
        );
        rendered.push(first);
    }
    assert_ne!(rendered[0], rendered[1], "word wrapping must change layout");
    assert_ne!(
        rendered[2], rendered[3],
        "shrink-to-fit must change glyph size"
    );
    assert_ne!(
        rendered[2], rendered[4],
        "auto-height must retain wrapped lines"
    );
}
#[test]
fn cloned_zones_repeat_source_zone_elements() {
    let source = r#"{
      "version":4,"name":"clone zones",
      "media":{"width":20000,"height":10000,"unit":"micrometre","dpi":254,"orientation":"landscape","printableBounds":{"x":0,"y":0,"width":20000,"height":10000},"shape":"rectangle","zones":[{"id":"source","bounds":{"x":0,"y":0,"width":10000,"height":10000}},{"id":"copy","bounds":{"x":10000,"y":0,"width":10000,"height":10000},"cloneOf":"source"}]},
      "coordinateSystem":{"unit":"micrometre","origin":"top-left","rounding":"half-away-from-zero"},
      "elements":[{"type":"rectangle","id":"mark","transform":{"x":1000,"y":1000,"width":3000,"height":3000},"zOrder":0,"constraints":{"zone":"source"},"strokeWidth":100,"fill":true}],
      "resources":[],"fields":[],"extensions":{}
    }"#;
    let document = Document::from_json(source).unwrap();
    let raster = render::render(&document, Default::default()).unwrap();
    assert_eq!(raster.pixels[20 * raster.width as usize + 20], 1);
    assert_eq!(raster.pixels[20 * raster.width as usize + 120], 1);
}

#[test]
fn measurement_expands_clone_instances_in_root_coordinates() {
    let source = r#"{
      "version":4,"name":"measure clones",
      "media":{"width":20000,"height":10000,"unit":"micrometre","dpi":254,"orientation":"landscape","printableBounds":{"x":0,"y":0,"width":20000,"height":10000},"shape":"rectangle","zones":[{"id":"source","bounds":{"x":0,"y":0,"width":10000,"height":10000}},{"id":"copy","bounds":{"x":10000,"y":0,"width":10000,"height":10000},"cloneOf":"source"}]},
      "coordinateSystem":{"unit":"micrometre","origin":"top-left","rounding":"half-away-from-zero"},
      "elements":[{"type":"rectangle","id":"mark","transform":{"x":1000,"y":2000,"width":3000,"height":3000},"zOrder":0,"constraints":{"zone":"source"},"strokeWidth":100,"fill":true}],
      "resources":[],"fields":[],"extensions":{}
    }"#;
    let document = Document::from_json(source).unwrap();
    let measured = render::measure_with_limits(&document, &Default::default()).unwrap();
    assert_eq!(measured.elements.len(), 2);
    assert_eq!(measured.elements[0].instance_id, "mark@source");
    assert_eq!(measured.elements[1].instance_id, "mark@copy");
    assert!(measured.elements[0].bounds.x < 2_000);
    assert!(measured.elements[1].bounds.x >= 10_000);
    assert!(measured.content_bounds.unwrap().width >= 13_000);
}

#[test]
fn measurement_uses_auto_height_layout_beyond_the_authored_cut_line() {
    let source = r#"{"version":4,"name":"auto height","media":{"width":20000,"height":10000,"unit":"micrometre","dpi":254,"orientation":"portrait","printableBounds":{"x":0,"y":0,"width":20000,"height":10000},"shape":"rectangle","continuous":true},"coordinateSystem":{"unit":"micrometre","origin":"top-left","rounding":"half-away-from-zero"},"elements":[{"type":"text","id":"text","transform":{"x":1000,"y":1000,"width":5000,"height":1000},"zOrder":0,"text":"one two three four five six seven eight nine ten eleven twelve","fontSize":2500,"horizontalAlign":"left","verticalAlign":"top","overflow":"auto-height"}],"resources":[],"fields":[],"extensions":{}}"#;
    let document = Document::from_json(source).unwrap();
    let measured = render::measure_with_limits(&document, &Default::default()).unwrap();
    let bounds = measured.content_bounds.unwrap();
    assert!(bounds.y + bounds.height > document.media.height);
    assert_eq!(measured.layout_version, render::LAYOUT_VERSION);
}

#[test]
fn measurement_includes_rotation_and_stroke_in_physical_bounds() {
    let document = rotation_document(
        r#"{"type":"rectangle","id":"mark","transform":{"x":2000,"y":2000,"width":4000,"height":1000,"rotationMillidegrees":45000},"zOrder":0,"strokeWidth":500,"fill":false}"#,
    );
    let bounds = render::measure_with_limits(&document, &Default::default())
        .unwrap()
        .content_bounds
        .unwrap();
    assert!(bounds.height > 1_000);
    assert!(bounds.width > 3_000);
}
#[test]
fn group_visibility_and_zone_constraints_apply_to_children() {
    let hidden = rotation_document(
        r#"{"type":"group","id":"group","transform":{"x":0,"y":0,"width":10000,"height":10000},"zOrder":0,"visible":false,"children":["mark"]},{"type":"rectangle","id":"mark","transform":{"x":1000,"y":1000,"width":3000,"height":3000},"zOrder":1,"groupId":"group","strokeWidth":100,"fill":true}"#,
    );
    assert!(
        !render::render(&hidden, Default::default())
            .unwrap()
            .pixels
            .contains(&1)
    );

    let zoned = Document::from_json(
        r#"{"version":4,"name":"group zone","media":{"width":20000,"height":10000,"unit":"micrometre","dpi":254,"orientation":"landscape","printableBounds":{"x":0,"y":0,"width":20000,"height":10000},"shape":"rectangle","zones":[{"id":"source","bounds":{"x":0,"y":0,"width":10000,"height":10000}},{"id":"copy","bounds":{"x":10000,"y":0,"width":10000,"height":10000},"cloneOf":"source"}]},"coordinateSystem":{"unit":"micrometre","origin":"top-left","rounding":"half-away-from-zero"},"elements":[{"type":"group","id":"group","transform":{"x":0,"y":0,"width":10000,"height":10000},"zOrder":0,"constraints":{"zone":"source"},"children":["mark"]},{"type":"rectangle","id":"mark","transform":{"x":1000,"y":1000,"width":3000,"height":3000},"zOrder":1,"groupId":"group","strokeWidth":100,"fill":true}],"resources":[],"fields":[],"extensions":{}}"#,
    )
    .unwrap();
    let raster = render::render(&zoned, Default::default()).unwrap();
    assert_eq!(raster.pixels[20 * raster.width as usize + 20], 1);
    assert_eq!(raster.pixels[20 * raster.width as usize + 120], 1);
}
fn rotation_document(elements: &str) -> Document {
    Document::from_json(&format!(
        r#"{{"version":4,"name":"rotation","media":{{"width":10000,"height":10000,"unit":"micrometre","dpi":254,"orientation":"portrait","printableBounds":{{"x":0,"y":0,"width":10000,"height":10000}},"shape":"rectangle"}},"coordinateSystem":{{"unit":"micrometre","origin":"top-left","rounding":"half-away-from-zero"}},"elements":[{elements}],"resources":[],"fields":[],"extensions":{{}}}}"#
    ))
    .unwrap()
}
#[test]
fn arbitrary_element_rotation_is_deterministic() {
    let document = rotation_document(
        r#"{"type":"rectangle","id":"mark","transform":{"x":2000,"y":2000,"width":4000,"height":1000,"rotationMillidegrees":45000},"zOrder":0,"strokeWidth":100,"fill":true}"#,
    );
    let first = render::render(&document, Default::default()).unwrap();
    let second = render::render(&document, Default::default()).unwrap();
    assert_eq!(first, second);
    assert_eq!(first.pixels[25 * 100 + 40], 1);
    assert_eq!(first.pixels[20 * 100 + 20], 0);
}
#[test]
fn affine_group_rotation_matches_flattened_transform() {
    let grouped = rotation_document(
        r#"{"type":"group","id":"group","transform":{"x":5000,"y":2000,"width":4000,"height":4000,"rotationMillidegrees":90000},"zOrder":0,"children":["mark"]},{"type":"rectangle","id":"mark","transform":{"x":0,"y":1000,"width":2000,"height":1000},"zOrder":1,"groupId":"group","strokeWidth":100,"fill":true}"#,
    );
    let flattened = rotation_document(
        r#"{"type":"rectangle","id":"mark","transform":{"x":6500,"y":2500,"width":2000,"height":1000,"rotationMillidegrees":90000},"zOrder":0,"strokeWidth":100,"fill":true}"#,
    );
    assert_eq!(
        render::render(&grouped, Default::default()).unwrap(),
        render::render(&flattened, Default::default()).unwrap()
    );
}
/// A document's head raster as the print path composes it since the head
/// fitting left the renderer: the render with the default options, packed
/// as the page that crosses to the printer side, then fitted to the head
/// with the document's media.
fn head_raster(document: &Document, printer: &capabilities::PrinterDefinition) -> protocol::Raster {
    let raster = render::render(document, Default::default()).unwrap();
    let packed = PackedMonoRaster::try_new(
        raster.width,
        raster.height,
        raster.pack_msb().unwrap(),
        u64::MAX,
    )
    .unwrap();
    let media = page::MediaSpec {
        width_um: document.media.width,
        height_um: document.media.height,
        continuous: document.media.continuous,
    };
    page::fit_to_head(&packed.unpack(), printer, &media, &PlanLimits::default()).unwrap()
}
#[test]
fn render_to_printer_raster_is_plan_ready() {
    let d = Document::from_json(DOC).unwrap();
    let p = capabilities::by_id("m03").unwrap();
    let r = head_raster(&d, &p);
    assert_eq!(r.width_bytes, 54);
    assert_eq!(r.data.len(), 54 * r.height as usize);
    protocol::plan(&p, &r, &Default::default()).unwrap();
}

#[test]
fn brother_continuous_roll_uses_its_printable_strip_without_shortening_the_label() {
    let document = Document::from_json(
        r#"{
          "version":4,"name":"62 x 60 continuous",
          "media":{"width":62000,"height":60000,"unit":"micrometre","dpi":300,
            "orientation":"portrait","printableBounds":{"x":0,"y":0,"width":62000,"height":60000},
            "shape":"rectangle","continuous":true},
          "coordinateSystem":{"unit":"micrometre","origin":"top-left","rounding":"half-away-from-zero"},
          "elements":[{"type":"rectangle","id":"fill","transform":{"x":0,"y":0,"width":62000,"height":60000},
            "zOrder":0,"strokeWidth":100,"fill":true}],
          "resources":[],"fields":[],"extensions":{}
        }"#,
    )
    .unwrap();
    let printer = capabilities::by_id("ql-1100").unwrap();
    let raster = head_raster(&document, &printer);

    // 60 mm remains 709 rows at 300 dpi. The 62 mm DK roll's 696-dot
    // printable strip starts at head dot 544 (1296 - 696 - 56).
    assert_eq!((raster.width_bytes, raster.height), (162, 709));
    let black = |x: usize, y: usize| {
        let byte = raster.data[y * usize::from(raster.width_bytes) + x / 8];
        byte & (0x80 >> (x % 8)) != 0
    };
    assert!(!black(543, 354));
    assert!(black(544, 354));
    assert!(black(1239, 354));
    assert!(!black(1240, 354));
}
#[test]
fn code128_is_supported() {
    let source = DOC.replace("\"code39\"", "\"code128\"");
    let d = Document::from_json(&source).unwrap();
    assert!(render::render(&d, Default::default()).is_ok())
}
#[test]
fn image_inversion_is_non_destructive_and_element_scoped() {
    let base = r#"{"version":4,"name":"invert","media":{"width":10000,"height":10000,"unit":"micrometre","dpi":254,"orientation":"portrait","printableBounds":{"x":0,"y":0,"width":10000,"height":10000},"shape":"rectangle"},"coordinateSystem":{"unit":"micrometre","origin":"top-left","rounding":"half-away-from-zero"},"elements":[{"type":"image","id":"picture","transform":{"x":1000,"y":1000,"width":8000,"height":8000},"zOrder":0,"resource":"png"}],"resources":[{"id":"png","mediaType":"image/png","sha256":"431ced6916a2a21a156e38701afe55bbd7f88969fbbfc56d7fe099d47f265460","dataBase64":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="}],"fields":[],"extensions":{}}"#;
    let normal = Document::from_json(base).unwrap();
    let inverted = Document::from_json(&base.replace(
        r#""extensions":{}"#,
        r#""extensions":{"makersbrain.render:images":{"picture":{"invert":true}}}"#,
    ))
    .unwrap();
    let normal_raster = render::render(&normal, Default::default()).unwrap();
    let inverted_raster = render::render(&inverted, Default::default()).unwrap();
    assert_ne!(normal_raster, inverted_raster);
    assert_eq!(
        normal.resources[0].data_base64,
        inverted.resources[0].data_base64
    );
}
#[test]
fn retail_barcode_check_digits_are_enforced() {
    for (kind, data) in [("ean13", "4006381333931"), ("upc-a", "036000291452")] {
        let source = DOC
            .replace("\"code39\"", &format!("\"{kind}\""))
            .replace("MB-42", data);
        let d = Document::from_json(&source).unwrap();
        assert!(render::render(&d, Default::default()).is_ok());
    }
    let bad = DOC
        .replace("\"code39\"", "\"ean13\"")
        .replace("MB-42", "4006381333930");
    assert!(render::render(&Document::from_json(&bad).unwrap(), Default::default()).is_err())
}

/// Wraps an sfnt font in an uncompressed WOFF1 container, so the decoder can be exercised without a fixture file.
fn woff1(sfnt: &[u8]) -> Vec<u8> {
    let tables = u16::from_be_bytes([sfnt[4], sfnt[5]]) as usize;
    let mut directory = Vec::new();
    let mut body = Vec::new();
    let header_length = 44 + tables * 20;
    for index in 0..tables {
        let entry = &sfnt[12 + index * 16..12 + index * 16 + 16];
        let offset = u32::from_be_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
        let length = u32::from_be_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
        directory.extend_from_slice(&entry[0..4]);
        directory.extend_from_slice(&((header_length + body.len()) as u32).to_be_bytes());
        directory.extend_from_slice(&(length as u32).to_be_bytes());
        directory.extend_from_slice(&(length as u32).to_be_bytes());
        directory.extend_from_slice(&entry[4..8]);
        body.extend_from_slice(&sfnt[offset..offset + length]);
        body.resize(body.len().div_ceil(4) * 4, 0);
    }
    let mut out = Vec::from(*b"wOFF");
    out.extend_from_slice(&sfnt[0..4]);
    out.extend_from_slice(&((header_length + body.len()) as u32).to_be_bytes());
    out.extend_from_slice(&(tables as u16).to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&(sfnt.len() as u32).to_be_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&[0; 20]);
    out.extend_from_slice(&directory);
    out.extend_from_slice(&body);
    out
}

#[test]
fn a_web_face_renders_the_same_as_the_sfnt_it_wraps() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use sha2::{Digest, Sha256};
    let document = |data: &str, media: &str| {
        let hash = format!("{:x}", Sha256::digest(STANDARD.decode(data).unwrap()));
        Document::from_json(
            &DOC.replace("\"text\":\"MB 42\",", "\"text\":\"A\",\"fontResource\":\"demo-font\",")
                .replace(
                    "\"resources\":[]",
                    &format!(
                        "\"resources\":[{{\"id\":\"demo-font\",\"mediaType\":\"{media}\",\"sha256\":\"{hash}\",\"dataBase64\":\"{data}\"}}]"
                    ),
                ),
        )
        .unwrap()
    };
    let sfnt = STANDARD.decode(DEMO_FONT).unwrap();
    let wrapped = STANDARD.encode(woff1(&sfnt));
    let from_ttf = render::render(&document(DEMO_FONT, "font/ttf"), Default::default()).unwrap();
    let from_woff = render::render(&document(&wrapped, "font/woff"), Default::default()).unwrap();
    assert_eq!(from_ttf, from_woff);
    let corrupt = STANDARD.encode([b"wOF2".as_slice(), &[0; 32]].concat());
    assert!(render::render(&document(&corrupt, "font/woff2"), Default::default()).is_err());
}
