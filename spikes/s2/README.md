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

Phone gate (2026-12-27): `web/run-phone.mjs` runs the same bench in a real Chrome over CDP, and `phone-run.sh`
drives it on an Android phone through adb (wireless debugging), five runs at 1x, 2x and 4x CPU throttling, with the
viewport set to the desktop runs' 1600 x 1200 at scale 1. Results: `data/phone-pixel9pro-<run>.json`,
`data/phone-runs.txt` (the battery level and temperature around each run) and `data/phone-summary.txt`.

```sh
ADB_DEVICE=<host:port> nix develop --no-write-lock-file "$S/android" -c ./phone-run.sh
```

Soft hyphen fix (2026-12-27, record follow-up 1): engine `parley-shy` is parley at the head of
linebender/parley#999 (a git dependency on the commit), with the same wrapper code but without the
wrapper's own hyphen; `parley` stays 0.14.0 with the wrapper's hyphen, `parley-raw` is 0.14.0 with
no hyphen at all (the baseline). `s2-outputs shy` is the soft-hyphen check: every frame with a soft
hyphen (`soft-hyphens` from the stress set and `data/frames-shy.json`) at 28 to 42 mm in four
alignments and three font sets; output in `data/shy-check.txt`. `s2-outputs diff <a> <b>
<frames.json>` compares two engines glyph by glyph (`data/shy-diff.txt`). `parley-827` is
linebender/parley#827 for comparison. Sizes in `data/shy-wasm-size.txt`, native timings in
`data/shy-native-bench.txt`, the 4x bench in `data/shybench-*.json` and its summary, and a one-line
change that removes #999's narrow-box overrun in `data/shy-firstopp.txt`.

```sh
nix shell nixpkgs#python3Packages.fonttools -c ./fonts/subset-nohyphen.sh   # faces without U+2010 / U+002D
(cd web && nix develop --no-write-lock-file "$S/web" -c node shy-corpus.mjs ../data)
nix develop --no-write-lock-file "$S/default" -c cargo reapi -- build --release -p s2-outputs
./target/release/s2-outputs shy parley parley-shy parley-827 > data/shy-check.txt
./target/release/s2-outputs shy --widths 8,80,0.25 parley-shy parley-827 > data/shy-check-wide.txt
for s in fixtures stress 200 keystroke; do ./target/release/s2-outputs diff parley-raw parley-shy data/frames-$s.json; done
S2_WASM_NAMES="baseline parley parley-shy" nix develop --no-write-lock-file "$S/default" -c ./build-wasm.sh
S2_PORT=47331 S2_TAG=shybench-1 S2_ENGINES=parley:svgpiece,parley-shy:svgpiece nix develop --no-write-lock-file "$S/web" -c node run.mjs bench 4
```
