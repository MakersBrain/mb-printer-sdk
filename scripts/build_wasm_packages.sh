#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Builds the npm package of one WebAssembly crate into its pkg/ and dist/:
#   build_wasm_packages.sh mb-printer-wasm   @makersbrain/printer-sdk
#   build_wasm_packages.sh mb-studio-wasm    @makersbrain/studio-sdk
# MB_WASM_FEATURES=printers builds mb-printer-wasm without its default
# feature `studio`: the printers-only module (story E2-12), into the same
# folders. Each package's npm run build passes its crate.
set -eu
sdk_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
usage="usage: build_wasm_packages.sh mb-printer-wasm|mb-studio-wasm"
crate_name=${1:?$usage}
case "$crate_name" in
  mb-printer-wasm | mb-studio-wasm) ;;
  *) echo "build_wasm_packages.sh: unknown crate $crate_name; $usage" >&2; exit 2 ;;
esac
features=${MB_WASM_FEATURES:-default}
case "$features $crate_name" in
  "default "*) feature_args= ;;
  "printers mb-printer-wasm") feature_args=--no-default-features ;;
  *) echo "build_wasm_packages.sh: MB_WASM_FEATURES=$features does not apply to $crate_name" >&2; exit 2 ;;
esac
crate="$sdk_root/crates/$crate_name"
lib=$(printf '%s' "$crate_name" | tr - _)
tool="$sdk_root/.tools/wasm-bindgen/bin/wasm-bindgen"
if [ ! -x "$tool" ]; then
  cargo install wasm-bindgen-cli --version 0.2.127 --locked --root "$sdk_root/.tools/wasm-bindgen"
fi

# wasm-opt comes from binaryen's release archive, checked against the SHA-256
# of that archive, and lands in .tools like wasm-bindgen, so the machines that
# build the packages (CI, mb-studio's CI and Dockerfile) need nothing else.
binaryen_version=129
binaryen="$sdk_root/.tools/binaryen"
wasm_opt="$binaryen/bin/wasm-opt"
if ! "$wasm_opt" --version 2>/dev/null | grep -q "version $binaryen_version "; then
  case "$(uname -s) $(uname -m)" in
    "Linux x86_64")
      platform=x86_64-linux
      sha256=50b9fa62b9abea752da92ec57e0c555fee578760cd237c40107957715d2976ba ;;
    "Linux aarch64" | "Linux arm64")
      platform=aarch64-linux
      sha256=81d46b86b10876ab615eec67e09fcc5615115a7b189cfe3d466725ee36c46ac2 ;;
    "Darwin arm64")
      platform=arm64-macos
      sha256=d1bb014775ca3002506712b81b4406d126ff6845e8b2f343bc2696a1a88b7117 ;;
    "Darwin x86_64")
      platform=x86_64-macos
      sha256=cc38897d3d93c968f24819fae210e04afd0146d0e2467e307207ea7e798a59b9 ;;
    *)
      echo "build_wasm_packages.sh: no binaryen $binaryen_version archive for $(uname -s) $(uname -m)" >&2
      exit 1 ;;
  esac
  folder="binaryen-version_$binaryen_version"
  archive="$folder-$platform.tar.gz"
  mkdir -p "$sdk_root/.tools"
  download=$(mktemp -d "$sdk_root/.tools/binaryen-download.XXXXXX")
  trap 'rm -rf "$download"' EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM
  # The SHA-256 check below guards whatever a retried download returns.
  curl --proto '=https' --tlsv1.2 --fail --silent --show-error --location \
    --retry 3 --retry-connrefused --retry-all-errors \
    --output "$download/$archive" \
    "https://github.com/WebAssembly/binaryen/releases/download/version_$binaryen_version/$archive"
  if command -v sha256sum >/dev/null 2>&1; then
    actual=$(sha256sum "$download/$archive" | cut -d ' ' -f 1)
  else
    actual=$(shasum -a 256 "$download/$archive" | cut -d ' ' -f 1)
  fi
  if [ "$actual" != "$sha256" ]; then
    echo "build_wasm_packages.sh: $archive has SHA-256 $actual, expected $sha256" >&2
    exit 1
  fi
  # wasm-opt is static on Linux; on macOS it loads lib/libbinaryen.dylib.
  members="$folder/bin/wasm-opt"
  case "$platform" in *-macos) members="$members $folder/lib/libbinaryen.dylib" ;; esac
  mkdir "$download/binaryen"
  # shellcheck disable=SC2086
  tar -xzf "$download/$archive" -C "$download/binaryen" --strip-components=1 $members
  rm -rf "$binaryen"
  mv "$download/binaryen" "$binaryen"
  rm -rf "$download"
  trap - EXIT INT TERM
fi

# The crate is a cdylib and an rlib, and cargo passes no -C lto to a crate
# that is both, so the profile's LTO applies only to a build of the cdylib
# alone (spike S3).
# shellcheck disable=SC2086
cargo rustc --manifest-path "$sdk_root/Cargo.toml" -p "$crate_name" --lib --crate-type cdylib \
  --target wasm32-unknown-unknown --profile wasm-release --locked $feature_args
wasm="$sdk_root/target/wasm32-unknown-unknown/wasm-release/$lib.wasm"
# A fresh pkg/, so that nothing of a build with other features stays.
rm -rf "$crate/pkg"
"$tool" "$wasm" --target web --out-dir "$crate/pkg/web"
"$tool" "$wasm" --target nodejs --out-dir "$crate/pkg/node"
# The Node bindings load the web module, so it is the one module to optimise.
# wasm-opt reads the enabled features from the target_features section and
# writes no name section.
module="$crate/pkg/web/${lib}_bg.wasm"
"$wasm_opt" -Oz "$module" -o "$module.opt"
mv "$module.opt" "$module"
mv "$crate/pkg/node/$lib.js" "$crate/pkg/node/$lib.cjs"
perl -pi -e "s#/${lib}_bg\\.wasm#/../web/${lib}_bg.wasm#" "$crate/pkg/node/$lib.cjs"
rm -f "$crate/pkg/node/${lib}_bg.wasm" \
  "$crate/pkg/node/${lib}_bg.wasm.d.ts"
python3 "$sdk_root/scripts/stamp_wasm_bindings.py" "$crate/pkg" "$crate_name" "$features"
cp "$sdk_root/LICENSE" "$crate/LICENSE"
case "$crate_name" in
  mb-printer-wasm) (cd "$crate" && npm run build:adapters && npm run check:types) ;;
  mb-studio-wasm) (cd "$crate" && npm run build:types && npm run check:types) ;;
esac
# Both packages export the label schemas until story E2-22 drops them from
# the printer package.
cp "$sdk_root/schema/mb-label-v4.schema.json" "$crate/dist/mb-label-v4.schema.json"
cp "$sdk_root/schema/mb-label-v5.schema.json" "$crate/dist/mb-label-v5.schema.json"
if [ "$crate_name" = mb-printer-wasm ]; then
  mkdir -p "$crate/dist/hardware-acceptance"
  cp "$sdk_root/fixtures/hardware/README.md" \
    "$sdk_root/fixtures/hardware/matrix.json" \
    "$sdk_root/fixtures/hardware/report.schema.json" \
    "$sdk_root/fixtures/hardware/report-template.json" \
    "$crate/dist/hardware-acceptance/"
fi
# Brotli at quality 11 with a 16 MiB window, as `brotli -q 11` compresses.
# shellcheck disable=SC2016
MB_WASM_BUILD="$features features" node -e '
const fs = require("node:fs");
const zlib = require("node:zlib");
const {BROTLI_PARAM_QUALITY, BROTLI_PARAM_LGWIN, BROTLI_PARAM_SIZE_HINT} = zlib.constants;
for (const file of process.argv.slice(1)) {
  const bytes = fs.readFileSync(file);
  const brotli = zlib.brotliCompressSync(bytes, {params: {
    [BROTLI_PARAM_QUALITY]: 11, [BROTLI_PARAM_LGWIN]: 24, [BROTLI_PARAM_SIZE_HINT]: bytes.length,
  }}).length;
  console.log(`${file.split("/crates/").pop()} (${process.env.MB_WASM_BUILD}): ${bytes.length} bytes raw, ${brotli} bytes brotli`);
}
' "$module"
