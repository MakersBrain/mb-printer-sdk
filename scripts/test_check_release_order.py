# SPDX-License-Identifier: AGPL-3.0-or-later
"""Unit tests for check_release_order.py.

Run: python3 -m unittest discover -s scripts -p 'test_*.py'
"""

from __future__ import annotations

import contextlib
import io
import json
import tempfile
import unittest
from pathlib import Path

import check_release_order


def package(name: str, deps: list[tuple[str, str | None, str]] = (), publish: bool = True) -> dict:
    return {
        "id": f"path+file:///sdk/crates/{name}#0.1.0",
        "name": name,
        "publish": None if publish else [],
        "dependencies": [
            {"name": dep, "kind": kind, "req": req, "path": f"/sdk/crates/{dep}"}
            for dep, kind, req in deps
        ]
        + [{"name": "serde", "kind": None, "req": "^1", "path": None}],
    }


# The shape of this workspace: core, executor on core, native and WASM on
# both, two unpublished agent crates, and an unpublished crate that needs
# core only for its tests, as mb-studio-render did until story E2-22.
PACKAGES = [
    package("mb-printer-core"),
    package("mb-printer-executor", [("mb-printer-core", None, "^0.1.0")]),
    package("mb-printer-native", [("mb-printer-core", None, "=0.1.0"), ("mb-printer-executor", None, "=0.1.0")]),
    package("mb-printer-wasm", [("mb-printer-core", None, "=0.1.0"), ("mb-printer-executor", None, "=0.1.0")]),
    package("mb-printer-agent-proto", publish=False),
    package("mb-printer-agent", [("mb-printer-agent-proto", None, "=0.1.0"), ("mb-printer-native", None, "=0.1.0")], publish=False),
    package("mb-studio-render", [("mb-printer-core", "dev", "*")], publish=False),
]
METADATA = {"packages": PACKAGES, "workspace_members": [p["id"] for p in PACKAGES]}


def workflow(*crates: str) -> str:
    lines = "\n".join(f"          cargo publish -p {crate} --locked" for crate in crates)
    return f"""jobs:
  publish:
    steps:
      - name: Publish Cargo crates in dependency order
        run: |
          # cargo publish -p mb-printer-wasm is a comment and does not count
{lines}
"""


class CheckReleaseOrderTest(unittest.TestCase):
    def errors(self, text: str, metadata: dict = METADATA) -> list[str]:
        return check_release_order.check(text, metadata)[0]

    def test_dependency_order_passes(self) -> None:
        errors, order = check_release_order.check(
            workflow("mb-printer-core", "mb-printer-executor", "mb-printer-wasm", "mb-printer-native"),
            METADATA,
        )
        self.assertEqual(errors, [])
        self.assertEqual(order, ["mb-printer-core", "mb-printer-executor", "mb-printer-wasm", "mb-printer-native"])

    def test_crate_before_its_dependency_fails(self) -> None:
        errors = self.errors(
            workflow("mb-printer-core", "mb-printer-native", "mb-printer-executor", "mb-printer-wasm")
        )
        self.assertEqual(len(errors), 1)
        self.assertIn("mb-printer-native is published before mb-printer-executor", errors[0])

    def test_missing_publishable_crate_fails(self) -> None:
        # The order the workflow had before E2-04: no executor.
        errors = self.errors(workflow("mb-printer-core", "mb-printer-native", "mb-printer-wasm"))
        self.assertIn("mb-printer-executor has no cargo publish line and no publish = false", errors)

    def test_unpublished_crate_fails(self) -> None:
        errors = self.errors(
            workflow("mb-printer-core", "mb-printer-executor", "mb-printer-native", "mb-printer-wasm", "mb-printer-agent")
        )
        self.assertEqual(len(errors), 1)
        self.assertIn("mb-printer-agent has publish = false", errors[0])

    def test_publishable_crate_on_unpublished_crate_fails(self) -> None:
        packages = [*PACKAGES[:4], package("mb-printer-agent-proto", publish=False), package("mb-printer-agent", [("mb-printer-agent-proto", None, "=0.1.0")])]
        metadata = {"packages": packages, "workspace_members": [p["id"] for p in packages]}
        errors = self.errors(
            workflow("mb-printer-core", "mb-printer-executor", "mb-printer-native", "mb-printer-wasm", "mb-printer-agent"),
            metadata,
        )
        self.assertEqual(len(errors), 1)
        self.assertIn("depends on mb-printer-agent-proto, which has publish = false", errors[0])

    def test_duplicate_unknown_and_unnamed_lines_fail(self) -> None:
        text = workflow("mb-printer-core", "mb-printer-core", "serde", "mb-printer-executor", "mb-printer-native", "mb-printer-wasm")
        text += "          cargo publish --locked\n"
        errors = self.errors(text)
        self.assertEqual(len(errors), 3)
        self.assertIn("mb-printer-core is published twice", errors[0])
        self.assertIn("serde is not a workspace crate", errors[1])
        self.assertIn("exactly one -p crate", errors[2])

    def test_command_line_reads_metadata_file(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            good = Path(directory, "good.yml")
            bad = Path(directory, "bad.yml")
            metadata = Path(directory, "metadata.json")
            good.write_text(workflow("mb-printer-core", "mb-printer-executor", "mb-printer-native", "mb-printer-wasm"))
            bad.write_text(workflow("mb-printer-native", "mb-printer-core", "mb-printer-executor", "mb-printer-wasm"))
            metadata.write_text(json.dumps(METADATA))
            output = io.StringIO()
            with contextlib.redirect_stdout(output), contextlib.redirect_stderr(output):
                good_status = check_release_order.main(["--workflow", str(good), "--metadata", str(metadata)])
                bad_status = check_release_order.main(["--workflow", str(bad), "--metadata", str(metadata)])
            self.assertEqual((good_status, bad_status), (0, 1))
            self.assertIn("mb-printer-native is published before mb-printer-core", output.getvalue())


if __name__ == "__main__":
    unittest.main()
