#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Fail if a crate of this repository depends on a crate of mb-studio-sdk.

The printer side never depends on the Studio side (plan 3.2): since story
E2-22 no crate here may depend on an `mb-studio-*` crate, or on any crate
whose source is the mb-studio-sdk repository, directly or through other
crates. mb-studio-sdk's own check (`scripts/check_crate_boundary.py` there,
story E2-14) is the other way round, and allows its crates a dev-dependency
on mb-printer-core for their tests. Here no kind is allowed: a workspace
crate's normal, build and dev-dependencies all count, and so does whatever
those pull in through normal and build dependencies.

The check reads `cargo metadata` with all features, for every target, of the
workspace, or of the manifest folders given:
    check_crate_boundary.py [MANIFEST_DIR ...]
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from collections import deque
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WORKSPACES = [ROOT]
STUDIO_CRATE = re.compile(r"^mb-studio(-|$)")
# Any crate built from the Studio SDK's repository counts too, whatever its
# name (compared in lower case, as GitHub URLs are case-insensitive).
STUDIO_SOURCE = "github.com/makersbrain/mb-studio-sdk"
# Kinds of dependency that a crate outside the workspace brings along: normal
# (None) and build. Its dev-dependencies are never built here.
SHIPPED_KINDS = {None, "build"}


def metadata(manifest_dir: Path) -> dict:
    return json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--all-features", "--format-version", "1"],
        cwd=manifest_dir, text=True,
    ))


def violations(meta: dict) -> list[str]:
    """Each chain from a workspace crate to a Studio crate."""
    names = {package["id"]: package["name"] for package in meta["packages"]}
    studio = {
        package["id"] for package in meta["packages"]
        if STUDIO_CRATE.match(package["name"])
        or STUDIO_SOURCE in (package.get("source") or "").lower()
    }
    edges = {
        node["id"]: [
            (dep["pkg"], {kind["kind"] for kind in dep["dep_kinds"]})
            for dep in node["deps"]
        ]
        for node in meta["resolve"]["nodes"]
    }
    found: list[str] = []
    for member in meta["workspace_members"]:
        # Breadth first, so each Studio crate is reported by its shortest chain.
        chains = {member: [names[member]]}
        queue = deque([member])
        while queue:
            current = queue.popleft()
            for dep, kinds in edges.get(current, []):
                # Every kind counts from the workspace crate checked, which
                # this repository builds and tests; from any crate it reaches,
                # another workspace crate included, only the kinds that the
                # crate's users build. Each workspace crate's own dev and
                # build dependencies are checked when it is the one checked.
                if current != member:
                    kinds = kinds & SHIPPED_KINDS
                if not kinds or dep in chains:
                    continue
                shown = sorted(kind or "normal" for kind in kinds)
                chains[dep] = [*chains[current], f"{names[dep]} ({', '.join(shown)})"]
                if dep in studio:
                    found.append(" -> ".join(chains[dep]))
                    # Whatever a Studio crate pulls in is already reported.
                    continue
                queue.append(dep)
    return found


def shown(workspace: Path) -> str:
    """A workspace's folder relative to the repository, as messages name it."""
    resolved = workspace.resolve()
    return resolved.relative_to(ROOT).as_posix() or "." if resolved.is_relative_to(ROOT) else str(workspace)


def main(argv: list[str]) -> int:
    workspaces = [Path(arg) for arg in argv] or WORKSPACES
    errors = []
    for workspace in workspaces:
        for chain in violations(metadata(workspace)):
            errors.append(f"{shown(workspace)}: {chain}")
    for error in errors:
        print(f"forbidden dependency on a Studio crate: {error}", file=sys.stderr)
    if errors:
        print(
            "No crate of mb-printer-sdk may depend on an mb-studio-* crate, or on any crate "
            "of the mb-studio-sdk repository, of any kind (plan 3.2, story E2-22).",
            file=sys.stderr,
        )
        return 1
    print("No dependency on a crate of mb-studio-sdk in: "
          + ", ".join(shown(workspace) for workspace in workspaces))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
