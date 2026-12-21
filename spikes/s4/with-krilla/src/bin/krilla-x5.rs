// SPDX-License-Identifier: AGPL-3.0-or-later
//! X5 probe: embed the font without the engine's fsType check, with and without PDF/A-3b.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let read = |p: &str| std::fs::read(p).unwrap();
    let (font, jpeg, png, pkg, icc) = (read(&a[1]), read(&a[2]), read(&a[3]), read(&a[4]), read(&a[5]));
    let inputs = s4_common::Inputs { font: &font, jpeg: &jpeg, png: &png, package: &pkg, icc_srgb: &icc, extra: &[] };
    for pdfa3 in [false, true] {
        match s4_krilla::generate_opts(&inputs, pdfa3, true) {
            Ok(pdf) => println!("pdfa3={pdfa3}: krilla embedded the font, {} bytes, no error", pdf.len()),
            Err(e) => println!("pdfa3={pdfa3}: krilla refused: {}", &e[..e.len().min(300)]),
        }
    }
}
