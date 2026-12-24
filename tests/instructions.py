import os
import random
import re
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

from disassembler import ROOT, theirs
from unicorn import (UC_ARCH_ARM, UC_HOOK_MEM_READ, UC_HOOK_MEM_WRITE, UC_MEM_WRITE, UC_MODE_ARM, Uc, UcError,
                     arm_const)

CODE, DATA, DATA_SIZE = 0x0010_0000, 0x0800_0000, 0x10_0000
REGISTERS = [getattr(arm_const, f"UC_ARM_REG_R{index}") for index in range(13)]
REGISTERS += [arm_const.UC_ARM_REG_SP, arm_const.UC_ARM_REG_LR]
PC, CPSR = arm_const.UC_ARM_REG_PC, arm_const.UC_ARM_REG_CPSR
CONTENT = struct.pack(f"<{DATA_SIZE // 4}I", *((DATA + offset) ^ DATA for offset in range(0, DATA_SIZE, 4)))


def machine():
    cpu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
    cpu.ctl_set_cpu_model(arm_const.UC_CPU_ARM_11MPCORE)
    cpu.reg_write(arm_const.UC_ARM_REG_C1_C0_2, 0xF << 20)
    cpu.reg_write(arm_const.UC_ARM_REG_FPEXC, 1 << 30)
    cpu.mem_map(CODE, 0x1000)
    cpu.mem_map(DATA, DATA_SIZE)
    return cpu


def random_word(chance):
    word = chance.getrandbits(32) & 0x0FFF_FFFF
    condition = chance.choice([0xE] * 6 + list(range(15))) << 28
    kind = chance.randrange(10)
    if kind < 2:
        word = word & 0x01FF_FFFF | 0x0400_0000
    elif kind == 2:
        word = word & 0x01FF_FFEF | 0x0600_0000
        word &= ~0x0E00
    elif kind == 3:
        word = word & 0x01FF_FFFF & ~0x90 | 0x90
        if chance.random() < 0.7:
            word &= ~0xF00
        else:
            word = word & ~0xF60 | 0x0180_0F00
            if word >> 20 & 1:
                word |= 0xF
    elif kind == 4:
        word = word & 0x01BF_FFFF | 0x0800_0000
    elif kind == 5:
        word = word & 0x01FF_FF3F | 0x0C00_0000 | 0x0A00
        word = word & ~0xF00 | chance.choice([0xA00, 0xB00])
    elif kind == 6:
        word = chance.choice([word & 0x01FF_FFFF | 0x0A00_0000, 0x012F_FF10 | word & 0xF, 0x012F_FF30 | word & 0xF])
    elif kind == 7:
        word = word & 0x03EF_FFFF & ~(0x90 if not word >> 25 & 1 else 0) | 0xF000
    if kind in (0, 1, 2, 4) and chance.random() < 0.3:
        word |= 0x0010_0000 | (0x8000 if kind == 4 else 0xF000)
    return condition | word


def run(cpu, word, chance):
    pc = CODE + 0x800
    cpu.mem_write(DATA, CONTENT)
    cpu.mem_write(pc, struct.pack("<I", word))
    cpu.ctl_remove_cache(pc, pc + 4)
    pointer = lambda: DATA + DATA_SIZE // 2 + chance.randrange(-0x800, 0x800) * 4
    before = [chance.choice([pointer(), pointer(), chance.randrange(0x40) * 4]) for _ in REGISTERS]
    cpsr = 0x1D3 | chance.getrandbits(4) << 28
    for register, value in zip(REGISTERS, before):
        cpu.reg_write(register, value)
    cpu.reg_write(CPSR, cpsr)
    events = []
    hook = cpu.hook_add(UC_HOOK_MEM_READ | UC_HOOK_MEM_WRITE,
                        lambda _cpu, kind, address, size, _value, _data: events.append((kind, address, size)))
    try:
        cpu.emu_start(pc, 0, count=1)
    except UcError:
        return None
    finally:
        cpu.hook_del(hook)
    if word & 0x0F90_0FF0 == 0x0180_0F90 and not events:
        return None
    after = [cpu.reg_read(register) for register in REGISTERS]
    next_pc = cpu.reg_read(PC) | cpu.reg_read(CPSR) >> 5 & 1
    writes = any(kind == UC_MEM_WRITE for kind, _, _ in events)
    reads = any(kind != UC_MEM_WRITE for kind, _, _ in events)
    start = min((address for _, address, _ in events), default=0)
    end = max((address + size for _, address, size in events), default=0)
    if reads and next_pc != pc + 4 and (start % 4 or start < DATA):
        return None
    return [word, pc, cpsr & 0xFFFF_FFFF, *before, *after, next_pc, int(reads), int(writes), start, end - start]


def is_dubious(word):
    kind, base, data = word >> 25 & 7, word >> 16 & 0xF, word >> 12 & 0xF
    if word & 0x0DB0_F000 == 0x0120_F000 and (kind == 1 or not word & 0x90):
        return True
    writes_back = word >> 21 & 1 or not word >> 24 & 1
    is_load = word >> 20 & 1
    if kind == 4:
        return base == 15 or (writes_back and word >> base & 1) or word >> 22 & 1
    if kind == 6:
        is_transfer = word & 0x0FE0_0000 == 0x0C40_0000
        return (base == 15 and writes_back or word >> 8 & 1 and word & 1
                or is_transfer and 15 in (base, data))
    if kind in (0, 1) and data == 15 and is_load and word >> 23 & 3 != 2 and word & 0x90 != 0x90:
        return True
    if kind in (2, 3) or kind == 0 and word & 0x90 == 0x90:
        index = word & 0xF if kind != 2 else None
        is_wide = kind == 0 and word >> 5 & 3 in (2, 3) and not is_load
        return (writes_back and base in (data, 15, index) or index == 15 or is_wide and (data % 2 or data == 14)
                or is_wide and writes_back and base == data + 1 or data == 15 and (kind == 0 or word >> 22 & 1)
                or kind == 3 and word >> 4 & 1 or not word >> 24 & 1 and word >> 21 & 1)
    is_half_multiply = word & 0x0F90_0090 == 0x0100_0080
    if is_half_multiply or kind == 0 and word & 0x10 and not word & 0x0FFF_FFD0 == 0x012F_FF10:
        return 15 in (base, data, word & 0xF, word >> 8 & 0xF)
    return False


def main():
    count, seed = (int(argument) for argument in (sys.argv[1:] + ["20000", "1"][len(sys.argv) - 1:]))
    chance = random.Random(seed)
    words = [random_word(chance) for _ in range(count)]
    known = theirs(words)
    words = [word for word, text in zip(words, known) if text and not text[1] and not is_dubious(word)]
    cpu = machine()
    cases = [case for word in words if (case := run(cpu, word, chance))]
    print(f"{count}個のうち、{len(cases)}個を実行した")
    print(f"  メモリの読み書き {sum(bool(case[-4] or case[-3]) for case in cases)}個、"
          f"分岐など {sum(case[-5] != case[1] + 4 for case in cases)}個")
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder, "cases")
        path.write_text("\n".join(" ".join(f"{value:x}" for value in case) for case in cases))
        result = subprocess.run(
            ["cargo", "test", "-q", "-p", "r3f", "check_a_file", "--", "--ignored", "--nocapture"], cwd=ROOT,
            env=os.environ | {"R3F_CASES": str(path)}, capture_output=True, text=True)
    lines = [line for line in (result.stdout + result.stderr).splitlines() if any(
        mark in line for mark in ("わからない", "left", "right", "panicked", "assertion", "変わった"))]
    print("\n".join(lines[:12]))
    for line in lines:
        if "failed: " in line or "変わった: " in line:
            word = int(re.split("failed: |変わった: ", line)[1].split()[0], 16)
            print(f"  {word:08X} {theirs([word])[0]}")
    sys.exit(result.returncode)


if __name__ == "__main__":
    main()
