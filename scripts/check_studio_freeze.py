#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Fail when the Studio tree differs from the commit mb-studio-sdk was extracted from.

Story E2-13 filled mb-studio-sdk from this repository with `git filter-repo`.
Until story E2-22 deletes the Studio code here, it exists in both SDKs, and
mb-studio-sdk is where it changes: a fix that landed only here would be lost
at E2-22 or make the copies differ (question 13). So no change under the
Studio tree is accepted here. `studio-freeze-source-commit`, next to this
script, names the extraction's source commit, and the check fails when any
path below differs between that commit and the commit checked (HEAD). Files
both sides share, such as `crates/mb-printer-wasm/src/lib.rs`, stay open.
E2-22 deletes this check, its record and its CI step with the paths.

Usage: python3 scripts/check_studio_freeze.py [--root PATH] [--commit REV]
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
RECORD = "scripts/studio-freeze-source-commit"
# The Studio tree: every crates/mb-studio-* folder (a pathspec glob, whose *
# also matches /, so a new Studio crate is frozen too), the Studio tools, the
# Studio and label schemas, the Studio fixture folders and the two Studio docs
# (Appendix B.1 of mb-studio's docs/stories/e2-sdk-split.md, first group,
# without the shared scripts and repository files).
FROZEN = [
    "crates/mb-studio-*",
    "tools/convert-v5/",
    "tools/generate-types/",
    "schema/studio-v6.schema.json",
    "schema/studio-v6.md",
    "schema/studio-package.md",
    "schema/studio-output-profile.md",
    "schema/mb-label-v4.schema.json",
    "schema/mb-label-v5.schema.json",
    "schema/mb-label-v5.projection.json",
    # Renamed to mb-label-v5.projection.json in ca0ba05; frozen so it stays gone.
    "schema/mb-label-v4.projection.json",
    "fixtures/v4/",
    "fixtures/v5/",
    "fixtures/v6/",
    "fixtures/package/",
    "fixtures/template/",
    "fixtures/wasm/",
    "fixtures/thermal-plan/",
    "docs/engine-api.md",
    "docs/studio-sdk-names.md",
]


def git(root: Path, *args: str) -> str:
    # The paths are pathspec globs: an inherited GIT_LITERAL_PATHSPECS or
    # GIT_NOGLOB_PATHSPECS would read them literally and let a new Studio crate
    # through.
    environment = {
        key: value
        for key, value in os.environ.items()
        if key not in {"GIT_LITERAL_PATHSPECS", "GIT_NOGLOB_PATHSPECS", "GIT_ICASE_PATHSPECS"}
    }
    return subprocess.run(
        ["git", *args], cwd=root, env=environment, check=True, capture_output=True, text=True
    ).stdout


def source_commit(root: Path) -> str:
    lines = [
        line.strip()
        for line in (root / RECORD).read_text().splitlines()
        if line.strip() and not line.startswith("#")
    ]
    if len(lines) != 1 or len(lines[0]) != 40:
        raise SystemExit(f"{RECORD}: expected one full commit id, found {lines}")
    return lines[0]


def changed_paths(root: Path, source: str, commit: str = "HEAD") -> list[str]:
    """The frozen paths that differ between the source commit and `commit`."""
    try:
        git(root, "cat-file", "-e", f"{source}^{{commit}}")
    except subprocess.CalledProcessError:
        raise SystemExit(
            f"{RECORD}: commit {source} is not in this clone; fetch the full history"
        ) from None
    output = git(
        root, "diff", "--name-only", "--no-renames", source, commit, "--", *FROZEN
    )
    return [line for line in output.splitlines() if line]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--commit", default="HEAD")
    args = parser.parse_args(argv)
    source = source_commit(args.root)
    changed = changed_paths(args.root, source, args.commit)
    if changed:
        print(
            f"The Studio tree is frozen at {source[:7]}, the commit mb-studio-sdk was "
            "extracted from (story E2-13): make this change in MakersBrain/mb-studio-sdk. "
            "Changed:",
            file=sys.stderr,
        )
        for path in changed:
            print(f"  {path}", file=sys.stderr)
        return 1
    print(f"The Studio tree is as at {source[:7]}, the extraction's source commit")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
