import collections
import os
import random
import re
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).parents[1]
UNUSABLE = re.compile(r"^(cps|rfe|srs|smc|dbg|hint|ldrsbt|ldrsht|ldrht|strht|fldm\w*x|fstm\w*x|msr\w* spsr, "
                      r"|vmrs\w* \w+, mvfr|\w+ p1[01], |(ldrd|strd)\w* lr, |vcvt\S+ .*#-?\d)")


def has_wrong_fixed_bits(word):
    is_small_load = word & 0x0E40_0090 == 0x90 and word >> 5 & 3 != 0
    is_half_multiply = word & 0x0F60_0090 == 0x0160_0080 or word & 0x0F60_00B0 == 0x0120_00A0
    is_move = word & 0x0DE0_0000 in (0x01A0_0000, 0x01E0_0000)
    return bool(is_small_load and word >> 8 & 0xF or is_half_multiply and word >> 12 & 0xF or is_move and word >> 16 & 0xF)


def ours(words):
    with tempfile.TemporaryDirectory() as folder:
        source, target = Path(folder, "words"), Path(folder, "lines")
        source.write_bytes(struct.pack(f"<{len(words)}I", *words))
        environment = os.environ | {"R3F_WORDS": str(source), "R3F_LINES": str(target)}
        subprocess.run(["cargo", "test", "-q", "-p", "r3f", "disassemble_a_file", "--", "--ignored"], cwd=ROOT,
                       env=environment, check=True, capture_output=True)
        return target.read_text().split("\n")


def theirs(words):
    source = "\n".join(" ".join(f"0x{byte:02x}" for byte in struct.pack("<I", word)) for word in words)
    command = ["llvm-mc", "--disassemble", "--triple=armv6k", "--mattr=+vfp2,+dsp"]
    result = subprocess.run(command, input=source, capture_output=True, text=True)
    bad, dubious = set(), set()
    for line, kind in re.findall(r"<stdin>:(\d+):\d+: warning: (.*)", result.stderr):
        (dubious if "potentially undefined" in kind else bad).add(int(line) - 1)
    texts = iter(line.strip().replace("\t", " ") for line in result.stdout.splitlines() if line.startswith("\t"))
    texts = (text for text in texts if not text.startswith(".text"))
    return [None if index in bad else (next(texts), index in dubious) for index in range(len(words))]


def expand(match):
    letter, first, last = match.groups()
    return ", ".join(f"{letter}{index}" for index in range(int(first), int(last) + 1))


def normalize(text, word):
    text = re.sub(r"\b([rsd])(\d+)-[rsd](\d+)", expand, text)
    text = re.sub(r"#(-?)0x([0-9A-Fa-f]+)", lambda m: f"#{m[1]}{int(m[2], 16)}", text)
    text = re.sub(r"#(\d+), #(\d+)$", lambda m: f"#{rotate(int(m[1]), int(m[2]))}" if is_rotated(word) else m[0], text)
    if is_rotated(word):
        text = re.sub(r"#-(\d+)$", lambda m: f"#{(1 << 32) - int(m[1])}", text)
    return text.lower().replace(", #0]!", "]!")


def is_rotated(word):
    return word >> 25 & 7 == 1


def rotate(value, amount):
    return (value >> amount | value << 32 - amount) & 0xFFFFFFFF


def signed(value):
    return value - (1 << 32) if value >> 31 else value


def to_absolute(text, word):
    text = re.sub(r"pc, #(\d+), #(\d+)$", lambda m: f"pc, #{rotate(int(m[1]), int(m[2]))}", text)
    if re.match(r"(bl?|blx)(eq|ne|hs|lo|mi|pl|vs|vc|hi|ls|ge|lt|gt|le)? #", text):
        return re.sub(r"#(-?\d+)", lambda m: f"0x{int(m[1]) + 8 + word_is_thumb(word) & 0xFFFFFFFF:08X}", text)
    address = re.match(r"(add|sub)(\w*) (\w+), pc, #(-?\d+)$", text)
    if address and not address[2].startswith("s"):
        name, condition, register, value = address.groups()
        value = 8 + int(value) if name == "add" else 8 - int(value)
        return f"adr{condition} {register}, 0x{value & 0xFFFFFFFF:08X}"
    return text


def word_is_thumb(word):
    return 1 if word >> 28 == 0xF else 0


def generate(count, seed):
    chance = random.Random(seed)
    for index in range(count):
        word = chance.getrandbits(32)
        if index % 8:
            word = word & 0x0FFF_FFFF | 0xE000_0000
        if index % 3 == 0:
            word = word & ~0xF00 | chance.choice((0, 0xF00))
        if index % 5 == 0:
            word = word & ~0xF0000 | chance.choice((0, 0xF0000))
        if index % 7 == 0:
            word = word & ~0xF000 | chance.choice((0, 0xF000))
        if index % 11 == 0:
            word = word & ~0xF | chance.choice((0, 0xF))
        yield word


def main():
    count, seed = (int(argument) for argument in (sys.argv[1:] + ["200000", "1"][len(sys.argv) - 1:]))
    words = list(generate(count, seed))
    differences = collections.defaultdict(list)
    compared = 0
    for word, mine, other in zip(words, ours(words), theirs(words)):
        mine = normalize(mine, word)
        is_unknown = mine.startswith(".word")
        if other is None:
            if not is_unknown:
                differences["LLVM は読めない"].append((word, mine, None))
            continue
        text, is_dubious = other
        text = normalize(to_absolute(text, word), word)
        if is_unknown and (is_dubious or UNUSABLE.match(text) or has_wrong_fixed_bits(word)):
            continue
        compared += 1
        if mine != text:
            differences[text.split(" ")[0] if is_unknown else "書き方が違う"].append((word, mine, text))
    for kind, items in sorted(differences.items(), key=lambda item: -len(item[1])):
        print(f"{kind}: {len(items)}件")
        for word, mine, text in items[:4]:
            print(f"    {word:08X}  R3F: {mine:40}  LLVM: {text}")
    total = sum(map(len, differences.values()))
    print(f"{compared}個を突き合わせ、違いは{total}件")
    sys.exit(total > 0)


if __name__ == "__main__":
    main()
