// SPDX-License-Identifier: AGPL-3.0-or-later
//! The TypeScript types of the pages that `renderMonoPage` returns and the
//! printer module's `plan` takes, as the printer module declares them. They
//! are declared here and not in `bindings.rs`, whose `#[wasm_bindgen]` items
//! are all exported functions (`tests/engine_api.rs` reads them).
use wasm_bindgen::prelude::*;

#[wasm_bindgen(typescript_custom_section)]
const PAGE_TYPES: &str = r#"
/** The media a page was rendered for, in micrometres; a continuous roll's height is the length to feed. */
export interface PageMedia {
    widthUm: number;
    heightUm: number;
    continuous: boolean;
}

/**
 * A rendered page, one bit per dot, 1 for a printed dot, packed most significant bit first, each row padded to
 * whole bytes, with its dpi and the media it was rendered for.
 */
export interface MonoPage {
    kind: "mono";
    width: number;
    height: number;
    dpi: number;
    pixels: Uint8Array;
    media: PageMedia;
}
"#;
