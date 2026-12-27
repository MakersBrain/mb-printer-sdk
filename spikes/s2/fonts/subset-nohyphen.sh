#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Builds the faces the soft-hyphen check (`s2-outputs shy`) needs and does not commit: DejaVu Sans
# 400 and 700 with U+2010 HYPHEN taken out of the cmap (gen/*-no2010.ttf), and with U+2010 and
# U+002D HYPHEN-MINUS taken out (gen/*-nohyphen.ttf). Glyph ids, metrics, names and layout tables
# are kept, so only the cmap differs. U+00AD stays mapped, as in most faces.
# Run: nix shell nixpkgs#python3Packages.fonttools -c ./fonts/subset-nohyphen.sh
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p gen
for w in 400 700; do
  common=(--retain-gids --layout-features='*' --name-IDs='*' --name-languages='*' --glyph-names
    --notdef-outline --notdef-glyph --recommended-glyphs --passthrough-tables --no-hinting)
  pyftsubset "dejavu-sans-$w.ttf" "${common[@]}" --unicodes='U+0000-200F,U+2011-10FFFF' \
    --output-file="gen/dejavu-sans-$w-no2010.ttf"
  pyftsubset "dejavu-sans-$w.ttf" "${common[@]}" --unicodes='U+0000-002C,U+002E-200F,U+2011-10FFFF' \
    --output-file="gen/dejavu-sans-$w-nohyphen.ttf"
done
ls -l gen
