# SPDX-License-Identifier: AGPL-3.0-or-later
"""Build a small Studio package (.mbs, plan section 5.1) from the v6 leaflet fixture.

usage: python3 -I make_package.py <leaflet-a5.json> <out.mbs>
"""
import base64, hashlib, json, sys, zipfile

src, out = sys.argv[1], sys.argv[2]
doc = json.load(open(src))
resources = []
for r in doc.get("resources", []):
    data = base64.b64decode(r.pop("dataBase64"))
    assert hashlib.sha256(data).hexdigest() == r["sha256"]
    resources.append((r["sha256"], data))
fixed = (2026, 12, 20, 10, 0, 0)
with zipfile.ZipFile(out, "w") as z:
    def put(name, data, compress):
        info = zipfile.ZipInfo(name, fixed)
        info.compress_type = zipfile.ZIP_DEFLATED if compress else zipfile.ZIP_STORED
        z.writestr(info, data)
    put("mimetype", b"application/vnd.makersbrain.studio+zip", False)
    put("document.json", json.dumps(doc, indent=1).encode(), True)
    for sha, data in resources:
        put(f"resources/{sha}", data, False)
    put("meta.json", json.dumps({"app": "spike-s4", "schemaVersion": 6,
                                 "createdAt": doc["createdAt"], "modifiedAt": doc["modifiedAt"]}).encode(), True)
print(out)
