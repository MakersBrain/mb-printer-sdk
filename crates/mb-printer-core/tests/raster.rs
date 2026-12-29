// SPDX-License-Identifier: AGPL-3.0-or-later
use mb_printer_core::raster::{Dither, Fit, GrayRaster, Rotation};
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

/// Grey rasters that sweep from black to white across each row, with noise,
/// in sizes that leave a part byte at the end of a row and a single row or
/// column, so that every mode sets and clears dots and the error diffusions
/// reach every edge.
fn samples() -> Vec<GrayRaster> {
    let mut state = 0x2545_f491_u32;
    [(37, 23), (64, 5), (1, 19), (19, 1), (8, 8)]
        .into_iter()
        .map(|(width, height)| {
            let mut pixels = Vec::new();
            for _ in 0..height {
                for x in 0..width {
                    state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    let sweep = if width == 1 {
                        128
                    } else {
                        x * 255 / (width - 1)
                    };
                    let noise = (state >> 24) % 49;
                    pixels.push((sweep + noise).saturating_sub(24).min(255) as u8);
                }
            }
            GrayRaster {
                width,
                height,
                pixels,
            }
        })
        .collect()
}

/// The dots of each mode, pinned as the SHA-256 of every sample's one byte
/// per dot, in order: the dithering of story E2-12, which mb-studio-sdk's
/// `tests/dither_copies.rs` holds equal to the v5 copy. Story E4-20 moves the
/// modes into one function for a page and its regions; these dots must not
/// move with it.
#[test]
fn every_mode_dithers_the_samples_to_the_same_dots() {
    use sha2::{Digest, Sha256};
    let expected = [
        (
            Dither::Auto,
            "506c0bdc86693b760a4ce305841a3641c97a5c105ab9acafe971bbadd204d9bd",
        ),
        (
            Dither::Threshold(1),
            "7e3c136ed8e82d2e986be8b4661528e01ed4e966f3e82dbed6fa68afed3125d5",
        ),
        (
            Dither::Threshold(128),
            "3d503fb69d65bca05db1029d5d1a17ca106ff1e42635fbaf4e9b35957ecca16d",
        ),
        (
            Dither::Threshold(200),
            "243708b1860ab818fd81b94f13abab0ea544d546c06d33381c382fc1b613bd00",
        ),
        (
            Dither::Threshold(255),
            "042ef90f89c2c524a1ed549bebbc29720294f5d753633cc1e928949535fa1c19",
        ),
        (
            Dither::Bayer2,
            "488a228edb66947d2e4dfc87a57b14d3ee487b4d0a11a5e83a376ee0ac969fb2",
        ),
        (
            Dither::Bayer4,
            "506c0bdc86693b760a4ce305841a3641c97a5c105ab9acafe971bbadd204d9bd",
        ),
        (
            Dither::FloydSteinberg,
            "2233772530ff92107b73e4de314ff4f5f06aedb57cee5e2b9d459a0ed2cb8fa4",
        ),
        (
            Dither::Atkinson,
            "fadaaecef8dc0447f7589d98953c01ec7c5610db9d8eb2720c752be26c2bbf9d",
        ),
    ];
    let samples = samples();
    let mut problems = Vec::new();
    for (mode, sha256) in expected {
        let mut digest = Sha256::new();
        for sample in &samples {
            let dots = sample.dither(mode).unwrap();
            assert_eq!((dots.width, dots.height), (sample.width, sample.height));
            digest.update(&dots.pixels);
        }
        let actual = format!("{:x}", digest.finalize());
        if actual != sha256 {
            problems.push(format!("(Dither::{mode:?}, \"{actual}\"),"));
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}
