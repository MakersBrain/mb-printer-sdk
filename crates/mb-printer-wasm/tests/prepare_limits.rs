// SPDX-License-Identifier: AGPL-3.0-or-later
//! The caps of a `prepare` call (story E4-20), on both sides of each:
//! `prepare_pages` checks them before any page is dithered
//! (`check_prepare`), and the bindings check the page count, the pixel bytes
//! and the region count again before they copy what passes a cap out of
//! JavaScript. `fixtures/printer-errors.json` has a case of each refusal;
//! the calls at a cap, which JavaScript would have to allocate, are here.
use mb_printer_core::page::MediaSpec;
use mb_printer_core::raster::{
    DitherAlgorithm, GrayRaster, PackedMonoRaster, PageForm, PrinterPage, RasterRegion,
    RasterSettings,
};
use mb_printer_wasm::{ErrorCode, PREPARE_INPUT_BYTES, PREPARE_MAX_REGIONS, PrinterError};

const MEDIA: MediaSpec = MediaSpec {
    width_um: 10_000,
    height_um: 10_000,
    continuous: false,
};

fn grey(width: u32, height: u32, regions: Vec<RasterRegion>) -> PrinterPage {
    PrinterPage {
        form: PageForm::Grey {
            raster: GrayRaster {
                width,
                height,
                pixels: vec![128; (width * height) as usize],
            },
            regions,
        },
        dpi: 203,
        media: MEDIA,
    }
}

fn mono(width: u32, height: u32) -> PrinterPage {
    let bytes = vec![0; width.div_ceil(8) as usize * height as usize];
    PrinterPage {
        form: PageForm::Mono(PackedMonoRaster::try_new(width, height, bytes, u64::MAX).unwrap()),
        dpi: 203,
        media: MEDIA,
    }
}

fn region(x: i64, y: i64, width: u32, height: u32) -> RasterRegion {
    RasterRegion {
        x,
        y,
        width,
        height,
        dither: Some(DitherAlgorithm::FloydSteinberg),
        threshold: None,
    }
}

fn prepare(pages: &[PrinterPage]) -> Result<usize, PrinterError> {
    mb_printer_wasm::prepare_pages(pages, RasterSettings::default()).map(|pages| pages.len())
}

/// The code, text and details of a refusal.
fn refused(pages: &[PrinterPage]) -> (ErrorCode, String, Option<u32>, Option<&'static str>) {
    let error = prepare(pages).expect_err("the call was accepted");
    let details = *error.details();
    (
        error.code(),
        error.text().to_owned(),
        details.page,
        details.field,
    )
}

#[test]
fn a_call_takes_as_many_pages_as_a_batch_job() {
    let pages = vec![grey(1, 1, Vec::new()); 1_000];
    assert_eq!(prepare(&pages).unwrap(), 1_000);
    let pages = vec![grey(1, 1, Vec::new()); 1_001];
    assert_eq!(
        refused(&pages),
        (
            ErrorCode::PreparePagesTooLarge,
            "more pages than one call prepares".into(),
            None,
            None
        )
    );
}

/// 128 MiB of pixels in one call, on mono pages, which prepare without
/// dithering: ten pages of 100 million dots and one of the rest.
#[test]
fn a_call_takes_128_mib_of_pixels() {
    assert_eq!(PREPARE_INPUT_BYTES, 128 * 1024 * 1024);
    let mut pages = vec![mono(10_000, 10_000); 10];
    let rest = PREPARE_INPUT_BYTES - 10 * 12_500_000;
    assert_eq!(rest % 64, 0);
    pages.push(mono(512, (rest / 64) as u32));
    assert_eq!(prepare(&pages).unwrap(), 11);
    pages.push(mono(8, 1));
    assert_eq!(
        refused(&pages),
        (
            ErrorCode::PreparePagesTooLarge,
            "pages to prepare exceed processing limit".into(),
            None,
            None
        )
    );
}

#[test]
fn a_page_holds_at_most_the_page_pixels() {
    assert_eq!(prepare(&[mono(10_000, 10_000)]).unwrap(), 1);
    assert_eq!(
        refused(&[mono(8, 1), mono(10_008, 10_000)]),
        (
            ErrorCode::PrepareInvalidPage,
            "page 1 to prepare: raster dimensions overflow or exceed the configured limit".into(),
            Some(1),
            None
        )
    );
}

#[test]
fn a_call_takes_10_000_regions_on_its_pages_together() {
    assert_eq!(PREPARE_MAX_REGIONS, 10_000);
    let dots = |count| vec![region(0, 0, 1, 1); count];
    assert_eq!(prepare(&[grey(100, 100, dots(10_000))]).unwrap(), 1);
    let over = (
        ErrorCode::PreparePagesTooLarge,
        "more regions than one call prepares".to_owned(),
        Some(0),
        Some("/regions"),
    );
    assert_eq!(refused(&[grey(100, 100, dots(10_001))]), over);
    let two = [grey(100, 100, dots(5_000)), grey(100, 100, dots(5_000))];
    assert_eq!(prepare(&two).unwrap(), 2);
    let two = [grey(100, 100, dots(5_000)), grey(100, 100, dots(5_001))];
    assert_eq!(refused(&two), (over.0, over.1, Some(1), Some("/regions")));
}

/// The regions of a call dither at most the dots of its grey and colour
/// pages together plus those of the largest: twice the page for a call of
/// one page. A region's dots are the part of its rectangle on its page.
#[test]
fn the_regions_dither_at_most_the_pages_and_one_more() {
    let over = |page| {
        (
            ErrorCode::PreparePagesTooLarge,
            "regions cover more dots than one call prepares".to_owned(),
            Some(page),
            Some("/regions"),
        )
    };
    let whole = region(0, 0, 10, 10);
    assert_eq!(prepare(&[grey(10, 10, vec![whole; 2])]).unwrap(), 1);
    let page = grey(10, 10, vec![whole, whole, region(9, 9, 1, 1)]);
    assert_eq!(refused(&[page]), over(0));
    // Only the part on the page counts.
    let beyond = region(-5, -5, 100, 100);
    assert_eq!(prepare(&[grey(10, 10, vec![beyond, beyond])]).unwrap(), 1);
    let outside = region(10, 0, 1_000, 1_000);
    assert_eq!(
        prepare(&[grey(10, 10, vec![whole, whole, outside])]).unwrap(),
        1
    );
    // Two pages of 100 and 400 dots: 900 dots of regions, wherever they are.
    let small = || grey(10, 10, vec![whole]);
    let large = |extra: Vec<RasterRegion>| {
        let mut regions = vec![region(0, 0, 20, 20); 2];
        regions.extend(extra);
        grey(20, 20, regions)
    };
    assert_eq!(prepare(&[small(), large(Vec::new())]).unwrap(), 2);
    assert_eq!(
        refused(&[small(), large(vec![region(0, 0, 1, 1)])]),
        over(1)
    );
    // A mono page is not dithered and adds nothing.
    let refusal = refused(&[mono(800, 800), grey(10, 10, vec![whole; 3])]);
    assert_eq!(refusal, over(1));
}
