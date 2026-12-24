import re
import struct
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parents[1] / "emu"))

from azahar import Azahar
from ctr import DAMAGE
from harness import (COMMAND, FPS_RESULT, GAME_HEAP, HALF_DAMAGE, HALVED_DAMAGE, HOME, NO_CLIP, NORMAL_DAMAGE, ROOT,
                     TOOL_DEBUGGER, TOOL_DUMP, TOOL_SEARCH, TOOL_SETTINGS, TOOL_VIEWER, TOOL_WATCHLIST, TOP_WINDOW,
                     WALL_CHECK, run_tests)
from make_game import compile_game, make
from pictures import bitmap, parse

GAME = Path(tempfile.mkdtemp()) / "game.cxi"
HEX = ["CDEF", "89AB", "4567", "0123"]
DECIMAL = ["789", "456", "123", "0"]


def start(files=None, **options):
    plugin = {HOME + "test.3gx": (ROOT / "dist/plugin.3gx").read_bytes()}
    azahar = Azahar(GAME, plugin | (files or {}), **options)
    azahar.wait(2.5)
    return azahar


def choose(azahar, index, key="A"):
    for _ in range(index):
        azahar.press("DOWN")
    azahar.press(key)


def open_tool(azahar, index):
    azahar.press("SELECT")
    azahar.wait(0.3)
    azahar.press("START")
    choose(azahar, index)


def leave_tools(azahar):
    azahar.press("B")
    azahar.press("B")
    azahar.wait(0.3)


def type_number(azahar, text, rows):
    width = 50
    left = (256 - width * len(rows[0])) // 2
    for digit in text:
        row = next(index for index, digits in enumerate(rows) if digit in digits)
        azahar.touch(32 + left + rows[row].index(digit) * width + 25, 42 + row * 34 + 17)
    azahar.press("X")


def dump(azahar, start_at, end):
    open_tool(azahar, TOOL_DUMP)
    choose(azahar, 1)
    type_number(azahar, f"{start_at:X}", HEX)
    type_number(azahar, f"{end:X}", HEX)
    azahar.wait(0.3)
    azahar.press("A")
    leave_tools(azahar)
    return (azahar.sd / f"{HOME[1:]}Dumps/{start_at:08X}-{end:08X}.bin").read_bytes()


def open_viewer(azahar, address, view=0):
    open_tool(azahar, TOOL_VIEWER)
    azahar.press("X")
    azahar.press("A")
    type_number(azahar, f"{address:X}", HEX)
    for _ in range(view):
        azahar.press("START")


def leave_viewer(azahar):
    azahar.press("B")
    azahar.press("B")
    leave_tools(azahar)


def poke(azahar, address, digits):
    open_viewer(azahar, address)
    azahar.press("A")
    azahar.press("B")
    azahar.press("B")
    type_number(azahar, digits, HEX)
    leave_viewer(azahar)


def words(content):
    return struct.unpack(f"<{len(content) // 4}I", content)


def bar(picture):
    return [x for x in range(400) if picture.getpixel((x, 2)) == (240, 160, 40)][:1]


def messages(azahar):
    return re.findall(r"Debug.Emulated.*?: (.*)", azahar.log)


def test_the_game_stops_only_while_the_menu_is_open():
    with start() as azahar:
        assert bar(azahar.screenshot()) != (azahar.wait(0.3), bar(azahar.screenshot()))[1], "ゲームが動いていない"
        azahar.press("SELECT")
        azahar.wait(0.3)
        first = azahar.screenshot()
        azahar.wait(0.5)
        assert azahar.screenshot().tobytes() == first.tobytes(), "ゲームが止まっていない"
        assert first.crop(TOP_WINDOW).getcolors(99) is not None, "窓が出ていない"
        azahar.press("B")
        azahar.wait(0.3)
        after = azahar.screenshot()
        assert (30, 60, 150) in {color for _, color in after.crop(TOP_WINDOW).getcolors(99)}
        assert bar(after) != (azahar.wait(0.3), bar(azahar.screenshot()))[1], "ゲームが再開していない"


def switch_two_cheats(azahar):
    azahar.press("SELECT")
    azahar.wait(0.3)
    choose(azahar, HALF_DAMAGE)
    choose(azahar, NO_CLIP - HALF_DAMAGE)
    azahar.press("B")
    azahar.wait(0.3)


def test_cheats_change_the_game():
    with start() as azahar:
        assert words(dump(azahar, GAME_HEAP, GAME_HEAP + 8))[1] == NORMAL_DAMAGE
        switch_two_cheats(azahar)
        assert words(dump(azahar, GAME_HEAP, GAME_HEAP + 8))[1] == HALVED_DAMAGE, "フックが効いていない"
        assert words(dump(azahar, WALL_CHECK, WALL_CHECK + 4)) == (0xE3A00000,), "命令が書き換わっていない"
        azahar.press("SELECT")
        azahar.wait(0.3)
        azahar.press("UP")
        azahar.press("B")
        switch_two_cheats(azahar)
        assert words(dump(azahar, GAME_HEAP, GAME_HEAP + 8))[1] == NORMAL_DAMAGE, "OFF にしても戻らない"
        assert words(dump(azahar, WALL_CHECK, WALL_CHECK + 4)) == (0xE3A00001,)


def test_files_behave_like_a_real_card():
    with start({"/多い/" + f"{number:03}.txt": b"x" for number in range(40)}) as azahar:
        poke(azahar, COMMAND, "1E")
        azahar.wait(1)
        poke(azahar, COMMAND, "1F")
        azahar.wait(4)
        lines = messages(azahar)
        expected = [
            "書く true", "足す true true", 'Some("いちに")', '短く書き直す true Some([120])', "空 true Some([])",
            "ない None false true", "変える true false", "消す true false", "作る true true", "フォルダー true false",
            "消す false true", "一覧 None 40", "大きさ 3145728 全て false", "端 Some(10)",
        ]
        missing = [text for text in expected if not any(text in line for line in lines)]
        assert not missing, (missing, lines)


def test_values_are_found_and_exported():
    with start() as azahar:
        open_tool(azahar, TOOL_SEARCH)
        choose(azahar, 2)
        type_number(azahar, str(NORMAL_DAMAGE), DECIMAL)
        azahar.press("X")
        azahar.wait(1.5)
        azahar.press("DOWN")
        azahar.press("Y")
        azahar.press("X")
        choose(azahar, 5)
        azahar.wait(0.3)
        azahar.press("A")
        text = (azahar.sd / f"{HOME[1:]}ExportedAddresses.txt").read_text()
        assert f"{GAME_HEAP + 4:08X}: {NORMAL_DAMAGE}\n" in text, text


def test_screenshots_and_backgrounds():
    colors = {"Top": (200, 60, 60), "Bottom": (60, 60, 200)}
    sizes = {"Top": (340, 200), "Bottom": (280, 200)}
    files = {f"{HOME}{side}Background.bmp": bitmap(*sizes[side], lambda _x, _y, color=color: color)
             for side, color in colors.items()}
    with start(files) as azahar:
        open_tool(azahar, TOOL_SETTINGS)
        picture = azahar.screenshot()
        assert picture.getpixel((300, 200)) == colors["Top"] and picture.getpixel((300, 380)) == colors["Bottom"]
        choose(azahar, 1)
        azahar.press("R", "Y", seconds=1)
        azahar.wait(0.3)
        azahar.press("SELECT")
        azahar.press("R", "Y")
        azahar.wait(1)
        shots = sorted((azahar.sd / f"{HOME[1:]}Screenshots").iterdir())
        assert [path.name[-7:] for path in shots] == ["tom.bmp", "top.bmp"], shots
        (width, height), color = parse(shots[1].read_bytes())
        assert (width, height) == (400, 240)
        assert {color(x, 100) for x in range(400)} <= {(240, 160, 40), (30, 60, 150), (30, 80, 150)}


TRACE, STOP, NAME_WHEN_STOPPED = 3, 4, 8


def ask(azahar, action):
    azahar.press("X")
    choose(azahar, action)


def test_the_debugger_records_hits():
    with start() as azahar:
        open_viewer(azahar, DAMAGE + 0xC, 2)
        ask(azahar, TRACE)
        leave_viewer(azahar)
        azahar.wait(1)
        open_tool(azahar, TOOL_DEBUGGER)
        azahar.press("A")
        azahar.press("X")
        azahar.press("A")
        lines = (azahar.sd / f"{HOME[1:]}Trace.txt").read_text().splitlines()
        hits = int(lines[0].split("] ")[1].split("回")[0])
        assert hits > 30 and lines[1].startswith("呼出元 0010"), lines[:3]
        assert " r0=00000064 r1=00000007 r2=00001234 " in lines[2] and " r4=000000C8 " in lines[2], lines[2]
        for _ in range(4):
            azahar.press("B")
        azahar.wait(0.3)
        assert words(dump(azahar, GAME_HEAP, GAME_HEAP + 8))[1] == NORMAL_DAMAGE


def name_here(azahar):
    ask(azahar, NAME_WHEN_STOPPED)
    for _ in range(2):
        azahar.touch(20 + 15 + 25 + 12, 20 + 9 + 27 + 12)
    azahar.press("X")
    azahar.wait(0.3)
    return int((azahar.sd / f"{HOME[1:]}Symbols.txt").read_text().splitlines()[-1].split()[0], 16)


def test_the_game_stops_and_steps():
    with start() as azahar:
        open_viewer(azahar, DAMAGE, 2)
        ask(azahar, STOP)
        azahar.press("SELECT")
        azahar.wait(1)
        places = []
        for _ in range(7):
            places.append(name_here(azahar))
            azahar.press("R")
            azahar.wait(0.2)
        assert places[:6] == [DAMAGE + offset for offset in range(0, 24, 4)], [hex(place) for place in places]
        assert places[6] > DAMAGE + 0x200, "呼び出し元に戻っていない"
        azahar.press("B")
        azahar.wait(0.5)
        assert name_here(azahar) == DAMAGE, "次に呼ばれたときに止まっていない"
        ask(azahar, 5)
        azahar.press("B")
        azahar.wait(0.3)
        assert bar(azahar.screenshot()) != (azahar.wait(0.3), bar(azahar.screenshot()))[1], "ゲームが再開していない"


def test_watching_memory_is_politely_refused():
    with start() as azahar:
        open_viewer(azahar, GAME_HEAP + 4, 1)
        ask(azahar, 2)
        azahar.press("A")
        azahar.press("A")
        leave_viewer(azahar)
        assert bar(azahar.screenshot()) != (azahar.wait(0.3), bar(azahar.screenshot()))[1], "ゲームが動いていない"


def test_values_are_recorded_to_a_table():
    with start() as azahar:
        open_viewer(azahar, GAME_HEAP, 1)
        ask(azahar, 4)
        azahar.press("X")
        leave_viewer(azahar)
        open_tool(azahar, TOOL_WATCHLIST)
        azahar.press("START")
        leave_tools(azahar)
        azahar.wait(3)
        open_tool(azahar, TOOL_WATCHLIST)
        azahar.press("START")
        azahar.wait(0.3)
        table, = (azahar.sd / f"{HOME[1:]}Records").iterdir()
        rows = [line.split(",") for line in table.read_text("utf-8-sig").splitlines()[1:]]
        loops = [int(value) for _, value in rows]
        assert len(rows) > 60 and loops == sorted(loops), rows[:5]


def test_the_text_stays_on_the_screen():
    with start() as azahar:
        poke(azahar, COMMAND, "3")
        azahar.wait(1)
        shown = 0
        for _ in range(60):
            picture = azahar.screenshot().crop((4, 4, 80, 20))
            shown += (224, 224, 224) in {color for _, color in picture.getcolors(9999)}
        print(f"    60回のうち {shown}回 見えていた")
        assert shown >= 55


def test_only_the_frames_that_are_seen_are_counted():
    with start() as azahar:
        poke(azahar, COMMAND, "6")
        azahar.wait(3)
        fps = words(dump(azahar, FPS_RESULT, FPS_RESULT + 4))[0]
        assert 50 <= fps <= 60, fps


def test_every_input_is_read():
    with start(is_new=True) as azahar:
        poke(azahar, COMMAND, "14")
        azahar.wait(0.5)
        for name, expected in (("A", "入力 000001 パッド (0, 0) タッチ None"), ("ZR", "入力 010000"),
                               ("ZL", "入力 100000"), ("PAD_LEFT", "入力 001000 パッド (-")):
            azahar.press(name, seconds=0.3)
            assert any(line.startswith(expected) for line in messages(azahar)), (name, messages(azahar)[-4:])
        azahar.touch(300, 200)
        assert any("タッチ Some((300, 200))" in line for line in messages(azahar)), messages(azahar)[-4:]


if __name__ == "__main__":
    GAME.write_bytes(make(compile_game()))
    run_tests(globals())
