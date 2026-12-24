import struct


def bitmap(width, height, color, bits=24, top_down=False, compression=0):
    palette = b""
    if bits == 8:
        colors = sorted({color(x, y) for x in range(width) for y in range(height)})
        palette = b"".join(bytes([blue, green, red, 0]) for red, green, blue in colors).ljust(1024, b"\0")
        pixel = lambda x, y: bytes([colors.index(color(x, y))])
    else:
        pixel = lambda x, y: bytes(color(x, y)[::-1]) + (b"\xAA" if bits == 32 else b"")
    stride = (width * bits // 8 + 3) & ~3
    order = range(height) if top_down else range(height - 1, -1, -1)
    rows = b"".join(b"".join(pixel(x, y) for x in range(width)).ljust(stride, b"\0") for y in order)
    offset = 54 + len(palette)
    header = struct.pack("<2sIIIIiiHHIIIIII", b"BM", offset + len(rows), 0, offset, 40, width,
                         -height if top_down else height, 1, bits, compression, len(rows), 2835, 2835, 0, 0)
    return header + palette + rows


def parse(content):
    magic, size, _, offset, _, width, height, planes, bits, compression = struct.unpack_from("<2sIIIIiiHHI", content)
    assert (magic, size, planes, bits, compression) == (b"BM", len(content), 1, 24, 0)
    stride = (width * 3 + 3) & ~3

    def color(x, y):
        at = offset + (height - 1 - y) * stride + x * 3
        return tuple(content[at:at + 3][::-1])
    return (width, height), color
