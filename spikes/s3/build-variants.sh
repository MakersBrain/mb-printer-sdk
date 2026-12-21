#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Spike S3: build the shipped module and each trimmed variant the way the SDK's
# scripts/build_wasm_packages.sh does (cargo release build, then wasm-bindgen
# --target web, no wasm-opt), then the same with wasm-opt, and a cdylib-only
# build with real LTO, one codegen unit and opt-level s for comparison. Run
# inside the default nix dev shell from the worktree root. PROFILES=lto
# rebuilds only the LTO builds; EXTRA_CONFIG adds cargo --config flags to the
# LTO build and SUFFIX to its output folder name.
# Usage: sh spikes/s3/build-variants.sh [variant ...]
set -eu
root=$(pwd)
out="$root/spikes/s3/out"
bindgen="${WASM_BINDGEN:-$HOME/projects-caddy/makersbrain/mb-printer-sdk/.tools/wasm-bindgen/bin/wasm-bindgen}"
variants=${*:-full v-render v-render-noimport v-inline v-eval v-printer}
for v in $variants; do
  for profile in ${PROFILES:-shipped lto}; do
    if [ "$profile" = lto ]; then
      extra="--config profile.release.lto=true --config profile.release.codegen-units=1 --config profile.release.opt-level=\"s\" ${EXTRA_CONFIG:-}"
    else
      extra=""
    fi
    # shellcheck disable=SC2086
    dir="$out/$(echo "$v" | tr , +)-$profile${SUFFIX:-}"
    rm -rf "$dir"
    mkdir -p "$dir"
    # The crate is ["cdylib", "rlib"], and cargo passes no -C lto for a crate
    # that is also an rlib, so the LTO build asks for the cdylib alone.
    if [ "$profile" = lto ]; then
      command="rustc --lib --crate-type cdylib"
    else
      command="build"
    fi
    if ! cargo reapi -- $command -p mb-printer-wasm --target wasm32-unknown-unknown --release \
      --no-default-features --features "$v" $extra >"$dir/cargo.log" 2>&1; then
      tail -30 "$dir/cargo.log"
      exit 1
    fi
    echo "$v $profile: $(tail -1 "$dir/cargo.log")"
    "$bindgen" target/wasm32-unknown-unknown/release/mb_printer_wasm.wasm --target web --out-dir "$dir/pkg"
    # wasm-opt reads the target_features section, so no --enable flags.
    wasm-opt -Oz "$dir/pkg/mb_printer_wasm_bg.wasm" -o "$dir/opt-Oz.wasm"
  done
done
