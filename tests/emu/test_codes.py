from ctr import GAME_CODE
from harness import *

CHEATS = HOME + "cheats.txt"
TARGET = GAME_HEAP + 0x800
CODES = """# メモ
[コインを増やす]
{毎フレーム1ずつ増えます}
D3000000 08000100
F1000000 00000001
D2000000 00000000

[壁抜け]
E0100300 00000008
E3A00000 E12FFF1E

[計算]
F0F00000 00000010
E3A00005 E5860000
E58A0004 E12FFF1E
D6000001 08000800
D3000000 00000000
D9000000 01E81004
D6000000 08000804

[読めない]
B1000000 00000000

[見出し]
[探す]
D3000000 00100000
FE000004 00001000
E0840001 00000000
DF000000 00020000
D3000000 00000000
D6000000 08000808
D0000000 00000000
"""
COINS_UP, WALLS, NATIVE, UNREADABLE, HEADING, FINDER = range(6)
HEX = ["CDEF", "89AB", "4567", "0123"]


def with_codes(text=CODES, path=CHEATS):
    console = Console(PLUGIN)
    if text:
        console.sd.add(path, text.encode())
    console.game = console.boot()
    console.run_frames(5)
    return console


def switch(console, index):
    open_tool(console, TOOL_CODES)
    choose(console, index)
    for _ in range(index):
        console.press("UP")
    close_menu(console)
    console.press("SELECT")
    console.run_frames(4)
    console.press("B")
    console.press("B")
    console.press("B")
    console.run_frames(3)
    assert not console.game.is_locked


def test_codes_run_every_frame_while_on():
    console = with_codes()
    coins = lambda: console.read_word(COINS)
    assert coins() == 0
    switch(console, COINS_UP)
    before = coins()
    console.run_frames(10)
    assert 9 <= coins() - before <= 11, coins() - before
    switch(console, COINS_UP)
    before = coins()
    console.run_frames(10)
    assert coins() == before


def test_changed_instructions_come_back():
    console = with_codes()
    original = console.read_words(WALL_CHECK, 2)
    switch(console, WALLS)
    assert console.read_words(WALL_CHECK, 2) == [0xE3A00000, 0xE12FFF1E]
    assert console.call(WALL_CHECK, []) == 0
    synced = [arguments[:2] for call, arguments, thread in console.record.calls if call == 0x93]
    assert [WALL_CHECK, 8] in synced, "命令キャッシュをそろえていない"
    count = len(synced)
    console.run_frames(10)
    calls = [call for call, _, _ in console.record.calls if call == 0x93]
    assert len(calls) == count, "変わっていないのに、書き直している"
    switch(console, WALLS)
    assert console.read_words(WALL_CHECK, 2) == original


def test_a_code_and_a_cheat_cannot_change_the_same_place():
    console = with_codes()
    toggle(console, NO_CLIP_BY_NOP)
    open_tool(console, TOOL_CODES)
    choose(console, WALLS)
    close_menu(console)
    console.run_frames(3)
    assert console.read_word(WALL_CHECK) == 0xE320F000, "後から入れた方が上書きした"
    console.press("SELECT")
    console.run_frames(4)
    assert color_count(console, RED, BOTTOM_NOTE) > 50, "理由が表示されていない"


def test_embedded_instructions_run():
    console = with_codes()
    switch(console, NATIVE)
    console.run_frames(2)
    assert console.read_words(TARGET, 2) == [5, 5], console.read_words(TARGET, 2)


def test_found_places_are_remembered():
    console = with_codes()
    switch(console, FINDER)
    console.run_frames(3)
    assert console.read_word(TARGET + 8) == GAME_CODE + 0x20C
    plugin = measure_frames(console, 10)
    assert plugin < 20_000, f"毎フレーム探し直している（{plugin} 命令）"


def measure_frames(console, frames):
    plugin, total = console.thread("plugin"), [0]
    run_slice = console._run_slice

    def measured(thread):
        before = console.instructions
        run_slice(thread)
        if thread is plugin:
            total[0] += console.instructions - before
    console._run_slice = measured
    console.run_frames(frames)
    console._run_slice = run_slice
    return total[0] / frames


def test_mistakes_are_explained():
    console = with_codes()
    open_tool(console, TOOL_CODES)
    choose(console, UNREADABLE)
    assert color_count(console, RED, BOTTOM_NOTE) == 0
    close_menu(console)
    console.run_frames(3)
    console.press("SELECT")
    console.run_frames(4)
    assert color_count(console, RED, BOTTOM_NOTE) > 50, "理由が表示されていない"
    console.press("DOWN")
    console.press("A")
    assert color_count(console, GREEN, TOP_WINDOW) > 0
    console.press("UP")
    console.press("A")
    assert color_count(console, GREEN, TOP_WINDOW) == 0


def test_codes_for_other_tools_are_found():
    for path in ("/luma/titles/0004000000086300/cheats.txt", "/cheats/0004000000086300.txt"):
        console = with_codes(path=path)
        switch(console, COINS_UP)
        console.run_frames(3)
        assert console.read_word(COINS) > 0, path


def type_hex(console, digits):
    for digit in digits:
        row = next(index for index, digits in enumerate(HEX) if digit in digits)
        column = HEX[row].index(digit)
        console.touch(20 + 12 + 28 + column * 50 + 25, 20 + 9 + 13 + row * 34 + 17)
    console.press("X")


def type_word(console, count):
    for _ in range(count):
        console.press("A")
    console.press("X")


def test_codes_can_be_written_on_the_console():
    console = with_codes(text="")
    open_tool(console, TOOL_CODES)
    console.press("Y")
    type_word(console, 2)
    console.press("A")
    type_hex(console, "0800080000000063")
    console.press("A")
    type_hex(console, "D200000000000000")
    console.press("B")
    console.press("A")
    close_menu(console)
    console.run_frames(3)
    assert console.read_word(TARGET) == 0x63
    assert console.sd.read(CHEATS).decode() == "[きき]\n08000800 00000063\nD2000000 00000000\n\n"

    console.press("SELECT")
    console.run_frames(4)
    console.press("X")
    console.press("A")
    console.press("A")
    for _ in range(2):
        console.press("B")
    type_hex(console, "64")
    console.press("B")
    close_menu(console)
    console.run_frames(3)
    assert console.read_word(TARGET) == 0x64, "直した後も ON のままのはず"

    console.press("SELECT")
    console.run_frames(4)
    console.press("X")
    console.press("DOWN")
    console.press("A")
    type_word(console, 1)
    assert console.sd.read(CHEATS).decode().startswith("[ききき]\n")
    console.press("X")
    console.press("UP")
    console.press("A")
    console.press("A")
    close_menu(console)
    assert console.sd.read(CHEATS) == b""
    console.write_words(TARGET, [0])
    console.run_frames(3)
    assert console.read_word(TARGET) == 0


def test_incomplete_lines_are_not_accepted():
    console = with_codes(text="")
    open_tool(console, TOOL_CODES)
    console.press("Y")
    type_word(console, 1)
    console.press("A")
    type_hex(console, "080008000000006")
    assert color_count(console, RED, (30, 45, 370, 100)) > 10, "15桁で決定できてしまう"


def test_editing_keeps_the_rest_of_the_file():
    console = with_codes()
    open_tool(console, TOOL_CODES)
    console.press("X")
    for _ in range(4):
        console.press("DOWN")
    console.press("A")
    text = console.sd.read(CHEATS).decode()
    assert text.index("[壁抜け]") < text.index("# メモ\n[コインを増やす]\n{毎フレーム1ずつ増えます}\n")
    names = lambda text: sorted(line for line in text.splitlines() if line.strip())
    assert names(text) == names(CODES), "中身が変わった"


def test_enabled_codes_come_back_only_if_asked():
    console = with_codes()
    switch(console, COINS_UP)
    again = restart(console)
    again.run_frames(5)
    assert again.read_word(COINS) == 0
    opened = [item["kind"] for item in again.objects.values()]
    assert opened.count("file") == 0, "使っていないのに読み込んだ"

    open_tool(console, TOOL_SETTINGS)
    choose(console, 2)
    close_menu(console)
    assert "[コード]\nコインを増やす\n" in console.sd.read(HOME + "R3F-settings.txt").decode()
    again = restart(console)
    again.run_frames(5)
    assert again.read_word(COINS) > 0


def test_codes_are_light():
    console = with_codes()
    idle = measure_frames(console, 30)
    switch(console, COINS_UP)
    switch(console, WALLS)
    busy = measure_frames(console, 30)
    print(f"    1フレームあたり: コードなし {idle:.0f} 命令、2つ ON で {busy:.0f} 命令")
    assert busy - idle < 5000


if __name__ == "__main__":
    run_tests(globals())
