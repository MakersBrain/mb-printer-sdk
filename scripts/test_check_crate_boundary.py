# SPDX-License-Identifier: AGPL-3.0-or-later
"""Unit tests for check_crate_boundary.py.

Run: python3 -m unittest discover -s scripts -p 'test_*.py'
"""

from __future__ import annotations

import unittest

import check_crate_boundary

CORE = "path+file:///sdk/crates/mb-printer-core#0.2.0"
EXECUTOR = "path+file:///sdk/crates/mb-printer-executor#0.2.0"
WASM = "path+file:///sdk/crates/mb-printer-wasm#0.2.0"
RENDER = "git+https://github.com/MakersBrain/mb-studio-sdk?rev=abc#mb-studio-render@0.1.0"
SERDE = "registry+https://github.com/rust-lang/crates.io-index#serde@1.0.0"
HELPER = "registry+https://github.com/rust-lang/crates.io-index#helper@1.0.0"


def name_of(package_id: str) -> str:
    tail = package_id.rsplit("#", 1)[1]
    return tail.split("@")[0] if "@" in tail else package_id.rsplit("/", 1)[1].split("#")[0]


def metadata(edges: dict[str, list[tuple[str, list[str | None]]]], members: list[str]) -> dict:
    """cargo metadata with the given dependency kinds per edge."""
    ids = set(edges) | {dep for deps in edges.values() for dep, _ in deps}
    return {
        "packages": [
            {
                "id": package_id,
                "name": name_of(package_id),
                # cargo gives path packages no source.
                "source": None if package_id.startswith("path+") else package_id.split("#")[0],
            }
            for package_id in sorted(ids)
        ],
        "workspace_members": members,
        "resolve": {
            "root": None,
            "nodes": [
                {
                    "id": package_id,
                    "deps": [
                        {
                            "name": name_of(dep).replace("-", "_"),
                            "pkg": dep,
                            "dep_kinds": [{"kind": kind, "target": None} for kind in kinds],
                        }
                        for dep, kinds in edges.get(package_id, [])
                    ],
                }
                for package_id in sorted(ids)
            ],
        },
    }


MEMBERS = [CORE, EXECUTOR, WASM]


def today(**extra: list[tuple[str, list[str | None]]]) -> dict:
    """This repository's graph, in short: executor on core, wasm on both."""
    edges = {
        CORE: [(SERDE, [None])],
        EXECUTOR: [(CORE, [None])],
        WASM: [(CORE, [None]), (EXECUTOR, [None]), (HELPER, ["dev"])],
    }
    for package_id, deps in extra.items():
        edges[{"core": CORE, "executor": EXECUTOR, "wasm": WASM, "helper": HELPER}[package_id]] = deps
    return metadata(edges, MEMBERS)


class Violations(unittest.TestCase):
    def test_today_passes(self) -> None:
        self.assertEqual(check_crate_boundary.violations(today()), [])

    def test_a_normal_dependency_fails(self) -> None:
        found = check_crate_boundary.violations(today(core=[(SERDE, [None]), (RENDER, [None])]))
        # Core and, through it, executor and wasm.
        self.assertIn("mb-printer-core -> mb-studio-render (normal)", found)
        self.assertIn("mb-printer-executor -> mb-printer-core (normal) -> mb-studio-render (normal)", found)
        self.assertEqual(len(found), 3)

    def test_a_dev_dependency_fails(self) -> None:
        found = check_crate_boundary.violations(today(wasm=[(CORE, [None]), (EXECUTOR, [None]), (RENDER, ["dev"])]))
        self.assertEqual(found, ["mb-printer-wasm -> mb-studio-render (dev)"])

    def test_a_build_dependency_fails(self) -> None:
        found = check_crate_boundary.violations(today(executor=[(CORE, [None]), (RENDER, ["build"])]))
        self.assertIn("mb-printer-executor -> mb-studio-render (build)", found)
        self.assertEqual(len(found), 2)

    def test_a_dependency_through_a_third_party_crate_fails(self) -> None:
        meta = today(helper=[(RENDER, [None])])
        self.assertEqual(
            check_crate_boundary.violations(meta),
            ["mb-printer-wasm -> helper (dev) -> mb-studio-render (normal)"],
        )

    def test_what_a_third_party_crate_needs_only_for_its_tests_is_not_followed(self) -> None:
        meta = today(helper=[(RENDER, ["dev"])])
        self.assertEqual(check_crate_boundary.violations(meta), [])

    def test_any_mb_studio_crate_counts(self) -> None:
        studio_wasm = "path+file:///elsewhere/crates/mb-studio-wasm#0.1.0"
        found = check_crate_boundary.violations(today(core=[(studio_wasm, [None])]))
        self.assertIn("mb-printer-core -> mb-studio-wasm (normal)", found)

    def test_other_names_starting_alike_do_not_count(self) -> None:
        other = "registry+https://github.com/rust-lang/crates.io-index#mb-studious@1.0.0"
        self.assertEqual(check_crate_boundary.violations(today(core=[(other, [None])])), [])

    def test_any_crate_of_the_studio_repository_counts(self) -> None:
        # A crate of mb-studio-sdk under another name, written as the
        # repository URL may be, in another case and with .git.
        renamed = "git+https://github.com/makersbrain/MB-Studio-SDK.git?rev=abc#label-render@0.1.0"
        found = check_crate_boundary.violations(today(executor=[(CORE, [None]), (renamed, ["dev"])]))
        self.assertEqual(found, ["mb-printer-executor -> label-render (dev)"])


if __name__ == "__main__":
    unittest.main()
