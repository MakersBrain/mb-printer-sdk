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
