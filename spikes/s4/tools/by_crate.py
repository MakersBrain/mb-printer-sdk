# SPDX-License-Identifier: AGPL-3.0-or-later
"""Sum twiggy's shallow sizes by crate. usage: python3 -I by_crate.py <twiggy top --format csv>"""
import csv, re, sys, collections
tot = collections.Counter()
for row in csv.DictReader(open(sys.argv[1])):
    name, size = row["Name"], int(row["ShallowSize"])
    if name.startswith("custom section") or "subsection" in name:
        continue
    m = re.search(r"(?:<|^|\s)([a-z_][a-z0-9_]*)(?:\[[0-9a-f]+\])?::", name)
    key = m.group(1) if m else ("rodata and other" )
    tot[key] += size
all_ = sum(tot.values())
print(f"total code+data {all_}")
for k, v in tot.most_common(22):
    print(f"{v:9d} {100*v/all_:5.1f}%  {k}")
