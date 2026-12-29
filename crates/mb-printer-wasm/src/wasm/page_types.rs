// SPDX-License-Identifier: AGPL-3.0-or-later
//! The TypeScript types of the pages that `plan` takes, as the Studio
//! module's `renderMonoPage` (`@makersbrain/studio-sdk`) returns them, and
//! of the pages and raster settings that `prepare` takes (story E4-20).
//! They are declared here and not in `bindings.rs`, whose
//! `#[wasm_bindgen]` items are all exported functions
//! (`tests/engine_api.rs` reads them).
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

/** How grey levels become dots, as the Studio v6 schema names the algorithms (`$defs/dither`). */
export type Dither = "auto" | "threshold" | "bayer" | "floyd-steinberg" | "atkinson";

/**
 * How the colour and grey pages of `prepare` become dots: an output profile's `raster` in the Studio v6 schema. A
 * member left out takes the schema's default, `"auto"` and 128. `threshold`, a whole number from 0 to 255, is read by
 * `"threshold"` alone: a dot wherever the grey is below it.
 */
export interface RasterSettings {
    dither?: Dither;
    threshold?: number;
}

/**
 * An area of a colour or grey page that dithers with its own settings: an image whose `rasterHint` differs from the
 * output's `raster`. The rectangle is in whole dots from the page's top-left corner, and the part of it outside the
 * page is ignored. A setting left out is the call's.
 */
export interface RasterRegion {
    x: number;
    y: number;
    width: number;
    height: number;
    dither?: Dither;
    threshold?: number;
}

/**
 * A rendered page, one grey level per dot, 0 black to 255 white, rows top to bottom, with its dpi, the media it was
 * rendered for and the regions that dither with their own settings, in order.
 */
export interface GreyPage {
    kind: "grey";
    width: number;
    height: number;
    dpi: number;
    pixels: Uint8Array;
    media: PageMedia;
    regions?: RasterRegion[];
}

/**
 * A rendered page in colour: sRGB with straight alpha, four bytes per dot, rows top to bottom (as `ImageData`), with
 * its dpi, the media it was rendered for and the regions that dither with their own settings, in order. It prints as
 * its grey over white paper.
 */
export interface RgbaPage {
    kind: "rgba";
    width: number;
    height: number;
    dpi: number;
    pixels: Uint8Array;
    media: PageMedia;
    regions?: RasterRegion[];
}

/** A page `prepare` takes. */
export type PrinterPage = RgbaPage | GreyPage | MonoPage;
"#;
