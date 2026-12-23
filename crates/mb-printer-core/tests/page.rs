// SPDX-License-Identifier: AGPL-3.0-or-later
//! The head fitting on the printer side, from pages alone: every page of
//! `fixtures/protocol/page-plans.json` (story E2-02) fitted to its printer's
//! head gives the head raster the editor's print path records for it.
use base64::Engine as _;
use mb_printer_core::{
    capabilities,
    limits::PlanLimits,
    page::{self, MediaSpec, PageError},
    raster::{MonoRaster, PackedMonoRaster},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
struct File {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    model: String,
    pages: Vec<Page>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    document: String,
    dpi: u16,
    media: MediaSpec,
    raster: Raster,
    head: Head,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Raster {
    width: u32,
    height: u32,
    sha256: String,
    packed_msb_base64: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Head {
    #[serde(rename_all = "camelCase")]
    Done {
        width_bytes: u16,
        height: u32,
        sha256: String,
    },
    Failed {
        error: String,
    },
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn cases() -> Vec<Case> {
    let file: File =
        serde_json::from_str(include_str!("../fixtures/protocol/page-plans.json")).unwrap();
    file.cases
}

fn packed(raster: &Raster) -> PackedMonoRaster {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&raster.packed_msb_base64)
        .unwrap();
    assert_eq!(sha256(&bytes), raster.sha256);
    PackedMonoRaster::try_new(raster.width, raster.height, bytes, u64::MAX).unwrap()
}

/// The text the editor's print path gives for a head fitting error, as
/// `render::render_for_printer` maps it.
fn print_path_text(error: &PageError) -> String {
    match error {
        PageError::MediaDependentHeadWidth => format!("unsupported resource element: {error}"),
        PageError::InvalidPage | PageError::TooLarge => "canvas is too large".into(),
        _ => unreachable!("a new PageError needs its print path text"),
    }
}

#[test]
fn every_recorded_page_fits_to_its_recorded_head_raster() {
    let mut fitted = 0;
    let mut refused = 0;
    for case in cases() {
        let printer = capabilities::by_id(&case.model).unwrap();
        for recorded in &case.pages {
            let what = format!("{} / {}", case.name, recorded.document);
            let page = page::Page {
                raster: packed(&recorded.raster),
                dpi: recorded.dpi,
                media: recorded.media,
            };
            // The fitting does not read the dpi: a 203 dpi page goes to the
            // 300 dpi M02 Pro unscaled, as the editor prints it today.
            let result = page::fit_to_head(
                &page.raster.unpack(),
                &printer,
                &page.media,
                &PlanLimits::default(),
            );
            match (&recorded.head, result) {
                (
                    Head::Done {
                        width_bytes,
                        height,
                        sha256: hash,
                    },
                    Ok(raster),
                ) => {
                    assert_eq!(raster.width_bytes, *width_bytes, "{what}");
                    assert_eq!(raster.height, *height, "{what}");
                    assert_eq!(sha256(&raster.data), *hash, "{what}");
                    fitted += 1;
                }
                (Head::Failed { error }, Err(actual)) => {
                    assert_eq!(print_path_text(&actual), *error, "{what}");
                    refused += 1;
                }
                (Head::Done { .. }, Err(error)) => panic!("{what}: refused with {error}"),
                (Head::Failed { error }, Ok(_)) => panic!("{what}: fitted, recorded {error}"),
            }
        }
    }
    // Twelve cases, two of them batches of two pages; the D-series head
    // depends on the media.
    assert_eq!((fitted, refused), (13, 1));
}

#[test]
fn unpack_gives_back_the_rows_pack_msb_packed() {
    for case in cases() {
        for recorded in &case.pages {
            let packed = packed(&recorded.raster);
            let mono = packed.unpack();
            assert_eq!((mono.width, mono.height), (packed.width(), packed.height()));
            mono.validate().unwrap();
            assert_eq!(mono.pack_msb().unwrap(), packed.bytes(), "{}", case.name);
        }
    }
    // The padding bits at the end of a row are not pixels.
    let padded = PackedMonoRaster::try_new(3, 2, vec![0b1011_1111, 0b0100_0001], 6).unwrap();
    assert_eq!(padded.unpack().pixels, [1, 0, 1, 0, 1, 0]);
}

#[test]
fn the_page_limits_bound_the_fitted_page() {
    let printer = capabilities::by_id("m110").unwrap();
    let media = MediaSpec {
        width_um: 30_000,
        height_um: 20_000,
        continuous: false,
    };
    let page = MonoRaster::try_new(240, 160, u64::MAX).unwrap();
    let head = u64::from(printer.width_px().unwrap()) * 160;
    let within = PlanLimits {
        max_page_pixels: head,
        max_total_pixels: head,
        ..PlanLimits::default()
    };
    assert!(page::fit_to_head(&page, &printer, &media, &within).is_ok());
    for limits in [
        PlanLimits {
            max_page_pixels: head - 1,
            ..within
        },
        PlanLimits {
            max_total_pixels: head - 1,
            ..within
        },
    ] {
        assert_eq!(
            page::fit_to_head(&page, &printer, &media, &limits).err(),
            Some(PageError::TooLarge)
        );
    }
}

#[test]
fn a_page_wider_than_the_head_is_too_large() {
    // The M110's head is 48 bytes, 384 dots, and it has no printable strip
    // to resample into, so a page wider than 384 dots cannot be placed on it.
    let printer = capabilities::by_id("m110").unwrap();
    assert_eq!(printer.width_px(), Some(384));
    let media = MediaSpec {
        width_um: 50_000,
        height_um: 20_000,
        continuous: false,
    };
    for width in [385, 400] {
        let page = MonoRaster::try_new(width, 160, u64::MAX).unwrap();
        assert_eq!(
            page::fit_to_head(&page, &printer, &media, &PlanLimits::default()).err(),
            Some(PageError::TooLarge),
            "{width} dots"
        );
    }
    let page = MonoRaster::try_new(384, 160, u64::MAX).unwrap();
    let head = page::fit_to_head(&page, &printer, &media, &PlanLimits::default()).unwrap();
    assert_eq!((head.width_bytes, head.height), (48, 160));
}

#[test]
fn a_page_whose_pixels_do_not_match_its_size_is_refused() {
    let printer = capabilities::by_id("m110").unwrap();
    let media = MediaSpec {
        width_um: 30_000,
        height_um: 20_000,
        continuous: false,
    };
    let short = MonoRaster {
        width: 240,
        height: 160,
        pixels: vec![0; 240 * 159],
    };
    let grey = MonoRaster {
        width: 2,
        height: 1,
        pixels: vec![0, 2],
    };
    for page in [short, grey] {
        assert_eq!(
            page::fit_to_head(&page, &printer, &media, &PlanLimits::default()).err(),
            Some(PageError::InvalidPage)
        );
    }
}

#[test]
fn media_spec_reads_the_media_of_page_plans_json() {
    let media: MediaSpec =
        serde_json::from_str(r#"{"widthUm":61500,"heightUm":29500,"continuous":false}"#).unwrap();
    assert_eq!(
        media,
        MediaSpec {
            width_um: 61_500,
            height_um: 29_500,
            continuous: false,
        }
    );
    assert!(
        serde_json::from_str::<MediaSpec>(
            r#"{"widthUm":1,"heightUm":1,"continuous":false,"dpi":203}"#
        )
        .is_err()
    );
}

/// The modules that move out of this crate with the document code.
const DOCUMENT_MODULES: [&str; 11] = [
    "document",
    "template",
    "materialize",
    "render",
    "export",
    "resources",
    "sheet",
    "laposte",
    "pdf_import",
    "importer",
    "schema_types_generated",
];

#[test]
fn page_rs_imports_no_document_module() {
    let source = include_str!("../src/page.rs");
    for module in DOCUMENT_MODULES {
        for path in [format!("crate::{module}"), format!("super::{module}")] {
            assert!(!source.contains(&path), "page.rs names {path}");
        }
    }
    // Every name of every `use crate::` statement, nested groups included.
    let mut rest = source;
    while let Some(start) = rest.find("use crate::") {
        let statement = &rest[start..];
        let end = statement.find(';').expect("a use statement ends");
        for name in statement[..end].split(|c: char| !(c.is_alphanumeric() || c == '_')) {
            assert!(!DOCUMENT_MODULES.contains(&name), "page.rs imports {name}");
        }
        rest = &statement[end..];
    }
}
