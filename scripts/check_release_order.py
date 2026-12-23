#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Check the order of the `cargo publish -p` lines of the release workflow.

`cargo publish` resolves each crate against the registry, so a crate can only
be published after every workspace crate it depends on. A single
`cargo package` of several members proves nothing here, because it resolves
them against each other locally.

The check reads the dependency graph from `cargo metadata` and fails unless
the publish lines of `.github/workflows/release.yml`:

- name only workspace crates, each once, none of them `publish = false`;
- cover every workspace crate without `publish = false`;
- publish each crate after the workspace crates it depends on (normal, build
  and versioned dev-dependencies, which the packaged lockfile needs too).

Usage: python3 scripts/check_release_order.py [--workflow PATH] [--metadata PATH]
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = ROOT / ".github" / "workflows" / "release.yml"
PUBLISH = re.compile(r"\bcargo\s+publish\b(?P<args>.*)")
PACKAGE = re.compile(r"(?:^|\s)(?:-p|--package)(?:\s+|=)(?P<name>[A-Za-z0-9_-]+)")


def publish_lines(workflow: str) -> list[tuple[int, list[str]]]:
    """Return (line number, packages) for each `cargo publish` command line."""
    found: list[tuple[int, list[str]]] = []
    for number, line in enumerate(workflow.splitlines(), start=1):
        text = line.strip()
        if text.startswith("#"):
            continue
        match = PUBLISH.search(text)
        if match:
            found.append((number, PACKAGE.findall(match.group("args"))))
    return found


def workspace_graph(metadata: dict) -> tuple[dict[str, bool], dict[str, set[str]]]:
    """Return {crate: publishable} and {crate: workspace crates it needs first}."""
    members = set(metadata["workspace_members"])
    packages = [package for package in metadata["packages"] if package["id"] in members]
    names = {package["name"] for package in packages}
    publishable: dict[str, bool] = {}
    needs: dict[str, set[str]] = {}
    for package in packages:
        # publish = false is an empty list; null means any registry.
        publishable[package["name"]] = package.get("publish") != []
        needs[package["name"]] = {
            dependency["name"]
            for dependency in package["dependencies"]
            if dependency["name"] in names
            and dependency.get("path")
            and (dependency.get("kind") in (None, "normal", "build") or dependency.get("req") != "*")
        }
    return publishable, needs


def check(workflow: str, metadata: dict) -> tuple[list[str], list[str]]:
    """Return (errors, publish order) for a workflow text and cargo metadata."""
    publishable, needs = workspace_graph(metadata)
    errors: list[str] = []
    order: list[str] = []
    for number, packages in publish_lines(workflow):
        if len(packages) != 1:
            errors.append(f"line {number}: each cargo publish must name exactly one -p crate")
            continue
        name = packages[0]
        if name not in publishable:
            errors.append(f"line {number}: {name} is not a workspace crate")
        elif not publishable[name]:
            errors.append(f"line {number}: {name} has publish = false")
        elif name in order:
            errors.append(f"line {number}: {name} is published twice")
        else:
            for dependency in sorted(needs[name]):
                if not publishable[dependency]:
                    errors.append(
                        f"line {number}: {name} depends on {dependency}, which has publish = false"
                    )
                elif dependency not in order:
                    errors.append(
                        f"line {number}: {name} is published before {dependency}, which it depends on"
                    )
            order.append(name)
    for name in sorted(name for name, value in publishable.items() if value and name not in order):
        errors.append(f"{name} has no cargo publish line and no publish = false")
    return errors, order


def cargo_metadata() -> dict:
    result = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    )
    return json.loads(result.stdout)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--workflow", type=Path, default=WORKFLOW)
    parser.add_argument(
        "--metadata", type=Path, help="cargo metadata JSON to read instead of running cargo"
    )
    args = parser.parse_args(argv)
    metadata = json.loads(args.metadata.read_text()) if args.metadata else cargo_metadata()
    errors, order = check(args.workflow.read_text(), metadata)
    for error in errors:
        print(f"{args.workflow}: {error}", file=sys.stderr)
    if errors:
        return 1
    print(f"cargo publish order follows cargo metadata: {', '.join(order)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
