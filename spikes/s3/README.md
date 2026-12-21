<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->

# Spike S3: render WASM size and start-up

Evidence for `docs/spikes/s3-wasm-size.md` in mb-studio. Spike code only: the
cargo features below exist on branch `spike/s3-wasm-size` and nowhere else.

## Variants

`crates/mb-printer-wasm` gets spike features that gate each `#[wasm_bindgen]`
export (`tools/gate-bindings.py` inserted the gates). The linker then drops
whatever the kept exports do not reach. `full` (default) is the shipped module.

| Feature | Exports kept |
| --- | --- |
| `full` | all 31 (the shipped module) |
| `v-render` | model, templates, materialise, render, PDF/PNG export, sheets, PDF and La Poste import; no printers or transports |
| `v-render-noimport` | `v-render` without `normalizePdf` and `extractLaPostePdf` (hayro) |
| `v-inline` | `evaluateTemplate*` and `measureDocument` (today's measure rasterises) |
| `v-text` | `evaluateTemplate*` and `spikeMeasureText` (rustybuzz shaping and wrapping, no raster) |
| `v-eval` | `evaluateTemplate*` |
| `v-printer` | capabilities, media, protocol and status plans, IPP, `executePlan` |
| `add-krilla`, `add-pdf-writer` | S4's scene through each backend (`s4-copy/`, from S4 commit `2ad01b0`) |
| `add-jsonschema` | jsonschema 0.33, `default-features = false`, validating against the v5 schema |
| `add-parley` | one paragraph through parley 0.14 (S2's choice), `spikeParleyLayout` |

## Commands

From the worktree root, in the `default` dev shell:

    sh spikes/s3/build-variants.sh [features ...]   # shipped profile, then LTO (cdylib only)
    (cd spikes/s3 && sh sizes.sh)                     # out/sizes.tsv
    nix shell nixpkgs#twiggy -c twiggy top -n 100000 -f csv out/<build>/pkg/mb_printer_wasm_bg.wasm > top.csv
    python3 -I spikes/s3/tools/by-crate.py top.csv 25

From `spikes/s3/bench`, in the `web` dev shell, with `CHROMIUM_PATH` set to the
Playwright headless shell and `BENCH_TMP` to a scratch folder:

    node server.mjs 4317 &
    LINGER_MS=5000 node run.mjs 4317 5 1,4 full-shipped,v-text-shipped full-shipped > results.jsonl
    PAGE_QUERY='&compile=worker' node run.mjs 4317 5 1,4 full-text-shipped,v-text-shipped
    node cache-probe.mjs 4317 full-shipped 4 400 [sw]
    node summarize.mjs results.jsonl

Other switches: `PAGE_QUERY='&compile=worker&warm=1'` has the worker compile the
module, instantiate it and make the inline call once before posting it;
`HEAT=N` repeats the first call N times in the cold session; `VALIDATORS=1` on
the server adds Last-Modified and ETag; `CHROMIUM_ARGS` passes extra switches.
For the builds, `PROFILES=lto` rebuilds only the LTO builds, `EXTRA_CONFIG`
adds cargo `--config` flags to them and `SUFFIX` to their folder name (the
parley `opt-level = 3` builds use `SUFFIX=-parley-o3`). The `*-lto-oz` bench
folders are an LTO build's glue with its `opt-Oz.wasm` as the module.

A `+` in the query string reads as a space, so the benched builds with add-ons
are renamed: `full-text-shipped` is `full+v-text-shipped`, `inline-parley-shipped`
is `v-eval+add-parley-shipped` and `full-parley-shipped` is
`full+add-parley+add-krilla-shipped`.

## Results

`results/`: sizes (`sizes.tsv`, `by-crate.txt`, `full-shipped-sections.txt`),
start-up (`startup*.jsonl`, `startup-summary.tsv`), the code cache probes, the
main-thread gap during compile, and the page versus worker compile runs
(`inline-*.jsonl`, `inline-hosts.txt`, `parley-*.jsonl`, `parley-hosts.txt`),
and the review runs: `warmup-off.jsonl`, `warmup-on.jsonl`,
`profile-compile.jsonl`, `parley-o3-speed.jsonl` and `o3-sizes.tsv`.
