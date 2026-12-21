# SPDX-License-Identifier: AGPL-3.0-or-later
"""Aggregate `twiggy top -f csv` rows by the first crate named in each item.

Usage: python3 by-crate.py twiggy-top.csv [rows]
"""
import csv
import re
import sys
from collections import Counter

GROUPS = {
    "resvg": "resvg/usvg/tiny-skia (SVG)", "usvg": "resvg/usvg/tiny-skia (SVG)",
    "tiny_skia": "resvg/usvg/tiny-skia (SVG)", "tiny_skia_path": "resvg/usvg/tiny-skia (SVG)",
    "svgtypes": "resvg/usvg/tiny-skia (SVG)", "roxmltree": "resvg/usvg/tiny-skia (SVG)",
    "simplecss": "resvg/usvg/tiny-skia (SVG)", "fontdb": "resvg/usvg/tiny-skia (SVG)",
    "kurbo": "vello/kurbo/peniko (hayro raster)", "vello_cpu": "vello/kurbo/peniko (hayro raster)",
    "vello_common": "vello/kurbo/peniko (hayro raster)", "peniko": "vello/kurbo/peniko (hayro raster)",
    "fearless_simd": "vello/kurbo/peniko (hayro raster)",
    "zune_jpeg": "image codecs", "zune_core": "image codecs", "png": "image codecs", "image": "image codecs",
    "image_webp": "image codecs", "jpeg_decoder": "image codecs", "fdeflate": "image codecs", "gif": "image codecs",
    "miniz_oxide": "deflate/inflate/brotli", "flate2": "deflate/inflate/brotli", "zune_inflate": "deflate/inflate/brotli",
    "brotli_decompressor": "deflate/inflate/brotli", "lzokay_native": "lzo (brother)",
    "skrifa": "font parsing (skrifa/read-fonts/ttf-parser)", "read_fonts": "font parsing (skrifa/read-fonts/ttf-parser)",
    "ttf_parser": "font parsing (skrifa/read-fonts/ttf-parser)", "font_types": "font parsing (skrifa/read-fonts/ttf-parser)",
    "rustybuzz": "shaping (rustybuzz + unicode tables)", "unicode_bidi_mirroring": "shaping (rustybuzz + unicode tables)",
    "unicode_ccc": "shaping (rustybuzz + unicode tables)", "unicode_properties": "shaping (rustybuzz + unicode tables)",
    "unicode_script": "shaping (rustybuzz + unicode tables)",
    "fontdue": "fontdue", "wuff": "wuff (WOFF)", "moxcms": "moxcms (colour)",
    "serde_json": "serde/serde_json", "serde": "serde/serde_json", "serde_core": "serde/serde_json",
    "core": "std/core/alloc", "alloc": "std/core/alloc", "std": "std/core/alloc", "dlmalloc": "std/core/alloc",
    "compiler_builtins": "std/core/alloc", "hashbrown": "std/core/alloc",
    "js_sys": "wasm-bindgen glue", "wasm_bindgen": "wasm-bindgen glue", "wasm_bindgen_futures": "wasm-bindgen glue",
    "web_sys": "wasm-bindgen glue",
    "qrcode": "barcodes (qrcode/barcoders)", "barcoders": "barcodes (qrcode/barcoders)",
}

rows = list(csv.DictReader(open(sys.argv[1])))
total = sum(int(r["ShallowSize"]) for r in rows)
counts = Counter()
for r in rows:
    name, size = r["Name"], int(r["ShallowSize"])
    if name.startswith("data segment"):
        key = "data segment " + name.split('"')[1]
    elif name.startswith('"') or "custom section" in name or "subsection" in name:
        key = "custom: " + name.strip('"')
    else:
        m = re.search(r"([a-z_][a-z0-9_]*)\[[0-9a-f]+\]", name)
        crate = m.group(1) if m else "(unattributed: types, tables, glue)"
        if crate.startswith("hayro"):
            key = "hayro (PDF import)"
        elif crate.startswith("mb_printer"):
            key = crate
        else:
            key = GROUPS.get(crate, crate)
    counts[key] += size
print(f"total {total}")
for key, size in counts.most_common(int(sys.argv[2]) if len(sys.argv) > 2 else 30):
    print(f"{size:>10} {100 * size / total:5.1f}%  {key}")
