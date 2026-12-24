import random
import struct

import test_search as search
from ctr import GAME_HEAP_SIZE, GAME_VARIABLES
from harness import *
from pictures import bitmap
from test_analysis import FIND_POINTERS, WORDS
from test_viewer import ask, open_viewer, picture

SCREENS = [("2d", 1), ("3d", 1), ("3d", 0), ("wide", 0)]
GOAL = GAME_HEAP + 0x8_0024
MANY_NAMES = "".join(f"{0x0010_0000 + index * 4:08X} Name_{index:05}_of_a_function\n" for index in range(30_000))


def start_with_pictures(mode, pixel_format):
    console = Console(PLUGIN, mode=mode, pixel_format=pixel_format)
    for name, size in {"TopBackground.bmp": (340, 200), "BottomBackground.bmp": (280, 200)}.items():
        console.sd.add(HOME + name, bitmap(*size, lambda x, y: (200, x % 256, y)))
    console.game = console.boot()
    console.run_frames(5)
    return console


def fill_with_pointers(console):
    numbers = random.Random(1)
    words = [GAME_HEAP + numbers.randrange(GAME_HEAP_SIZE // 4) * 4 for _ in range((GAME_HEAP_SIZE - 0x1000) // 4)]
    console.cpu.mem_write(GAME_HEAP + 0x1000, struct.pack(f"<{len(words)}I", *words))
    console.write_words(GAME_VARIABLES + 0x40, [GOAL - 0x24])
    console.write_words(GOAL, [321])


def test_heavy_tools_work_on_every_screen():
    for mode, pixel_format in SCREENS:
        console = start_with_pictures(mode, pixel_format)
        console.sd.add(HOME + "Symbols.txt", MANY_NAMES.encode())
        fill_with_pointers(console)
        before = console.contents()

        open_tool(console, TOOL_NAMES)
        console.run_frames(20)
        picture(console, f"memory_names_{mode}_{pixel_format}")
        leave(console)

        open_viewer(console, GOAL, WORDS)
        ask(console, FIND_POINTERS)
        pick(console, 2)
        pick(console, 2)
        console.run_frames(120)
        picture(console, f"memory_pointers_{mode}_{pixel_format}")
        leave(console)
        paths = console.sd.read(HOME + "Pointers.txt").decode().splitlines()
        assert paths[1] == f"[{GAME_VARIABLES + 0x40:08X}]+24", paths[:3]

        search.search_from(console)
        search.choose_method(console, search.UNKNOWN)
        search.run_search(console)
        assert len(search.count_files(console)) > 0, "検索できていない"
        leave(console)
        console.run_frames(3)
        assert not console.record.errors, console.record.errors
        assert console.contents() == before, "画面が元に戻っていない"


def test_pictures_come_back_after_heavy_use():
    console = start_with_pictures("3d", 1)
    open_menu(console)
    console.run_frames(10)
    usual = console.screenshot()
    leave(console)
    fill_with_pointers(console)
    open_viewer(console, GOAL, WORDS)
    ask(console, FIND_POINTERS)
    console.press("A")
    console.press("A")
    console.run_frames(60)
    picture(console, "memory_pictures_gone")
    leave(console)
    open_menu(console)
    console.run_frames(10)
    assert console.screenshot().tobytes() == usual.tobytes(), "背景画像が戻っていない"


def test_a_cheat_file_that_does_not_fit_is_kept():
    text = "".join(f"[Code {index}]\n00830000 {index:08X}\n\n" for index in range(25_000)).encode()
    for mode in ("2d", "3d"):
        console = start_with_pictures(mode, 1)
        console.sd.add(HOME + "cheats.txt", text)
        open_tool(console, TOOL_CODES)
        console.run_frames(5)
        picture(console, f"memory_cheats_{mode}")
        leave(console)
        console.write_words(search.SPOTS[0], [98765])
        search.search_from(console)
        search.set_value(console, 98765)
        search.run_search(console)
        search.open_results(console)
        console.press("X")
        pick(console, search.FREEZE)
        console.press("X")
        console.press("A")
        leave(console)
        assert console.sd.read(HOME + "cheats.txt") == text, "書き換えられた"
        assert not console.record.errors, console.record.errors


if __name__ == "__main__":
    run_tests(globals())
