import random
import struct

from ctr import DAMAGE, GAME_CODE, GAME_DAMAGE, RETURN, SCRATCH
from harness import *
from test_plugin import FUNCTIONS, SHORT_FUNCTIONS
from unicorn import arm_const

NOP = 0xE320F000
TARGET = GAME_CODE + 0x1000
INTEGERS = [getattr(arm_const, f"UC_ARM_REG_R{index}") for index in range(13)]
OTHERS = [arm_const.UC_ARM_REG_SP, arm_const.UC_ARM_REG_LR]
FRACTIONS = [getattr(arm_const, f"UC_ARM_REG_S{index}") for index in range(32)]
STATUS = [arm_const.UC_ARM_REG_CPSR, arm_const.UC_ARM_REG_FPSCR]
EVERYTHING = INTEGERS + OTHERS + FRACTIONS + STATUS


def with_probe(address, kind=0, has_room=True, words=None):
    console = start(has_room=has_room)
    if words:
        console.write_words(TARGET, words)
    console.write_words(HOOK_TARGET, [address])
    console.write_words(PROBE_KIND, [kind])
    open_others(console, PROBE)
    close_menu(console)
    console.run_frames(1)
    return console


def recorded(console):
    names = ["hits", "pc", "cpsr", "sp", "lr", "s0", "s15"] + [f"r{index}" for index in range(13)]
    return dict(zip(names, console.read_words(PROBE_RESULT, len(names))))


def code_length(words):
    returns = [index for index, word in enumerate(words) if word in (0xE12FFF1E, 0xE8BD8010)]
    return returns[-1] + 1


def test_functions_work_with_a_probe_at_any_instruction():
    inputs = [(0, 0), (5, 1), (6, 2), (0xFFFFFFFF, 3)]
    count = 0
    for name, _assembly, words in FUNCTIONS + SHORT_FUNCTIONS:
        plain = start()
        plain.write_words(TARGET, words)
        expected = [plain.call(TARGET, arguments) for arguments in inputs]
        for index in range(code_length(words)):
            if words[0] == 0xE51FF004 and index == 1:
                continue
            address = TARGET + index * 4
            console = with_probe(address, words=words)
            assert console.read_word(address) >> 24 == 0xEA, (name, index)
            actual = [console.call(TARGET, arguments) for arguments in inputs]
            assert actual == expected, (name, index, expected, actual)
            result = recorded(console)
            assert result["hits"] == 0 or result["pc"] == address, (name, index, result)
            count += 1
    print(f"    {count} か所に割り込んだ")


def test_nothing_changes_for_the_game():
    chance = random.Random(1)
    for has_room in (True, False):
        console = with_probe(TARGET, has_room=has_room, words=[NOP, NOP, 0xE12FFF1E])
        mode = console.cpu.reg_read(arm_const.UC_ARM_REG_CPSR) & 0x7FFFFF & ~0xF0000
        for round in range(50):
            before = {register: chance.getrandbits(32) for register in INTEGERS + FRACTIONS}
            before |= {arm_const.UC_ARM_REG_SP: SCRATCH + 0xF00 - 4 * (round % 3), arm_const.UC_ARM_REG_LR: RETURN,
                       arm_const.UC_ARM_REG_CPSR: mode | chance.getrandbits(5) << 27 | chance.getrandbits(4) << 16,
                       arm_const.UC_ARM_REG_FPSCR: chance.choice([0, 0x03C00010, 0x00030000, 0xF3370000])}
            for register, value in before.items():
                console.cpu.reg_write(register, value)
            kept = {register: console.cpu.reg_read(register) for register in EVERYTHING}
            console.execute(TARGET)
            after = {register: console.cpu.reg_read(register) for register in EVERYTHING}
            assert after == kept, {register: (kept[register], after[register])
                                   for register in EVERYTHING if kept[register] != after[register]}
        result = recorded(console)
        assert result["hits"] == 50 and result["pc"] == TARGET and result["lr"] == RETURN
        assert [result[f"r{index}"] for index in range(13)] == [before[register] for register in INTEGERS]
        assert result["sp"] == before[arm_const.UC_ARM_REG_SP]
        assert result["cpsr"] & 0xF80F0000 == before[arm_const.UC_ARM_REG_CPSR] & 0xF80F0000
        assert (result["s0"], result["s15"]) == (before[FRACTIONS[0]], before[FRACTIONS[15]])


def test_registers_can_be_changed():
    console = with_probe(DAMAGE + 0x10, kind=1)
    assert damage(console) == 500 + GAME_DAMAGE[-1]
    toggle_off(console)
    assert damage(console) == NORMAL_DAMAGE and console.read_words(DAMAGE, len(GAME_DAMAGE)) == GAME_DAMAGE

    console = with_probe(TARGET, kind=2, words=[0xEE100A10, 0xE12FFF1E])
    assert console.call(TARGET, [0]) == struct.unpack("<I", struct.pack("<f", 2.5))[0]


def toggle_off(console):
    open_menu(console)
    console.press("A")
    close_menu(console)
    console.run_frames(1)


def test_an_instruction_can_be_skipped():
    console = with_probe(DAMAGE + 0x10, kind=3)
    assert damage(console) == 100 * 2 + 7


def test_jump_tables_are_supported():
    cases = TARGET + 6 * 4
    words = [0xE3500003, 0x379FF100, 0xEA000009, cases, cases + 8, cases + 16]
    for number in (10, 11, 12, 13):
        words += [0xE3A00000 | number, 0xE12FFF1E]
    words[2] = 0xEA000000 | (6 + 3 * 2 - 2 - 2)
    for index in range(3):
        console = with_probe(TARGET + index * 4, words=words)
        assert console.read_word(TARGET + index * 4) >> 24 == 0xEA
        assert [console.call(TARGET, [value]) for value in range(5)] == [10, 11, 12, 13, 13], index


def test_impossible_places_are_explained():
    words = [0xE1902F9F, 0xE2822001, 0xE1803F92, 0xE12FFF1E]
    for index in (1, 2):
        console = with_probe(TARGET + index * 4, words=words)
        assert console.read_words(TARGET, 4) == words
        open_menu(console)
        assert color_count(console, RED, BOTTOM_NOTE) > 0, "理由が出ていない"
    console = with_probe(TARGET, words=words)
    console.write_words(GAME_HEAP + 0x5000, [7])
    console.call(TARGET, [GAME_HEAP + 0x5000])
    assert console.read_word(GAME_HEAP + 0x5000) == 8 and recorded(console)["hits"] == 1


def test_a_hit_is_cheap():
    console = with_probe(TARGET, words=[NOP, 0xE12FFF1E])
    before = console.instructions
    console.call(TARGET, [0])
    print(f"    1回の割り込みで、記録も含めて {console.instructions - before} 命令")


if __name__ == "__main__":
    run_tests(globals())
