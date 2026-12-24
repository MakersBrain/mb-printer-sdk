#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Check that the wasm-bindgen-cli the build installs is the locked wasm-bindgen.

Bindings made by one wasm-bindgen-cli only work with modules compiled against
the same version of the wasm-bindgen crate, so a bump of one without the other
(a Dependabot update of Cargo.lock, say) breaks the build (story E2-12). The
check reads the version that scripts/build_wasm_packages.sh installs, the
wasm-bindgen package of Cargo.lock, the exact pin of each WebAssembly crate,
the generator that scripts/stamp_wasm_bindings.py records and the
x-provenance of each npm package, and fails unless they all agree.
"""
from __future__ import annotations

import json
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CRATES = ["crates/mb-printer-wasm", "crates/mb-studio-wasm"]


def found(pattern: str, path: str) -> list[str]:
    return re.findall(pattern, (ROOT / path).read_text())


def main() -> None:
    script = found(r"wasm-bindgen-cli --version (\S+)", "scripts/build_wasm_packages.sh")
    if len(script) != 1:
        raise SystemExit(f"scripts/build_wasm_packages.sh: expected one wasm-bindgen-cli install, found {script}")
    expected = script[0]
    versions: dict[str, list[str]] = {}
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text())
    versions["Cargo.lock"] = [p["version"] for p in lock["package"] if p["name"] == "wasm-bindgen"]
    versions["scripts/stamp_wasm_bindings.py"] = found(r"wasm-bindgen-cli (\d[^;\"\\]*)", "scripts/stamp_wasm_bindings.py")
    for crate in CRATES:
        manifest = tomllib.loads((ROOT / crate / "Cargo.toml").read_text())
        targets = manifest.get("target", {}).values()
        pins = [deps["wasm-bindgen"] for deps in [manifest.get("dependencies", {}), *(t.get("dependencies", {}) for t in targets)] if "wasm-bindgen" in deps]
        versions[f"{crate}/Cargo.toml"] = [pin.removeprefix("=") if isinstance(pin, str) else pin.get("version", "").removeprefix("=") for pin in pins]
        package = json.loads((ROOT / crate / "package.json").read_text())
        versions[f"{crate}/package.json"] = [package.get("x-provenance", {}).get("wasmBindgen", "")]
    problems = [
        f"{path} has {values or 'none'}"
        for path, values in versions.items()
        if not values or any(value != expected for value in values)
    ]
    if problems:
        raise SystemExit(
            f"wasm-bindgen versions disagree with the wasm-bindgen-cli {expected} of "
            "scripts/build_wasm_packages.sh: " + "; ".join(problems)
        )
    print(f"wasm-bindgen {expected} everywhere: " + ", ".join(versions))


if __name__ == "__main__":
    sys.exit(main())
