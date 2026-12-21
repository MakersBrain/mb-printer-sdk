# SPDX-License-Identifier: AGPL-3.0-or-later
"""Spike S3 only: put a cargo feature gate in front of every exported binding.

Each variant feature keeps only the bindings listed for it; the default
feature `full` keeps them all, so the default build is unchanged. Run once
from the worktree root.
"""
import re
from pathlib import Path

VARIANTS = {
    # (a) render core as the plan's mb-studio-wasm: model, templates, render,
    # export, sheets and PDF/La Poste import; no printer protocols or transports.
    "v-render": [
        "validateDocument", "buildInfo", "importV3", "evaluateTemplate", "evaluateTemplateContext",
        "materializeRecord", "planZoneBatch", "materializeZoneBatch", "extractLaPoste", "renderPacked",
        "renderPng", "measureDocument", "renderPdf", "renderBatchPdf", "planSheet", "buildSheetPdf",
        "normalizePdf", "extractLaPostePdf",
    ],
    # (a2) the same without the PDF import (hayro), to show what import costs.
    "v-render-noimport": [
        "validateDocument", "buildInfo", "importV3", "evaluateTemplate", "evaluateTemplateContext",
        "materializeRecord", "planZoneBatch", "materializeZoneBatch", "extractLaPoste", "renderPacked",
        "renderPng", "measureDocument", "renderPdf", "renderBatchPdf", "planSheet", "buildSheetPdf",
    ],
    # (b) small inline host: template evaluation and text metrics.
    "v-inline": ["evaluateTemplate", "evaluateTemplateContext", "measureDocument"],
    # (b0) template evaluation alone.
    "v-eval": ["evaluateTemplate", "evaluateTemplateContext"],
    # (c) printers only, as the plan's mb-printer-wasm.
    "v-printer": [
        "printerCapabilities", "buildInfo", "protocolPlan", "mediaPresets", "matchMedia", "statusPlan",
        "parsePhomemoStatus", "parseBrotherStatus", "decodeIpp", "encodeIpp", "executePlan",
    ],
}

path = Path("crates/mb-printer-wasm/src/wasm/bindings.rs")
source = path.read_text()
pattern = re.compile(r"^#\[wasm_bindgen\(js_name\s*=\s*(\w+)", re.M)


def gate(match: re.Match) -> str:
    name = match.group(1)
    features = ["full"] + [v for v, names in VARIANTS.items() if name in names]
    cfg = ", ".join(f'feature = "{f}"' for f in features)
    return f"#[cfg(any({cfg}))]\n{match.group(0)}"


gated, count = pattern.subn(gate, source)
path.write_text(gated)
print(f"gated {count} bindings")
