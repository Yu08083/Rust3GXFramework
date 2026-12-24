import struct
import sys
from pathlib import Path

HEIGHT = 12


def read_bdf(path):
    glyphs, code, rows, box = {}, None, None, None
    for line in path.read_text(encoding="latin-1").splitlines():
        if line.startswith("ENCODING"):
            code = int(line.split()[1])
        elif line.startswith("BBX"):
            box = [int(value) for value in line.split()[1:]]
        elif line == "BITMAP":
            rows = []
        elif line == "ENDCHAR":
            glyphs[code] = (box, rows)
            rows = None
        elif rows is not None:
            rows.append(int(line, 16) >> (len(line) * 4 - box[0]))
    return glyphs


def pack(glyph, width, descent):
    (box_width, box_height, left, bottom), rows = glyph
    bits = 0
    for index, row in enumerate(rows):
        y = bottom + box_height - 1 - index + descent
        for x in range(box_width):
            if row >> (box_width - 1 - x) & 1:
                bits |= 1 << ((left + x) * HEIGHT + y)
    return bits.to_bytes(width * HEIGHT // 8, "little")


def jis_to_unicode(code):
    return ord(bytes([(code >> 8) | 0x80, (code & 0xFF) | 0x80]).decode("euc_jp"))


WINDOWS_ALIASES = {
    0x301C: 0xFF5E, 0x2016: 0x2225, 0x2212: 0xFF0D,
    0x00A2: 0xFFE0, 0x00A3: 0xFFE1, 0x00AC: 0xFFE2, 0x2014: 0x2015,
}


def main(source):
    here = Path(__file__).parent
    ascii_glyphs = read_bdf(source / "shnm6x12a.bdf")
    kana_glyphs = read_bdf(source / "shnm6x12r.bdf")
    half = [ascii_glyphs[code] for code in range(0x20, 0x7F)]
    half += [kana_glyphs[code] for code in range(0xA1, 0xE0)]
    (here / "half.bin").write_bytes(b"".join(pack(glyph, 6, 2) for glyph in half))

    kanji_glyphs = read_bdf(source / "shnmk12.bdf")
    full = {jis_to_unicode(code): pack(glyph, 12, 2) for code, glyph in kanji_glyphs.items()}
    for standard, windows in WINDOWS_ALIASES.items():
        found = full.get(standard) or full.get(windows)
        if found:
            full[standard] = full[windows] = found

    codes = sorted(full)
    header = struct.pack(f"<H{len(codes)}H", len(codes), *codes)
    (here / "full.bin").write_bytes(header + b"".join(full[code] for code in codes))
    print(f"半角 {len(half)} 文字, 全角 {len(codes)} 文字")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
