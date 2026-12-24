import random
import struct
from pathlib import Path

from ctr import GAME_HEAP, PHYSICAL, VRAM, Console

ROOT = Path(__file__).parents[2]
ELF = ROOT / "target/arm-unknown-linux-gnueabihf/release/r3f-test-plugin"
AREA = 0x400


def symbols(path):
    data = path.read_bytes()
    table, = struct.unpack_from("<I", data, 32)
    entry_size, count = struct.unpack_from("<HH", data, 46)
    sections = [struct.unpack_from("<10I", data, table + index * entry_size) for index in range(count)]
    found = {}
    for section in sections:
        if section[1] != 2:
            continue
        names = sections[section[6]][4]
        for at in range(section[4], section[4] + section[5], 16):
            name, value = struct.unpack_from("<II", data, at)
            end = data.index(b"\0", names + name)
            found[data[names + name:end].decode()] = value
    return found


def signed(word):
    return word - (1 << 32) if word >> 31 else word


def main():
    console = Console(ROOT / "dist/plugin.3gx")
    functions = symbols(ELF)
    rng = random.Random(1)
    sizes = list(range(0, 70)) + [96, 127, 128, 129, 255, 256, 300]

    def run(name, base, contents, arguments):
        console.cpu.mem_write(base, contents)
        result = console.call(functions[name], arguments)
        return result, bytes(console.cpu.mem_read(base, AREA))

    checks = 0
    for base in (GAME_HEAP, VRAM):
        for size in sizes:
            for _ in range(12):
                contents = rng.randbytes(AREA)
                a, b = rng.randrange(AREA - size), rng.randrange(AREA - size)
                expected = bytearray(contents)
                expected[a:a + size] = contents[b:b + size]
                got = run("memmove", base, contents, [base + a, base + b, size])
                assert got == (base + a, expected), ("memmove", a, b, size)
                if a + size <= b or b + size <= a:
                    got = run("memcpy", base, contents, [base + a, base + b, size])
                    assert got == (base + a, expected), ("memcpy", a, b, size)

                value = rng.randrange(1 << 32)
                expected = bytearray(contents)
                expected[a:a + size] = bytes([value & 0xFF]) * size
                got = run("memset", base, contents, [base + a, value, size])
                assert got == (base + a, expected), ("memset", a, value, size)

                same = bytearray(contents)
                same[b:b + size] = same[a:a + size]
                if size and rng.random() < 0.7:
                    same[b + rng.randrange(size)] ^= 1 << rng.randrange(8)
                left, right = bytes(same[a:a + size]), bytes(same[b:b + size])
                result, _ = run("memcmp", base, bytes(same), [base + a, base + b, size])
                assert (signed(result) > 0) == (left > right), ("memcmp", a, b, size)
                assert (signed(result) < 0) == (left < right), ("memcmp", a, b, size)
                checks += 1
        assert console.fault is None, console.fault
    print(f"memcpy / memmove / memset / memcmp: {checks} 通りの入力で一致（別名アドレス 0x{PHYSICAL:X} 以降を含む）")


if __name__ == "__main__":
    main()
