#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Check every PDF in out/ with poppler, mupdf, qpdf and ghostscript. Run from spikes/s4 inside
#   nix shell nixpkgs#poppler-utils nixpkgs#mupdf nixpkgs#qpdf nixpkgs#ghostscript nixpkgs#imagemagick
set -uo pipefail
mkdir -p out/check
for pdf in out/*.pdf; do
  b=$(basename "$pdf" .pdf); d=out/check/$b; rm -rf "$d"; mkdir -p "$d"
  echo "=== $b ($(stat -c %s "$pdf") bytes)"
  echo "--- qpdf --check";   qpdf --check "$pdf" 2>&1 | tail -n 2
  echo "--- pdfinfo -box";   pdfinfo -box "$pdf" 2>&1 | grep -E "Pages|PDF version|Page size|MediaBox|BleedBox|TrimBox|Producer"
  echo "--- pdffonts";       pdffonts "$pdf" 2>&1
  echo "--- pdfdetach";      pdfdetach -list "$pdf" 2>&1; pdfdetach -save 1 -o "$d/attached.mbs" "$pdf" 2>&1 && cmp "$d/attached.mbs" inputs/spring-workshop.mbs && echo "attached package: byte-identical to input"
  echo "--- pdfimages";      pdfimages -list "$pdf" 2>&1 | tail -n +3
  echo "--- mutool info";    mutool info "$pdf" 2>&1 | grep -iE "separation|colorspace|pattern|shading|font|image" | head -12
  echo "--- pdftotext p2";   pdftotext -f 2 -l 2 "$pdf" - 2>&1 | tail -n 3 | head -n 2
  pdftoppm -r 72 -png "$pdf" "$d/poppler" 2>&1
  mutool draw -q -r 72 -o "$d/mupdf-%d.png" "$pdf" 2>&1
  echo "--- gs tiffsep (separations found)"
  gs -q -dNOPAUSE -dBATCH -dSAFER -sDEVICE=tiffsep -r72 -sOutputFile="$d/sep-%d.tif" "$pdf" 2>&1 | head -3
  ls "$d" | grep -i "sep-1(" | sed 's/^/  /'
  for f in "$d"/sep-1\(CutContour\).tif "$d"/sep-2\(CutContour\).tif; do
    [ -f "$f" ] && echo "  $(basename "$f"): ink pixels $(magick "$f" -negate -threshold 1% -format '%[fx:int(mean*w*h)]' info:)"
  done
  echo "--- gs inkcov";      gs -q -dNOPAUSE -dBATCH -dSAFER -sDEVICE=inkcov -r72 -o - "$pdf" 2>&1
done
