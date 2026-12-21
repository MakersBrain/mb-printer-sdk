<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->

# Spike S4: krilla or pdf-writer

Evidence for `mb-studio/docs/spikes/s4-pdf-backend.md`. Not product code. A standalone cargo
workspace, outside the SDK workspace.

- `common/`: the scene both backends draw (two A5 pages with 3 mm bleed: gradient band, text in
  DejaVu Sans, a JPEG, a PNG with alpha, `CutContour` cut lines on paper and over the photo and
  the gradient), naive line breaking into positioned glyphs, the X5 `fsType` check, and the C
  ABI both cdylibs export for WASM.
- `with-krilla/`: krilla 0.8.2 (`raster-images` only). Bins: `s4-krilla`, `krilla-pdfa3`
  (PDF/A-3b validator), `krilla-x5` (embed a restricted font anyway). Text is outlined whenever
  fsType forbids embedding or subsetting, since krilla always subsets. Feature `pdf`: place
  page 1 of an extra PDF over page 1 with `draw_pdf_page`. Feature `overprint`: only builds in
  `krilla-op/`.
- `with-pdf-writer/`: pdf-writer 0.16.0 with subsetter (static fonts), miniz_oxide, png,
  xmp-writer. Writes a PDF/X-4 style OutputIntent, XMP and overprinting cut lines. Bin
  `cut-layer`: page 1's overprinting cut lines alone, for krilla to place.
- `krilla-op/`: a separate workspace that builds `with-krilla` with `overprint` against krilla
  0.8.2 plus `patches/krilla-0.8.2-overprint.diff`, which `tools/patch-krilla.sh` applies into
  `vendor/`.
- `baseline/`: the same scene and ABI with no PDF backend, to read WASM deltas.
- `inputs/`: test images, the sRGB profile from krilla and a small `.mbs` package built from the
  v6 leaflet fixture by `tools/make_package.py`.
- `evidence/`: the logs and PDFs the decision record cites.

Commands, from this folder. Poppler and MuPDF come from `nix shell`, not the media shell.

```sh
nix develop --no-write-lock-file "path:$HOME/projects-caddy/nix-dev-shells/default" -c tools/run-native.sh
nix shell nixpkgs#poppler-utils nixpkgs#mupdf nixpkgs#qpdf nixpkgs#ghostscript nixpkgs#imagemagick -c tools/check.sh
nix develop --no-write-lock-file "path:$HOME/projects-caddy/nix-dev-shells/media" -c tools/overprint.sh krilla pdf-writer krilla-op krilla-placed-cut
nix shell nixpkgs#verapdf -c verapdf --flavour 3b --format text out/krilla-pdfa3.pdf
nix shell --impure --expr 'with import <nixpkgs> {}; python3.withPackages (p: [p.pypdfium2 p.pillow])' -c python3 -I tools/pdfium_check.py out/krilla.pdf out/pdf-writer.pdf
nix develop --no-write-lock-file "path:$HOME/projects-caddy/nix-dev-shells/default" -c bash -c 'tools/wasm-build.sh && tools/wasm-sizes.sh'
nix shell nixpkgs#twiggy -c twiggy top -n 1000000 --format csv out/wasm/s4_krilla.release-names.raw.wasm > out/twiggy-s4_krilla.csv
nix develop --no-write-lock-file "path:$HOME/projects-caddy/nix-dev-shells/default" -c python3 -I tools/by_crate.py out/twiggy-s4_krilla.csv
nix develop --no-write-lock-file "path:$HOME/projects-caddy/nix-dev-shells/default" -c tools/compile-times.sh   # ONLY_WASM=1: wasm set only
nix develop --no-write-lock-file "path:$HOME/projects-caddy/nix-dev-shells/default" -c tools/incremental-times.sh
```
