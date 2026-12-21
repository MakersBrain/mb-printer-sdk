# SPDX-License-Identifier: AGPL-3.0-or-later
"""Copy a TrueType font with OS/2 fsType set to a given value (default 0x0002, restricted).

usage: python3 -I restrict_font.py <in.ttf> <out.ttf> [fsType]
"""
import struct, sys

data = bytearray(open(sys.argv[1], "rb").read())
fs_type = int(sys.argv[3], 0) if len(sys.argv) > 3 else 2
num_tables = struct.unpack(">H", data[4:6])[0]
for i in range(num_tables):
    rec = 12 + 16 * i
    tag, _, off, length = struct.unpack(">4sIII", data[rec:rec + 16])
    if tag == b"OS/2":
        struct.pack_into(">H", data, off + 8, fs_type)
        padded = data[off:off + length] + b"\0" * (-length % 4)
        checksum = sum(struct.unpack(f">{len(padded)//4}I", padded)) & 0xFFFFFFFF
        struct.pack_into(">I", data, rec + 4, checksum)
open(sys.argv[2], "wb").write(data)
print(sys.argv[2], hex(fs_type))
