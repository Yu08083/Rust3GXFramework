import struct

from ctr import DAMAGE, GAME_CODE, GAME_CONSTANTS, GAME_VARIABLES, KEYS
from harness import *

NOP = 0xE320F000
GO_TO, FIND_USES, FUNCTION_START, TRACE, STOP, FILL_WITH_NOP, CREATE_PATTERN, NAME = range(8)
RESTORE = FILL_WITH_NOP


def open_viewer(console, address, view=0):
    open_tool(console, TOOL_VIEWER)
    go_to(console, address)
    for _ in range(view):
        console.press("START")


def go_to(console, address):
    console.press("X")
    pick(console, GO_TO)
    type_number(console, f"{address:X}", HEX)


def ask(console, action):
    console.press("X")
    pick(console, action)


def test_memory_is_edited_in_every_size():
    console = start()
    target = GAME_HEAP + 0x3000
    console.write_words(target, [0x11223344, 0x55667788])
    open_viewer(console, target)
    console.press("A")
    retype(console, 2, "AA")
    assert console.read_word(target) == 0x112233AA
    console.press("Y")
    console.press("RIGHT")
    console.press("A")
    retype(console, 4, "BBCC")
    assert console.read_word(target) == 0xBBCC33AA
    console.press("Y")
    console.press("RIGHT")
    console.press("A")
    retype(console, 8, "DEADBEEF")
    assert console.read_words(target, 2) == [0xBBCC33AA, 0xDEADBEEF]
    close_menu(console)
    console.press("SELECT")
    console.run_frames(5)
    console.press("A")
    retype(console, 8, "1")
    assert console.read_words(target, 2) == [0xBBCC33AA, 1], "同じ場所から再開していない"


def test_pointers_can_be_followed_and_left():
    console = start()
    start_at, target = GAME_HEAP + 0x3000, GAME_HEAP + 0x9004
    console.write_words(start_at, [target])
    console.write_words(target, [0x11111111])
    open_viewer(console, start_at, 1)
    console.press("Y")
    console.press("A")
    retype(console, 8, "7F")
    assert console.read_word(target) == 0x7F
    console.press("B")
    console.press("A")
    retype(console, 8, "EE")
    assert console.read_word(start_at) == 0xEE, "元の場所に戻っていない"


def test_instructions_are_edited_safely():
    console = start()
    open_viewer(console, WALL_CHECK, 2)
    console.record.calls.clear()
    console.press("A")
    retype(console, 8, "E3A00007")
    assert console.read_word(WALL_CHECK) == 0xE3A00007
    assert any(call == 0x94 for call, _, _ in console.record.calls), "命令キャッシュをそろえていない"
    close_menu(console)
    assert console.call(WALL_CHECK, []) == 7


def test_missing_memory_is_shown_but_not_written():
    console = start()
    open_viewer(console, 0x0000_1000)
    for _ in range(3):
        console.press("A")
        console.press("A")
        for key in ("UP", "LEFT", "L", "R", "DOWN", "Y", "START"):
            console.press(key)
    close_menu(console)


def test_an_instruction_is_disabled_and_restored():
    console = start()
    open_viewer(console, DAMAGE + 0xC, 2)
    original = console.read_word(DAMAGE + 0xC)
    ask(console, FILL_WITH_NOP)
    assert console.read_word(DAMAGE + 0xC) == NOP
    ask(console, RESTORE)
    assert console.read_word(DAMAGE + 0xC) == original


def test_callers_are_found_and_opened():
    console = start()
    console.write_words(GAME_CONSTANTS + 0x40, [DAMAGE])
    open_viewer(console, DAMAGE, 2)
    ask(console, FIND_USES)
    picture(console, "uses")
    console.press("A")
    console.press("A")
    retype(console, 8, f"{NOP:X}")
    assert console.read_word(GAME_CODE + 0x18) == NOP, "呼び出し元を開いていない"
    console.press("B")
    console.press("DOWN")
    console.press("A")
    console.press("A")
    retype(console, 8, "0")
    assert console.read_word(GAME_CONSTANTS + 0x40) == 0, "表の中を開いていない"


def test_names_are_read_and_added():
    console = start()
    console.sd.add(HOME + "Symbols.txt", f"{DAMAGE:08X} Player_Damage\n".encode())
    open_viewer(console, WALL_CHECK, 2)
    ask(console, NAME)
    for letter in "hit":
        type_letter(console, letter)
    console.press("X")
    text = console.sd.read(HOME + "Symbols.txt").decode()
    assert text == f"{DAMAGE:08X} Player_Damage\n{WALL_CHECK:08X} hit\n", text
    console.press("B")
    console.press("DOWN")
    console.press("A")
    picture(console, "names")


def test_a_pattern_is_created():
    console = start()
    open_viewer(console, DAMAGE, 2)
    ask(console, CREATE_PATTERN)
    picture(console, "pattern")
    text = console.sd.read(HOME + "Signatures.txt").decode()
    assert text == f'// {DAMAGE:08X} \nProcess::find("E59F2??? E92D4010")\n\n', text


def test_every_view_can_be_looked_at():
    console = start()
    target = GAME_HEAP + 0x3000
    values = [0, DAMAGE, GAME_HEAP + 0x9000, struct.unpack("<I", struct.pack("<f", 87.25))[0],
              struct.unpack("<I", b"GARC")[0], 1234, 0xFFFF_FFF6, GAME_VARIABLES + 4]
    console.write_words(target, values)
    console.sd.add(HOME + "Symbols.txt", f"{DAMAGE:08X} Player_Damage\n{target:08X} g_player\n".encode())
    open_viewer(console, target)
    picture(console, "view_bytes")
    console.press("START")
    picture(console, "view_words")
    go_to(console, DAMAGE)
    console.press("START")
    picture(console, "view_code")
    console.press("X")
    picture(console, "view_actions")


if __name__ == "__main__":
    run_tests(globals())
