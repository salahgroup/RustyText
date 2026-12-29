"""Packs PNG files into Windows (.ico) and macOS (.icns) containers; both store PNG data as it is."""

import struct
import sys
from pathlib import Path


def ico(images):
    header = struct.pack("<HHH", 0, 1, len(images))
    offset = len(header) + 16 * len(images)
    entries = b""
    for size, data in images:
        side = size % 256
        entries += struct.pack("<BBBBHHII", side, side, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    return header + entries + b"".join(data for _, data in images)


def icns(read):
    kinds = [(b"icp4", 16), (b"icp5", 32), (b"ic07", 128), (b"ic08", 256), (b"ic09", 512),
             (b"ic10", 1024), (b"ic11", 32), (b"ic12", 64), (b"ic13", 256), (b"ic14", 512)]
    chunks = b"".join(kind + struct.pack(">I", len(read(size)) + 8) + read(size) for kind, size in kinds)
    return b"icns" + struct.pack(">I", len(chunks) + 8) + chunks


def main(folder, ico_path, icns_path):
    def read(size):
        return (Path(folder) / f"{size}.png").read_bytes()

    Path(ico_path).write_bytes(ico([(size, read(size)) for size in (16, 24, 32, 48, 64, 128, 256)]))
    Path(icns_path).write_bytes(icns(read))


if __name__ == "__main__":
    main(*sys.argv[1:])
