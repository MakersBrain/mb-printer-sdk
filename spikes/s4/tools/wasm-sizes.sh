#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# WASM sizes for each crate and profile: raw, after wasm-opt, gzip -9 and brotli -q 11.
# Run from spikes/s4 inside the default dev shell after building both profiles.
set -euo pipefail
mkdir -p out/wasm
printf "%-14s %-9s %10s %10s %10s %10s\n" crate profile raw wasm-opt gzip-9 brotli-11
for p in release release-z; do
  flag=-Os; [ $p = release-z ] && flag=-Oz
  for c in s4_baseline s4_krilla s4_krilla_pdf s4_pdf_writer; do
    src=out/wasm/$c.$p.raw.wasm; dst=out/wasm/$c.$p.wasm
    wasm-opt $flag --strip-debug --strip-producers --enable-bulk-memory --enable-sign-ext --enable-nontrapping-float-to-int --enable-mutable-globals "$src" -o "$dst"
    gz=$(gzip -9 -c "$dst" | wc -c); br=$(brotli -q 11 -c "$dst" | wc -c)
    printf "%-14s %-9s %10d %10d %10d %10d\n" $c $p $(stat -c %s "$src") $(stat -c %s "$dst") $gz $br
  done
done
