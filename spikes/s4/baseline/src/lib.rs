// SPDX-License-Identifier: AGPL-3.0-or-later
//! Spike S4 baseline: the same FFI, layout and scene with no PDF backend, so the WASM size of each
//! backend can be read as (backend build) minus (this build).

s4_common::export_ffi!(generate);

pub fn generate(inputs: &s4_common::Inputs) -> Result<Vec<u8>, String> {
    let pages = s4_common::scene(inputs.font)?;
    let mut sum: u32 = 0;
    for page in &pages {
        for item in &page.items {
            if let s4_common::Item::Text(line) = item {
                sum = line.glyphs.iter().fold(sum, |s, g| s.wrapping_add(g.id as u32 + g.advance as u32));
            }
        }
    }
    let mut out = inputs.package.to_vec();
    out.extend_from_slice(&sum.to_le_bytes());
    Ok(out)
}
