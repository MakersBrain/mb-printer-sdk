// SPDX-License-Identifier: AGPL-3.0-or-later
//! `raster::prepare` turns colour, grey and one-bit pages into the packed
//! one-bit pages a plan prints (story E4-20): a colour page through its grey
//! over white paper, a grey page dithered with the output's raster settings,
//! and each region with its own settings inside its rectangle only.
use mb_printer_core::page::MediaSpec;
use mb_printer_core::raster::{
    Dither, DitherAlgorithm, GrayRaster, MonoRaster, PackedMonoRaster, PageForm, PrepareError,
    PrinterPage, RasterError, RasterRegion, RasterSettings, RgbaRaster, grey_of, grey_over_white,
    prepare, prepare_page,
};

const MEDIA: MediaSpec = MediaSpec {
    width_um: 10_000,
    height_um: 6_000,
    continuous: false,
};

/// A grey raster that sweeps from black to white across its rows, with
/// noise, so that every algorithm sets and clears dots.
fn sample(width: u32, height: u32, seed: u32) -> GrayRaster {
    let mut state = seed;
    let mut pixels = Vec::new();
    for _ in 0..height {
        for x in 0..width {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let sweep = x * 255 / (width - 1).max(1);
            pixels.push((sweep + (state >> 24) % 49).saturating_sub(24).min(255) as u8);
        }
    }
    GrayRaster {
        width,
        height,
        pixels,
    }
}

fn grey_page(raster: GrayRaster, regions: Vec<RasterRegion>) -> PrinterPage {
    PrinterPage {
        form: PageForm::Grey { raster, regions },
        dpi: 203,
        media: MEDIA,
    }
}

fn settings(dither: DitherAlgorithm, threshold: u8) -> RasterSettings {
    RasterSettings { dither, threshold }
}

/// Every setting the schema can give: each algorithm, and the threshold at
/// its ends and in between.
fn every_setting() -> Vec<RasterSettings> {
    let mut all: Vec<RasterSettings> = [
        DitherAlgorithm::Auto,
        DitherAlgorithm::Bayer,
        DitherAlgorithm::FloydSteinberg,
        DitherAlgorithm::Atkinson,
    ]
    .into_iter()
    .map(|dither| settings(dither, 128))
    .collect();
    for threshold in [0, 1, 64, 128, 200, 255] {
        all.push(settings(DitherAlgorithm::Threshold, threshold));
    }
    all
}

fn region(x: i64, y: i64, width: u32, height: u32, dither: DitherAlgorithm) -> RasterRegion {
    RasterRegion {
        x,
        y,
        width,
        height,
        dither: Some(dither),
        threshold: None,
    }
}

/// The settings read the schema's names as v5's renderer reads them
/// (`options_for_document`): `bayer` is the 4 x 4 matrix, and only
/// `threshold` reads the threshold.
#[test]
fn settings_read_the_schema_names_as_v5_does() {
    let read = |json: &str| serde_json::from_str::<RasterSettings>(json).map(RasterSettings::mode);
    assert_eq!(read("{}").unwrap(), Dither::Auto);
    assert_eq!(RasterSettings::default().mode(), Dither::Auto);
    assert_eq!(RasterSettings::default().threshold, 128);
    assert_eq!(
        read(r#"{"dither":"auto","threshold":3}"#).unwrap(),
        Dither::Auto
    );
    assert_eq!(
        read(r#"{"dither":"threshold"}"#).unwrap(),
        Dither::Threshold(128)
    );
    assert_eq!(
        read(r#"{"dither":"threshold","threshold":200}"#).unwrap(),
        Dither::Threshold(200)
    );
    assert_eq!(read(r#"{"dither":"bayer"}"#).unwrap(), Dither::Bayer4);
    assert_eq!(
        read(r#"{"dither":"floyd-steinberg","threshold":0}"#).unwrap(),
        Dither::FloydSteinberg
    );
    assert_eq!(read(r#"{"dither":"atkinson"}"#).unwrap(), Dither::Atkinson);
    for refused in [
        r#"{"dither":"bayer2"}"#,
        r#"{"dither":"Floyd-Steinberg"}"#,
        r#"{"threshold":256}"#,
        r#"{"threshold":-1}"#,
        r#"{"threshold":12.5}"#,
        r#"{"invert":true}"#,
        r#"{"dither":null}"#,
    ] {
        assert!(read(refused).is_err(), "{refused}");
    }
    let hint: RasterRegion =
        serde_json::from_str(r#"{"x":-2,"y":3,"width":4,"height":5,"threshold":90}"#).unwrap();
    assert_eq!(
        hint.settings(settings(DitherAlgorithm::Threshold, 128)),
        settings(DitherAlgorithm::Threshold, 90)
    );
    assert_eq!(
        hint.settings(settings(DitherAlgorithm::Atkinson, 128))
            .mode(),
        Dither::Atkinson
    );
    assert!(
        serde_json::from_str::<RasterRegion>(r#"{"x":0,"y":0,"width":-1,"height":1}"#).is_err()
    );
    assert!(
        serde_json::from_str::<RasterRegion>(r#"{"x":0,"y":0,"width":1,"height":1,"invert":true}"#)
            .is_err()
    );
    // A hint's setting is left out or given, never null, as in the schema.
    for refused in [
        r#"{"x":0,"y":0,"width":1,"height":1,"dither":null}"#,
        r#"{"x":0,"y":0,"width":1,"height":1,"threshold":null}"#,
    ] {
        assert!(
            serde_json::from_str::<RasterRegion>(refused).is_err(),
            "{refused}"
        );
    }
    let bare: RasterRegion = serde_json::from_str(r#"{"x":0,"y":0,"width":1,"height":1}"#).unwrap();
    assert_eq!((bare.dither, bare.threshold), (None, None));
    assert_eq!(
        serde_json::to_string(&bare).unwrap(),
        r#"{"x":0,"y":0,"width":1,"height":1}"#
    );
}

/// The dots a region dithers are the part of its rectangle on the page.
#[test]
fn a_region_dithers_the_dots_of_its_rectangle_on_the_page() {
    let dots = |x, y, width, height| {
        region(x, y, width, height, DitherAlgorithm::Atkinson).dots_on(40, 30)
    };
    assert_eq!(dots(0, 0, 40, 30), 1_200);
    assert_eq!(dots(-1, -1, 42, 32), 1_200);
    assert_eq!(dots(-7, 20, 30, 50), 23 * 10);
    assert_eq!(dots(39, 29, 5, 5), 1);
    for outside in [(40, 0, 5, 5), (0, 30, 5, 5), (-5, 0, 5, 30), (3, 3, 0, 10)] {
        let (x, y, width, height) = outside;
        assert_eq!(dots(x, y, width, height), 0, "{outside:?}");
    }
    assert_eq!(dots(i64::MIN, i64::MIN, u32::MAX, u32::MAX), 0);
    assert_eq!(
        region(0, -5, u32::MAX, u32::MAX, DitherAlgorithm::Bayer).dots_on(u32::MAX, u32::MAX),
        u64::from(u32::MAX) * (u64::from(u32::MAX) - 5)
    );
}

/// A grey page without regions gives the dots `GrayRaster::dither` gives
/// for its setting, packed: the dots v5 prints for its grey page and its
/// document's setting, whose copy of the dithering mb-studio-sdk holds to
/// this one.
#[test]
fn a_grey_page_without_regions_dithers_as_the_raster_does() {
    for (width, height, seed) in [(37, 23, 1), (64, 5, 2), (1, 9, 3), (9, 1, 4), (240, 160, 5)] {
        let raster = sample(width, height, seed);
        for setting in every_setting() {
            let prepared = prepare_page(&grey_page(raster.clone(), Vec::new()), setting).unwrap();
            let dots = raster.dither(setting.mode()).unwrap();
            assert_eq!(
                prepared.raster,
                PackedMonoRaster::from_mono(&dots, u64::MAX).unwrap(),
                "{width}x{height} {setting:?}"
            );
            assert_eq!((prepared.dpi, prepared.media), (203, MEDIA));
            assert_eq!(raster.dither_regions(setting, &[]).unwrap(), dots);
        }
    }
}

/// The dots that differ between two rasters of the same size.
fn changed(before: &MonoRaster, after: &MonoRaster) -> Vec<(u32, u32)> {
    let width = before.width;
    before
        .pixels
        .iter()
        .zip(&after.pixels)
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(index, _)| (index as u32 % width, index as u32 / width))
        .collect()
}

/// A region's dithering changes no dot outside its rectangle, for every
/// page setting and every region setting, and inside it gives the region's
/// own dots: an ordered matrix or a threshold as across the whole page, an
/// error diffusion as the rectangle dithered on its own.
#[test]
fn a_region_dithers_inside_its_rectangle_only() {
    let raster = sample(53, 41, 7);
    let (x, y, width, height) = (9_u32, 6_u32, 21_u32, 17_u32);
    let inside = |(dx, dy): (u32, u32)| dx >= x && dx < x + width && dy >= y && dy < y + height;
    let mut crop = Vec::new();
    for row in y..y + height {
        let start = (row * raster.width + x) as usize;
        crop.extend_from_slice(&raster.pixels[start..start + width as usize]);
    }
    let crop = GrayRaster {
        width,
        height,
        pixels: crop,
    };
    let mut moved = 0;
    for page in every_setting() {
        let before = raster.dither(page.mode()).unwrap();
        for own in every_setting() {
            let hint = RasterRegion {
                dither: Some(own.dither),
                threshold: Some(own.threshold),
                ..region(i64::from(x), i64::from(y), width, height, own.dither)
            };
            let after = raster.dither_regions(page, &[hint]).unwrap();
            let outside: Vec<_> = changed(&before, &after)
                .into_iter()
                .filter(|&dot| !inside(dot))
                .collect();
            assert!(outside.is_empty(), "{page:?} {own:?}: {outside:?}");
            let expected = match own.mode() {
                Dither::FloydSteinberg | Dither::Atkinson => crop.dither(own.mode()).unwrap(),
                mode => {
                    let whole = raster.dither(mode).unwrap();
                    let mut dots = Vec::new();
                    for row in y..y + height {
                        let start = (row * raster.width + x) as usize;
                        dots.extend_from_slice(&whole.pixels[start..start + width as usize]);
                    }
                    MonoRaster {
                        width,
                        height,
                        pixels: dots,
                    }
                }
            };
            for row in 0..height {
                let start = ((y + row) * raster.width + x) as usize;
                let own_row = (row * width) as usize;
                assert_eq!(
                    after.pixels[start..start + width as usize],
                    expected.pixels[own_row..own_row + width as usize],
                    "{page:?} {own:?} row {row}"
                );
            }
            moved += usize::from(after != before);
        }
    }
    assert!(moved > 50, "regions changed {moved} pages");
}

/// A region is clipped to the page; one outside it, or of no area, changes
/// nothing; overlapping regions dither in order, each over the dots before
/// it; a region's setting left out is the page's.
#[test]
fn regions_are_clipped_and_dither_in_order() {
    let raster = sample(40, 30, 11);
    let page = settings(DitherAlgorithm::Threshold, 128);
    let before = raster.dither(page.mode()).unwrap();
    for nothing in [
        region(40, 0, 5, 5, DitherAlgorithm::Atkinson),
        region(0, 30, 5, 5, DitherAlgorithm::Atkinson),
        region(-5, 0, 5, 30, DitherAlgorithm::Atkinson),
        region(0, -30, 40, 30, DitherAlgorithm::Atkinson),
        region(3, 3, 0, 10, DitherAlgorithm::Atkinson),
        region(3, 3, 10, 0, DitherAlgorithm::Atkinson),
        region(
            i64::MIN,
            i64::MIN,
            u32::MAX,
            u32::MAX,
            DitherAlgorithm::Atkinson,
        ),
        region(
            i64::MAX,
            i64::MAX,
            u32::MAX,
            u32::MAX,
            DitherAlgorithm::Atkinson,
        ),
        RasterRegion {
            dither: None,
            ..region(2, 2, 20, 20, DitherAlgorithm::Auto)
        },
    ] {
        assert_eq!(
            raster.dither_regions(page, &[nothing]).unwrap(),
            before,
            "{nothing:?}"
        );
    }
    // A region over the page's edges dithers the part on the page, as the
    // same rectangle clipped by hand does.
    let over = region(-7, 20, 30, 50, DitherAlgorithm::FloydSteinberg);
    let clipped = region(0, 20, 23, 10, DitherAlgorithm::FloydSteinberg);
    let edges = raster.dither_regions(page, &[over]).unwrap();
    assert_ne!(edges, before);
    assert_eq!(edges, raster.dither_regions(page, &[clipped]).unwrap());
    // A region over the whole page dithers the page in its own setting.
    let covering = region(-1, -1, 42, 32, DitherAlgorithm::Bayer);
    assert_eq!(
        raster.dither_regions(page, &[covering]).unwrap(),
        raster.dither(Dither::Bayer4).unwrap()
    );
    // Two overlapping regions: the second wins where they overlap.
    let first = region(0, 0, 25, 25, DitherAlgorithm::Atkinson);
    let second = region(15, 15, 25, 15, DitherAlgorithm::Bayer);
    let both = raster.dither_regions(page, &[first, second]).unwrap();
    let only_second = raster.dither_regions(page, &[second]).unwrap();
    let only_first = raster.dither_regions(page, &[first]).unwrap();
    for y in 0..30 {
        for x in 0..40 {
            let index = (y * 40 + x) as usize;
            let expected = if (15..40).contains(&x) && (15..30).contains(&y) {
                only_second.pixels[index]
            } else {
                only_first.pixels[index]
            };
            assert_eq!(both.pixels[index], expected, "({x}, {y})");
        }
    }
}

/// The grey conversion is v5's `rec709_luma`, truncated, and translucent
/// colour goes over white paper by v5's integer rule.
#[test]
fn colours_print_as_their_grey_over_white() {
    for (rgb, grey) in [
        ([0, 0, 0], 0),
        ([255, 255, 255], 255),
        ([255, 0, 0], 54),
        ([0, 255, 0], 182),
        ([0, 0, 255], 18),
        ([255, 255, 0], 236),
        ([0, 255, 255], 200),
        ([255, 0, 255], 72),
        ([128, 128, 128], 128),
        ([12, 200, 99], 152),
    ] {
        assert_eq!(grey_of(rgb[0], rgb[1], rgb[2]), grey, "{rgb:?}");
        assert_eq!(
            grey_over_white(rgb[0], rgb[1], rgb[2], 255),
            grey,
            "{rgb:?}"
        );
        assert_eq!(grey_over_white(rgb[0], rgb[1], rgb[2], 0), 255, "{rgb:?}");
    }
    for value in 0..=255 {
        assert_eq!(grey_of(value, value, value), value);
    }
    // Half-transparent black is (0 * 128 + 255 * 127 + 127) / 255.
    assert_eq!(grey_over_white(0, 0, 0, 128), 127);
    assert_eq!(grey_over_white(255, 0, 0, 51), 215);
    for alpha in 0..=255 {
        for (red, green, blue) in [(0, 0, 0), (255, 0, 0), (40, 90, 200)] {
            let grey = u32::from(grey_of(red, green, blue));
            let opacity = u32::from(alpha);
            let expected = (grey * opacity + 255 * (255 - opacity) + 127) / 255;
            assert_eq!(
                u32::from(grey_over_white(red, green, blue, alpha)),
                expected
            );
        }
    }
}

/// A colour page prepares as the grey page of its pixels over white, with
/// its regions.
#[test]
fn a_colour_page_prepares_as_its_grey() {
    let (width, height) = (48_u32, 32_u32);
    let mut rgba = Vec::new();
    for y in 0..height {
        for x in 0..width {
            rgba.extend([
                (x * 5) as u8,
                (y * 8) as u8,
                ((x + y) * 3) as u8,
                ((x * y) % 256) as u8,
            ]);
        }
    }
    let colour = RgbaRaster::from_pixels(width, height, rgba.clone(), u64::MAX).unwrap();
    let grey = colour.to_grey().unwrap();
    assert_eq!(
        grey.pixels,
        rgba.as_chunks::<4>()
            .0
            .iter()
            .map(|&[red, green, blue, alpha]| grey_over_white(red, green, blue, alpha))
            .collect::<Vec<_>>()
    );
    let regions = vec![region(4, 4, 20, 12, DitherAlgorithm::Atkinson)];
    for setting in every_setting() {
        let page = PrinterPage {
            form: PageForm::Rgba {
                raster: colour.clone(),
                regions: regions.clone(),
            },
            dpi: 300,
            media: MEDIA,
        };
        assert_eq!(
            prepare_page(&page, setting).unwrap(),
            prepare_page(
                &PrinterPage {
                    dpi: 300,
                    ..grey_page(grey.clone(), regions.clone())
                },
                setting
            )
            .unwrap(),
            "{setting:?}"
        );
    }
}

/// A one-bit page is kept as it is, the pages keep their order, dpi and
/// media, and a page whose pixels do not match its size is refused with its
/// index.
#[test]
fn prepare_keeps_one_bit_pages_and_refuses_a_wrong_size() {
    let mono = PackedMonoRaster::try_new(10, 2, vec![0xff, 0xc0, 0x00, 0x40], u64::MAX).unwrap();
    let pages = vec![
        PrinterPage {
            form: PageForm::Mono(mono.clone()),
            dpi: 300,
            media: MEDIA,
        },
        grey_page(sample(10, 2, 3), Vec::new()),
    ];
    let prepared = prepare(&pages, RasterSettings::default()).unwrap();
    assert_eq!(prepared.len(), 2);
    assert_eq!(prepared[0].raster, mono);
    assert_eq!(prepared[0].dpi, 300);
    assert_eq!(prepared[1].dpi, 203);
    let short = grey_page(
        GrayRaster {
            width: 10,
            height: 2,
            pixels: vec![0; 19],
        },
        Vec::new(),
    );
    assert_eq!(
        prepare(&[pages[0].clone(), short], RasterSettings::default()),
        Err(PrepareError {
            page: 1,
            source: RasterError::Length,
        })
    );
    let colour = PrinterPage {
        form: PageForm::Rgba {
            raster: RgbaRaster {
                width: 2,
                height: 2,
                pixels: vec![0; 15],
            },
            regions: Vec::new(),
        },
        dpi: 203,
        media: MEDIA,
    };
    assert_eq!(
        prepare_page(&colour, RasterSettings::default()),
        Err(RasterError::Length)
    );
    assert_eq!(
        RgbaRaster::from_pixels(2, 2, vec![0; 16], 3),
        Err(RasterError::Dimensions)
    );
    assert_eq!(
        GrayRaster::from_pixels(0, 2, Vec::new(), u64::MAX),
        Err(RasterError::Dimensions)
    );
    assert_eq!(
        GrayRaster::from_pixels(2, 2, vec![0; 5], u64::MAX),
        Err(RasterError::Length)
    );
    assert!(prepare(&[], RasterSettings::default()).unwrap().is_empty());
    assert_eq!(
        PrepareError {
            page: 3,
            source: RasterError::Length
        }
        .to_string(),
        "page 3: pixel buffer has the wrong length"
    );
}
