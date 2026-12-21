<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->

# Spike S4: krilla or pdf-writer

Evidence for `mb-studio/docs/spikes/s4-pdf-backend.md`. Not product code. A standalone cargo
workspace, outside the SDK workspace.

- `common/`: the scene both backends draw (two A5 pages with 3 mm bleed: gradient band, text in
  DejaVu Sans, a JPEG, a PNG with alpha, `CutContour` cut lines), naive line breaking into
  positioned glyphs, the X5 `fsType` check, and the C ABI both cdylibs export for WASM.
- `with-krilla/`: krilla 0.8.2 (`raster-images` only). Bins: `s4-krilla`, `krilla-pdfa3`
  (PDF/A-3b validator), `krilla-x5` (embed a restricted font anyway).
- `with-pdf-writer/`: pdf-writer 0.16.0 with subsetter (static fonts), miniz_oxide, png,
  xmp-writer. Writes a PDF/X-4 style OutputIntent, XMP and overprinting cut lines.
- `baseline/`: the same scene and ABI with no PDF backend, to read WASM deltas.
- `inputs/`: test images, the sRGB profile from krilla and a small `.mbs` package built from the
  v6 leaflet fixture by `tools/make_package.py`.

Commands (from this folder):

```sh
nix develop --no-write-lock-file "path:$HOME/projects-caddy/nix-dev-shells/default" -c bash -c \
  'cargo reapi -- build --release -p s4-krilla --bins && cargo reapi -- build --release -p s4-pdf-writer --bins && tools/run-native.sh release'
nix shell nixpkgs#poppler-utils nixpkgs#mupdf nixpkgs#qpdf nixpkgs#ghostscript nixpkgs#imagemagick -c tools/check.sh
nix develop --no-write-lock-file "path:$HOME/projects-caddy/nix-dev-shells/media" -c tools/overprint.sh krilla pdf-writer
nix develop --no-write-lock-file "path:$HOME/projects-caddy/nix-dev-shells/default" -c bash -c 'tools/wasm-build.sh && tools/wasm-sizes.sh'
nix develop --no-write-lock-file "path:$HOME/projects-caddy/nix-dev-shells/default" -c tools/compile-times.sh
```
