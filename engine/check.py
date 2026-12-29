"""Check that an engine contains no decoder of its own for H.264 and AAC.

Standard library only. Looks for the tables that such decoders cannot do
without: python engine/check.py path\\to\\libcef.dll
"""
import mmap
import struct
import sys

TRACES = {
    # First values of the CABAC contexts for intra pictures, in the standard.
    "H.264": struct.pack("8b", 20, -15, 2, 54, 3, 74, 20, -15),
    # First codes of the table of scale factors, in the standard.
    "AAC": struct.pack("<4I", 0x3FFE8, 0x3FFE6, 0x3FFE7, 0x3FFE5),
    "OpenH264": b"[OpenH264]",
}

with open(sys.argv[1], "rb") as file, mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as program:
    found = [name for name, trace in TRACES.items() if program.find(trace) >= 0]
for name in TRACES:
    print(f"FAIL a decoder is in the engine: {name}" if name in found else f"PASS no decoder: {name}")
raise SystemExit(bool(found))
