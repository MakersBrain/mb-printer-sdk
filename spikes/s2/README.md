<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->

# Spike S2: text layout

Evidence for the decision record `docs/spikes/s2-text-layout.md` in mb-studio. A standalone
cargo workspace, not part of the SDK build.

- `textlayout/`: one crate, three engines behind features (`parley`, `cosmic`, `rb` =
  rustybuzz + unicode-linebreak + our greedy breaker). Input: v6-shaped text frames as JSON;
  output: line breaks and glyph positions in micrometres. A raw C ABI for wasm (`src/ffi.rs`).
- `outputs/`: native tool. `lines`, `bench`, `pdf` (krilla, glyphs at the engine's positions),
  `thermal` (1-bit raster from the same positions), `sdk5` (today's SDK v5 line breaking).
- `web/`: Chromium harness. `corpus.mjs` builds `data/` from the v6 draft fixtures,
  `run.mjs lines|drift|bench` drives headless Chromium with CDP CPU throttling,
  `compare-lines.mjs` compares line breaks, `three-outputs.mjs` compares canvas, PDF and thermal.

```sh
S=path:$HOME/projects-caddy/nix-dev-shells
nix develop --no-write-lock-file "$S/default" -c ./build-wasm.sh
nix develop --no-write-lock-file "$S/default" -c cargo reapi -- build --release -p s2-outputs
cd web && nix develop --no-write-lock-file "$S/web" -c bash -c 'npm ci && node corpus.mjs <mb-studio>/docs/v6-schema/fixtures ../data'
nix develop --no-write-lock-file "$S/web" -c node run.mjs lines
nix develop --no-write-lock-file "$S/web" -c node compare-lines.mjs
S2_ENGINES=parley:svgpiece,parley:svgframe,parley:canvas,html nix develop --no-write-lock-file "$S/web" -c node run.mjs bench 1 4 6
```
