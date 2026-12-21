#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Spike S3: raw, gzip -9 and brotli -q 11 size of every built variant, as
# wasm-bindgen wrote it and after wasm-opt -Oz. Run from spikes/s3 in the
# default dev shell. Output: out/sizes.tsv
set -eu
cd out
row() {
  d=$1
  a=$d/pkg/mb_printer_wasm_bg.wasm
  b=$d/opt-Oz.wasm
  printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\n" "$d" \
    "$(stat -c %s "$a")" "$(gzip -9c "$a" | wc -c)" "$(brotli -q 11 -c "$a" | wc -c)" \
    "$(stat -c %s "$b")" "$(gzip -9c "$b" | wc -c)" "$(brotli -q 11 -c "$b" | wc -c)"
}
export -f row 2>/dev/null || true
printf "build\traw\tgzip9\tbrotli11\tOz_raw\tOz_gzip9\tOz_brotli11\n" > sizes.tsv
for d in */; do row "${d%/}"; done | sort >> sizes.tsv
