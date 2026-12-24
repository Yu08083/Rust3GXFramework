import hashlib
import os
import struct
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).parents[2]
TARGET = "arm-unknown-linux-gnueabihf"
TITLE_ID = 0x0004_0000_0008_6300
PAGE, MEDIA_UNIT = 0x1000, 0x200


def compile_game():
    script = Path(__file__).parent / "game/link.ld"
    flags = ["-Clinker-flavor=ld.lld", "-Crelocation-model=static", "-Crelro-level=off", "-Ctarget-cpu=mpcore",
             "-Clink-arg=--no-eh-frame-hdr", f"-Clink-arg=-T{script}"]
    environment = os.environ | {"CARGO_ENCODED_RUSTFLAGS": "\x1f".join(flags),
                                "CARGO_TARGET_ARM_UNKNOWN_LINUX_GNUEABIHF_LINKER": "rust-lld"}
    subprocess.run(["cargo", "build", "-q", "--release", "-p", "game", "--target", TARGET],
                   cwd=ROOT, env=environment, check=True)
    return (ROOT / "target" / TARGET / "release/game").read_bytes()


def segments(elf):
    offset, = struct.unpack_from("<I", elf, 28)
    size, count = struct.unpack_from("<HH", elf, 42)
    for index in range(count):
        kind, start, address, _, length, memory, *_ = struct.unpack_from("<8I", elf, offset + index * size)
        if kind == 1:
            yield address, elf[start:start + length], memory


def pad(data, unit):
    return data + bytes(-len(data) % unit)


def extended_header(parts, stack=0x4000):
    text, rodata, data = parts
    pages = lambda part: len(pad(part[1], PAGE)) // PAGE
    info = lambda part: struct.pack("<III", part[0], pages(part), len(part[1]))
    code = b"R3FGAME\0" + bytes(8) + info(text) + struct.pack("<I", stack) + info(rodata) + bytes(4) + info(data)
    code += struct.pack("<I", data[2] - len(data[1]))
    system = struct.pack("<QQ", 0, TITLE_ID) + bytes(0x30)
    local = struct.pack("<QIBBBB", TITLE_ID, 2, 0, 0, 1 << 2, 0x30)
    local = (local + bytes(0x170))[:0x170]
    every_call = [0xF000_0000 | index << 24 | 0xFF_FFFF for index in range(8)]
    kernel = every_call + [0xFE00_0200, 0xFC00_0238, 0xFF00_0100]
    kernel = struct.pack(f"<{len(kernel)}I", *kernel).ljust(28 * 4, b"\xFF") + bytes(16)
    access = local + kernel + bytes(15) + b"\x02"
    header = code + bytes(0x180) + system + access
    assert len(header) == 0x400, hex(len(header))
    return header + bytes(0x200) + access


def make(elf):
    parts = list(segments(elf))
    assert [address % PAGE for address, *_ in parts] == [0, 0, 0] and len(parts) == 3
    code = b"".join(pad(content, PAGE) for _, content, _ in parts)
    extended = extended_header(parts)

    files = struct.pack("<8sII", b".code", 0, len(code)).ljust(0x100, b"\0")
    exefs = pad(files + bytes(7 * 0x20) + hashlib.sha256(code).digest() + code, MEDIA_UNIT)

    exefs_at = 0x200 + len(extended)
    units = lambda size: size // MEDIA_UNIT
    total = units(exefs_at + len(exefs))
    header = b"NCCH" + struct.pack("<IQHHIQ", total, TITLE_ID, 0x3030, 2, 0, TITLE_ID) + bytes(0x30)
    header += b"CTR-P-R3FG".ljust(16, b"\0") + hashlib.sha256(extended[:0x400]).digest()
    header += struct.pack("<II", 0x400, 0) + bytes([0, 0, 0, 0, 1, 0b11, 0, 0b110])
    header += struct.pack("<10I", 0, 0, 0, 0, units(exefs_at), units(len(exefs)), 1, 0, 0, 0) + bytes(8)
    header += hashlib.sha256(exefs[:MEDIA_UNIT]).digest() + bytes(0x20)
    assert len(header) == 0x100, hex(len(header))
    return bytes(0x100) + header + extended + exefs


if __name__ == "__main__":
    Path(sys.argv[1]).write_bytes(make(compile_game()))
