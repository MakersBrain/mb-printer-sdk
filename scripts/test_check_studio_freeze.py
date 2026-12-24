# SPDX-License-Identifier: AGPL-3.0-or-later
"""Unit tests for check_studio_freeze.py.

Run: python3 -m unittest discover -s scripts -p 'test_*.py'
"""

from __future__ import annotations

import contextlib
import io
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import check_studio_freeze


def git(root: Path, *args: str) -> str:
    return subprocess.run(
        ["git", "-c", "user.name=test", "-c", "user.email=test@example.invalid", *args],
        cwd=root, check=True, capture_output=True, text=True,
    ).stdout.strip()


class StudioFreezeTest(unittest.TestCase):
    def setUp(self) -> None:
        self.directory = tempfile.TemporaryDirectory()
        self.root = Path(self.directory.name)
        git(self.root, "init", "-q", "-b", "main")
        self.write("crates/mb-studio-render/src/lib.rs", "// studio\n")
        self.write("crates/mb-printer-wasm/src/lib.rs", "// shared\n")
        self.write("schema/studio-v6.md", "# v6\n")
        self.write("fixtures/protocol/a.json", "{}\n")
        self.source = self.commit("the extraction's source")
        self.write(
            check_studio_freeze.RECORD,
            f"# the extraction's source commit\n{self.source}\n",
        )
        self.commit("record the source commit")

    def tearDown(self) -> None:
        self.directory.cleanup()

    def write(self, path: str, text: str) -> None:
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text)

    def commit(self, message: str) -> str:
        git(self.root, "add", "-A")
        git(self.root, "commit", "-q", "-m", message)
        return git(self.root, "rev-parse", "HEAD")

    def check(self) -> tuple[int, str]:
        errors = io.StringIO()
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(errors):
            status = check_studio_freeze.main(["--root", str(self.root)])
        return status, errors.getvalue()

    def test_passes_when_only_shared_and_printer_paths_change(self) -> None:
        self.write("crates/mb-printer-wasm/src/lib.rs", "// shared, changed\n")
        self.write("fixtures/protocol/a.json", "{\"changed\": true}\n")
        self.commit("printer change")
        self.assertEqual(self.check(), (0, ""))

    def test_fails_on_an_edited_studio_path(self) -> None:
        self.write("crates/mb-studio-render/src/lib.rs", "// studio, changed\n")
        self.commit("studio change")
        status, errors = self.check()
        self.assertEqual(status, 1)
        self.assertIn("crates/mb-studio-render/src/lib.rs", errors)

    def test_fails_on_an_added_or_deleted_studio_path(self) -> None:
        self.write("fixtures/v6/new.json", "{}\n")
        (self.root / "schema/studio-v6.md").unlink()
        self.commit("add and delete")
        status, errors = self.check()
        self.assertEqual(status, 1)
        self.assertIn("fixtures/v6/new.json", errors)
        self.assertIn("schema/studio-v6.md", errors)

    def test_fails_on_a_new_studio_crate(self) -> None:
        self.write("crates/mb-studio-extra/src/lib.rs", "// a new Studio crate\n")
        self.commit("new Studio crate")
        status, errors = self.check()
        self.assertEqual(status, 1)
        self.assertIn("crates/mb-studio-extra/src/lib.rs", errors)

    def test_fails_on_a_new_studio_crate_with_literal_pathspecs_inherited(self) -> None:
        self.write("crates/mb-studio-extra/src/lib.rs", "// a new Studio crate\n")
        self.commit("new Studio crate")
        with mock.patch.dict(os.environ, {"GIT_LITERAL_PATHSPECS": "1"}):
            status, errors = self.check()
        self.assertEqual(status, 1)
        self.assertIn("crates/mb-studio-extra/src/lib.rs", errors)

    def test_passes_on_a_new_printer_crate(self) -> None:
        self.write("crates/mb-printer-extra/src/lib.rs", "// a new printer crate\n")
        self.commit("new printer crate")
        self.assertEqual(self.check(), (0, ""))

    def test_passes_when_a_change_is_reverted(self) -> None:
        self.write("schema/studio-v6.md", "# v6, changed\n")
        self.commit("change")
        self.write("schema/studio-v6.md", "# v6\n")
        self.commit("revert")
        self.assertEqual(self.check(), (0, ""))

    def test_fails_on_a_rename_out_of_the_studio_tree(self) -> None:
        (self.root / "crates/mb-printer-core/src").mkdir(parents=True)
        (self.root / "crates/mb-studio-render/src/lib.rs").rename(
            self.root / "crates/mb-printer-core/src/studio.rs"
        )
        self.commit("rename out")
        status, errors = self.check()
        self.assertEqual(status, 1)
        self.assertIn("crates/mb-studio-render/src/lib.rs", errors)
        self.assertNotIn("crates/mb-printer-core/src/studio.rs", errors)

    def test_fails_on_a_mode_change(self) -> None:
        git(self.root, "update-index", "--chmod=+x", "schema/studio-v6.md")
        git(self.root, "commit", "-q", "-m", "mode change")
        status, errors = self.check()
        self.assertEqual(status, 1)
        self.assertIn("schema/studio-v6.md", errors)

    def test_fails_on_a_deleted_studio_folder(self) -> None:
        self.write("fixtures/v6/a.json", "{}\n")
        self.write("fixtures/v6/nested/b.json", "{}\n")
        source = self.commit("v6 fixtures at the source")
        self.write(check_studio_freeze.RECORD, f"{source}\n")
        self.commit("record that source")
        git(self.root, "rm", "-q", "-r", "fixtures/v6")
        git(self.root, "commit", "-q", "-m", "delete the folder")
        status, errors = self.check()
        self.assertEqual(status, 1)
        self.assertIn("fixtures/v6/a.json", errors)
        self.assertIn("fixtures/v6/nested/b.json", errors)

    def test_fails_without_the_source_commit(self) -> None:
        self.write(check_studio_freeze.RECORD, "0" * 40 + "\n")
        self.commit("unknown source")
        with self.assertRaises(SystemExit) as raised:
            self.check()
        self.assertIn("is not in this clone", str(raised.exception))

    def test_record_names_the_extraction_source_commit(self) -> None:
        # The mb-printer-sdk main commit that mb-studio-sdk was filtered from.
        self.assertEqual(
            check_studio_freeze.source_commit(check_studio_freeze.ROOT),
            "fb3c2e75cca1dab7671970ac9bef6485986e2df0",
        )


if __name__ == "__main__":
    unittest.main()
