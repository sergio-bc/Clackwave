"""Generate the Clackwave application icon (multi-size Windows .ico + 256px PNG).

Pure Python (stdlib only). Shapes are defined as signed-distance functions and supersampled
for clean antialiasing:
  - rounded red-gradient tile (brand accent)
  - white mechanical keycap glyph (top face + lower lip)
Run from the project root:  python -B scripts/make_icon.py
"""
import math
import os
import struct
import zlib

OUT_DIR = os.path.join("assets", "icons")
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]


def clamp(x, a=0.0, b=1.0):
    return a if x < a else b if x > b else x


def sd_round_rect(px, py, cx, cy, hw, hh, r):
    qx = abs(px - cx) - (hw - r)
    qy = abs(py - cy) - (hh - r)
    ax = max(qx, 0.0)
    ay = max(qy, 0.0)
    return math.hypot(ax, ay) + min(max(qx, qy), 0.0) - r


def blend(dst, src, alpha):
    # src/dst are (r,g,b) floats 0..255; alpha 0..1
    return (
        dst[0] + (src[0] - dst[0]) * alpha,
        dst[1] + (src[1] - dst[1]) * alpha,
        dst[2] + (src[2] - dst[2]) * alpha,
    )


def sample(u, v):
    """Return (r,g,b,a) floats for normalized coordinates u,v in [0,1]."""
    # Rounded tile background, margin 0.025, radius 0.24.
    d_tile = sd_round_rect(u, v, 0.5, 0.5, 0.475, 0.475, 0.225)
    if d_tile > 0.004:
        return (0.0, 0.0, 0.0, 0.0)
    aa_tile = clamp(0.5 - d_tile / 0.012)
    # Vertical gradient #FF6C6C -> #D93642.
    t = clamp((v - 0.03) / 0.94)
    top = (255.0, 108.0, 108.0)
    bot = (214.0, 51.0, 65.0)
    col = tuple(top[i] + (bot[i] - top[i]) * t for i in range(3))
    # Soft diagonal sheen in the top-left.
    sheen = clamp(1.0 - (math.hypot(u - 0.22, v - 0.12) / 0.62)) ** 2 * 0.22
    col = blend(col, (255.0, 255.0, 255.0), sheen)

    # Keycap top face (white rounded rect).
    fx, fy, fhw, fhh, fr = 0.5, 0.395, 0.265, 0.195, 0.085
    # Soft shadow under the face.
    d_shadow = sd_round_rect(u, v, fx, fy + 0.045, fhw + 0.012, fhh + 0.004, fr + 0.015)
    if d_shadow < 0.004:
        col = blend(col, (60.0, 8.0, 14.0), clamp(0.5 - d_shadow / 0.012) * 0.28)
    d_face = sd_round_rect(u, v, fx, fy, fhw, fhh, fr)
    if d_face < 0.004:
        a = clamp(0.5 - d_face / 0.012)
        # Very subtle top-to-bottom shading on the keycap face.
        ft = clamp((v - (fy - fhh)) / (2.0 * fhh))
        face = (255.0 - 3.0 * ft, 255.0 - 3.0 * ft, 255.0 - 1.0 * ft)
        col = blend(col, face, a)
        # Inner bottom accent groove (gives a keycap-sculpt hint).
        d_groove = sd_round_rect(u, v, fx, fy + 0.125, 0.165, 0.024, 0.024)
        if d_groove < 0.004:
            ga = clamp(0.5 - d_groove / 0.01) * 0.055
            col = blend(col, (0.0, 0.0, 0.0), ga)
    # Lower lip bar of the keycap.
    d_lip = sd_round_rect(u, v, 0.5, 0.732, 0.225, 0.050, 0.042)
    if d_lip < 0.004:
        a = clamp(0.5 - d_lip / 0.012) * 0.94
        col = blend(col, (255.0, 255.0, 255.0), a)

    return (col[0], col[1], col[2], 255.0 * aa_tile)


def render(size):
    ss = 4 if size <= 64 else (3 if size <= 128 else 2)
    pixels = bytearray(size * size * 4)
    inv = 1.0 / (size * ss)
    for y in range(size):
        for x in range(size):
            sr = sg = sb = sa = 0.0
            for sy in range(ss):
                vv = (y * ss + sy + 0.5) * inv
                for sx in range(ss):
                    uu = (x * ss + sx + 0.5) * inv
                    r, g, b, a = sample(uu, vv)
                    # premultiply
                    af = a / 255.0
                    sr += r * af
                    sg += g * af
                    sb += b * af
                    sa += a
            n = ss * ss
            sa /= n
            if sa > 0.01:
                inv_a = 255.0 / (sa * n) * n / n  # average premultiplied color / avg alpha
                # correct: sr currently sum(r*a/255); avg premult = sr/n; alpha = sa/255
                r = (sr / n) / (sa / 255.0)
                g = (sg / n) / (sa / 255.0)
                b = (sb / n) / (sa / 255.0)
            else:
                r = g = b = 0.0
            i = (y * size + x) * 4
            pixels[i] = int(clamp(r, 0, 255) + 0.5)
            pixels[i + 1] = int(clamp(g, 0, 255) + 0.5)
            pixels[i + 2] = int(clamp(b, 0, 255) + 0.5)
            pixels[i + 3] = int(clamp(sa, 0, 255) + 0.5)
    return bytes(pixels)


def bmp_icon_image(size, rgba_top_down):
    # BITMAPINFOHEADER (40 bytes), height doubled (XOR + AND masks).
    header = struct.pack(
        "<IiiHHIIiiII",
        40,
        size,
        size * 2,
        1,
        32,
        0,
        size * size * 4,
        0,
        0,
        0,
        0,
    )
    xor = bytearray(size * size * 4)
    for y in range(size):
        src_row = y * size * 4
        dst_row = (size - 1 - y) * size * 4
        for x in range(size):
            si = src_row + x * 4
            di = dst_row + x * 4
            r, g, b, a = rgba_top_down[si : si + 4]
            xor[di + 0] = b
            xor[di + 1] = g
            xor[di + 2] = r
            xor[di + 3] = a
    # AND mask: 1 bpp, rows padded to 32 bits, all zero (alpha channel defines transparency).
    row_bytes = ((size + 31) // 32) * 4
    and_mask = bytes(row_bytes * size)
    return header + bytes(xor) + and_mask


def png_bytes(size, rgba):
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    raw = bytearray()
    for y in range(size):
        raw.append(0)
        raw.extend(rgba[y * size * 4 : (y + 1) * size * 4])
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b"")


def main():
    os.makedirs(OUT_DIR, exist_ok=True)
    images = []
    for size in SIZES:
        rgba = render(size)
        images.append((size, bmp_icon_image(size, rgba)))
        if size == 256:
            with open(os.path.join(OUT_DIR, "app.png"), "wb") as f:
                f.write(png_bytes(size, rgba))
        print(f"icon: {size}x{size} rendered")
    # ICO container.
    count = len(images)
    out = bytearray(struct.pack("<HHH", 0, 1, count))
    offset = 6 + 16 * count
    entries = bytearray()
    blob = bytearray()
    for size, data in images:
        w = 0 if size >= 256 else size
        entries.extend(struct.pack("<BBBBHHII", w, w, 0, 0, 1, 32, len(data), offset))
        blob.extend(data)
        offset += len(data)
    out.extend(entries)
    out.extend(blob)
    path = os.path.join(OUT_DIR, "app.ico")
    with open(path, "wb") as f:
        f.write(out)
    print(f"wrote {path} ({len(out)} bytes)")


if __name__ == "__main__":
    main()
