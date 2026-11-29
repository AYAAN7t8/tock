"""Draws the Thock icon and writes assets/thock.ico, assets/thock.png and assets/thock.res.

Pure standard library (no Pillow): shapes are rendered with 4x4 supersampling.
Run from the repo root:  python tools/make_icon.py
"""

import math
import struct
import zlib
from pathlib import Path

SIZES = [16, 20, 24, 32, 40, 48, 64, 256]
SS = 4  # supersampling factor

BG_TOP = (44, 50, 66)
BG_BOTTOM = (24, 27, 36)
CAP_SIDE = (196, 188, 172)
CAP_TOP = (247, 243, 234)
CAP_SHADE = (226, 220, 207)
ACCENT = (255, 138, 61)


def rr(px, py, x0, y0, x1, y1, r):
    """Inside test for a rounded rectangle."""
    if px < x0 or px > x1 or py < y0 or py > y1:
        return False
    cx = min(max(px, x0 + r), x1 - r)
    cy = min(max(py, y0 + r), y1 - r)
    return (px - cx) ** 2 + (py - cy) ** 2 <= r * r


def arc(px, py, cx, cy, radius, width, a0, a1):
    d = math.hypot(px - cx, py - cy)
    if abs(d - radius) > width / 2:
        return False
    a = math.degrees(math.atan2(py - cy, px - cx))
    return a0 <= a <= a1


def shade(u, v, small):
    """Colour (r, g, b, a) at normalised coords u, v in [0, 1)."""
    if not rr(u, v, 0.03, 0.03, 0.97, 0.97, 0.2):
        return None
    t = v
    col = tuple(BG_TOP[i] + (BG_BOTTOM[i] - BG_TOP[i]) * t for i in range(3))
    # Keycap: side (bottom part) then top face, shifted left to leave room for the waves.
    if rr(u, v, 0.14, 0.24, 0.66, 0.80, 0.09):
        col = CAP_SIDE
    if rr(u, v, 0.19, 0.22, 0.61, 0.66, 0.07):
        k = (v - 0.22) / 0.44
        col = tuple(CAP_TOP[i] + (CAP_SHADE[i] - CAP_TOP[i]) * k for i in range(3))
    # Sound waves.
    w = 0.075 if small else 0.06
    for radius in ((0.17,) if small else (0.15, 0.26)):
        if arc(u, v, 0.62, 0.48, radius, w, -50, 50) and u > 0.70:
            col = ACCENT
    return col


def render(size):
    small = size <= 24
    px = bytearray()
    for y in range(size):
        for x in range(size):
            acc = [0.0, 0.0, 0.0]
            hits = 0
            for sy in range(SS):
                for sx in range(SS):
                    u = (x + (sx + 0.5) / SS) / size
                    v = (y + (sy + 0.5) / SS) / size
                    c = shade(u, v, small)
                    if c is not None:
                        hits += 1
                        for i in range(3):
                            acc[i] += c[i]
            a = hits / (SS * SS)
            if hits:
                r, g, b = (int(round(acc[i] / hits)) for i in range(3))
            else:
                r = g = b = 0
            px += bytes((r, g, b, int(round(a * 255))))
    return px  # RGBA, top-down


def png(size, rgba):
    raw = b"".join(b"\x00" + bytes(rgba[y * size * 4:(y + 1) * size * 4]) for y in range(size))

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def bmp(size, rgba):
    """32-bit DIB as stored inside an .ico (bottom-up, BGRA, plus a 1-bit AND mask)."""
    header = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    rows = []
    for y in range(size - 1, -1, -1):
        row = bytearray()
        for x in range(size):
            r, g, b, a = rgba[(y * size + x) * 4:(y * size + x) * 4 + 4]
            row += bytes((b, g, r, a))
        rows.append(bytes(row))
    mask_row = ((size + 31) // 32) * 4
    mask = b"\x00" * (mask_row * size)
    return header + b"".join(rows) + mask


def main():
    root = Path(__file__).resolve().parent.parent
    out = root / "assets"
    out.mkdir(exist_ok=True)
    images = []
    for s in SIZES:
        rgba = render(s)
        data = png(s, rgba) if s >= 64 else bmp(s, rgba)
        images.append((s, data))
        if s == 256:
            (out / "thock.png").write_bytes(png(s, rgba))

    # .ico
    ico = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    for s, data in images:
        ico += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    ico += b"".join(d for _, d in images)
    (out / "thock.ico").write_bytes(ico)

    # .res: RT_ICON entries + one RT_GROUP_ICON (id 1), linked straight into the exe.
    def entry(rtype, name, data, flags):
        hdr = struct.pack("<II", len(data), 32) + struct.pack("<HHHH", 0xFFFF, rtype, 0xFFFF, name)
        hdr += struct.pack("<IHHII", 0, flags, 0x0409, 0, 0)
        pad = b"\x00" * ((4 - len(data) % 4) % 4)
        return hdr + data + pad

    res = struct.pack("<II", 0, 32) + struct.pack("<HHHH", 0xFFFF, 0, 0xFFFF, 0) + struct.pack("<IHHII", 0, 0, 0, 0, 0)
    group = struct.pack("<HHH", 0, 1, len(images))
    for i, (s, data) in enumerate(images, start=1):
        res += entry(3, i, data, 0x1010)
        group += struct.pack("<BBBBHHIH", s % 256, s % 256, 0, 0, 1, 32, len(data), i)
    res += entry(14, 1, group, 0x1030)
    (out / "thock.res").write_bytes(res)

    resources = {3: [(i, d) for i, (_, d) in enumerate(images, start=1)], 14: [(1, group)]}
    (out / "thock-res.o").write_bytes(coff_rsrc(resources))
    print(f"wrote {out / 'thock.ico'} ({len(ico)} bytes), thock.res, thock-res.o, thock.png")


def coff_rsrc(resources):
    """A COFF object holding a .rsrc section, for GNU ld (which can't read .res files).

    resources: {type_id: [(name_id, bytes), ...]}, all with language 0x0409.
    """
    types = sorted(resources)
    # Layout: root dir, one dir per type, one dir per name, then data entries, then blobs.
    def dir_size(n):
        return 16 + 8 * n

    off = dir_size(len(types))
    type_off = {}
    for t in types:
        type_off[t] = off
        off += dir_size(len(resources[t]))
    name_off = {}
    for t in types:
        for n, _ in sorted(resources[t]):
            name_off[(t, n)] = off
            off += dir_size(1)
    entry_off = {}
    for t in types:
        for n, _ in sorted(resources[t]):
            entry_off[(t, n)] = off
            off += 16
    data_off = {}
    for t in types:
        for n, d in sorted(resources[t]):
            off = (off + 7) & ~7
            data_off[(t, n)] = off
            off += len(d)
    raw = bytearray(off)

    def put_dir(at, entries):
        struct.pack_into("<IIHHHH", raw, at, 0, 0, 0, 0, 0, len(entries))
        for k, (ident, target) in enumerate(entries):
            struct.pack_into("<II", raw, at + 16 + 8 * k, ident, target)

    put_dir(0, [(t, 0x80000000 | type_off[t]) for t in types])
    relocs = []
    for t in types:
        put_dir(type_off[t], [(n, 0x80000000 | name_off[(t, n)]) for n, _ in sorted(resources[t])])
        for n, d in sorted(resources[t]):
            put_dir(name_off[(t, n)], [(0x0409, entry_off[(t, n)])])
            e = entry_off[(t, n)]
            struct.pack_into("<IIII", raw, e, data_off[(t, n)], len(d), 0, 0)
            relocs.append(e)  # OffsetToData becomes an RVA at link time
            raw[data_off[(t, n)]:data_off[(t, n)] + len(d)] = d

    hdr_size = 20 + 40
    raw_ptr = hdr_size
    reloc_ptr = raw_ptr + len(raw)
    sym_ptr = reloc_ptr + 10 * len(relocs)
    out = struct.pack("<HHIIIHH", 0x8664, 1, 0, sym_ptr, 2, 0, 0)
    out += struct.pack("<8sIIIIIIHHI", b".rsrc", 0, 0, len(raw), raw_ptr, reloc_ptr, 0, len(relocs), 0,
                       0x40000040 | 0x00300000)
    out += bytes(raw)
    for r in relocs:
        out += struct.pack("<IIH", r, 0, 3)  # IMAGE_REL_AMD64_ADDR32NB against symbol 0
    out += struct.pack("<8sIhHBB", b".rsrc", 0, 1, 0, 3, 1)  # section symbol + 1 aux
    out += struct.pack("<IHHIHB3s", len(raw), len(relocs), 0, 0, 0, 0, b"")
    out += struct.pack("<I", 4)  # empty string table
    return out


if __name__ == "__main__":
    main()
