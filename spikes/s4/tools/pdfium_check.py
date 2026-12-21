# SPDX-License-Identifier: AGPL-3.0-or-later
# From the S4 review (scratch s4rev/scripts). Open each PDF in PDFium: pages, attachments, renders, text.
# Run: nix shell --impure --expr 'with import <nixpkgs> {}; python3.withPackages (p: [p.pypdfium2 p.pillow])' -c python3 -I tools/pdfium_check.py <pdf...>
import sys, pypdfium2 as pdfium
for path in sys.argv[1:]:
    pdf = pdfium.PdfDocument(path)
    print(path, "pages", len(pdf), "attachments", [pdf.get_attachment(i).get_name() for i in range(pdf.count_attachments())])
    for i in range(len(pdf)):
        img = pdf[i].render(scale=1).to_pil()
        img.save(path.replace(".pdf", f".pdfium-{i+1}.png"))
        t = pdf[i].get_textpage().get_text_range()
        print("  page", i+1, "chars", len(t), "has €«→:", all(c in t for c in "€«→") if i==1 else "")
