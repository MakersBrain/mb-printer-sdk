#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Build the native release bins and write every PDF of the spike into out/. Run inside the
# default dev shell, from spikes/s4.
set -euo pipefail
# The font defaults to the copy bundled in a sibling mb-studio checkout.
WORKSPACE=$(cd "$(dirname "$0")/../../../.." && pwd)
F=${FONT:-$WORKSPACE/mb-studio/packages/studio-editor/assets/fonts/dejavu-sans-400.ttf}
I=inputs
args="$I/photo.jpg $I/badge.png $I/spring-workshop.mbs $I/sRGB-v4.icc"
mkdir -p out/bin

# krilla with its `pdf` feature, kept aside because the plain build below overwrites it.
cargo reapi -- build -q --release -p s4-krilla --features pdf --bins
cp target/release/s4-krilla out/bin/s4-krilla-pdf
cargo reapi -- build -q --release -p s4-krilla --bins
cargo reapi -- build -q --release -p s4-pdf-writer --bins
tools/patch-krilla.sh >/dev/null
(cd krilla-op && cargo reapi -- build -q --release)

python3 -I tools/restrict_font.py "$F" out/dejavu-restricted.ttf 0x0002 >/dev/null
for b in krilla pdf-writer; do
  ./target/release/s4-$b "$F" $args out/$b.pdf
  ./target/release/s4-$b out/dejavu-restricted.ttf $args out/$b-restricted.pdf
done
./target/release/krilla-pdfa3 "$F" $args out/krilla-pdfa3.pdf
# Overprint through the patched krilla.
./krilla-op/target/release/s4-krilla-op "$F" $args out/krilla-op.pdf
# A pdf-writer cut layer with overprint, placed by krilla with draw_pdf_page.
./target/release/cut-layer "$F" $args out/cut-layer.pdf
./out/bin/s4-krilla-pdf "$F" $args out/krilla-placed-cut.pdf out/cut-layer.pdf
