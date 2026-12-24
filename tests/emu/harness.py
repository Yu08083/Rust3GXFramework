import subprocess
import sys
import tempfile
from pathlib import Path

from ctr import GAME_HEAP, WALL_CHECK, Console, Crash

ROOT = Path(__file__).parents[2]
PLUGIN = ROOT / "dist/plugin.3gx"
ELF = ROOT / "target/arm-unknown-linux-gnueabihf/release/r3f-test-plugin"
PICTURES = Path(tempfile.gettempdir()) / "r3f"

HALF_DAMAGE, NO_CLIP, NO_CLIP_BY_NOP, KEEP_HP, FAILS, SET_COINS, CLEAR_COINS, SPEED, OTHERS = range(9)
(PANIC, EXHAUST, HOOK_REQUESTED, NOTIFY, FILL_MEMORY, OTHER_NUMBERS, REPORT_DAMAGE, TYPE_NAME, HOTKEYS, MANY,
 PROBE) = range(11)

COINS, FRAMES, SPEED_VALUE = GAME_HEAP + 0x100, GAME_HEAP + 0x104, GAME_HEAP + 0x108
HOOK_TARGET, ASKS_FIRST, COMMAND = GAME_HEAP + 0x200, GAME_HEAP + 0x204, GAME_HEAP + 0x208
FPS_RESULT, LOAD_RESULT = GAME_HEAP + 0x20C, GAME_HEAP + 0x210
GREETS, PROBE_KIND, INPUTS = GAME_HEAP + 0x214, GAME_HEAP + 0x218, GAME_HEAP + 0x220
PROBE_RESULT = GAME_HEAP + 0x280
NORMAL_DAMAGE = 100 * 2 + 7 + 0x1234
HALVED_DAMAGE = 50 * 2 + 7 + 0x1234
RED, GREEN = (255, 112, 96), (80, 208, 80)
(TOOL_CODES, TOOL_SEARCH, TOOL_VIEWER, TOOL_PATTERNS, TOOL_POINTERS, TOOL_WATCHLIST, TOOL_DEBUGGER, TOOL_NAMES,
 TOOL_DUMP, TOOL_SPEED, TOOL_SETTINGS, TOOL_ABOUT) = range(12)
HOME = "/luma/plugins/0004000000086300/"
TOP_WINDOW, BOTTOM_WINDOW = (30, 20, 370, 220), (60, 260, 340, 460)
BOTTOM_NOTE = (60, 285, 340, 410)


def symbol(name):
    listing = subprocess.run(["llvm-nm", "--print-size", ELF], capture_output=True, text=True, check=True).stdout
    matching = [line.split() for line in listing.splitlines() if name in line and len(line.split()) == 4]
    address, size, *_ = matching[0]
    return int(address, 16), int(size, 16)


def start(greets=False, **options):
    console = Console(PLUGIN, **options)
    console.write_words(GREETS, [int(greets)])
    console.game = console.boot()
    console.run_frames(5)
    return console


def open_menu(console):
    console.press("SELECT")
    console.run_frames(4)
    assert console.game.is_locked, "メニューが開いていない"


def close_menu(console):
    console.press("SELECT")
    console.run_frames(2)
    assert not console.game.is_locked, "ゲームが再開していない"


def leave(console):
    for _ in range(12):
        console.press("B")
        console.run_frames(2)
        if not console.game.is_locked:
            return
    raise AssertionError("閉じない")


def choose(console, index, key="A"):
    for _ in range(index):
        console.press("DOWN")
    console.press(key)


def toggle(console, index):
    open_menu(console)
    choose(console, index)
    for _ in range(index):
        console.press("UP")
    close_menu(console)


def open_others(console, index):
    open_menu(console)
    choose(console, OTHERS)
    choose(console, index)


def open_tool(console, index):
    open_menu(console)
    console.press("START")
    choose(console, index)
    console.run_frames(2)


DECIMAL = ["789", "456", "123", "0"]
HEX = ["CDEF", "89AB", "4567", "0123"]


def type_number(console, number, rows=DECIMAL):
    width, columns = 50, len(rows[0])
    for digit in str(number):
        row = next(index for index, digits in enumerate(rows) if digit in digits)
        left = (256 - width * columns) // 2
        console.touch(20 + 12 + left + rows[row].index(digit) * width + 25, 20 + 9 + 13 + row * 34 + 17)
    console.press("X")


def type_letter(console, letter):
    rows = ["1234567890", "qwertyuiop", "asdfghjkl-", "zxcvbnm,._"]
    row = next(index for index, letters in enumerate(rows) if letter in letters)
    console.touch(20 + 15 + rows[row].index(letter) * 25 + 12, 20 + 9 + row * 27 + 12)


def retype(console, digits, value):
    for _ in range(digits):
        console.press("B")
    type_number(console, value, HEX)


def pick(console, index):
    for _ in range(index):
        console.press("DOWN")
    console.press("A")


def restart(console, buttons=()):
    again = Console(PLUGIN)
    again.sd = console.sd
    again.set_buttons(*buttons)
    again.game = again.boot()
    again.set_buttons()
    again.run_frames(5)
    return again


def open_dialog_from_a_cheat(console):
    open_others(console, NOTIFY)
    console.press("SELECT")
    console.run_frames(5)
    assert console.game.is_locked, "お知らせが出ていない"


def damage(console):
    console.run_frames(2)
    return console.read_word(GAME_HEAP + 4)


def picture(console, name):
    console.run_frames(2)
    PICTURES.mkdir(exist_ok=True)
    console.screenshot().save(PICTURES / f"{name}.png")


def color_count(console, wanted, box):
    raw = console.screenshot().crop(box).tobytes()
    pixels = zip(raw[0::3], raw[1::3], raw[2::3])
    return sum(all(abs(a - b) <= 8 for a, b in zip(pixel, wanted)) for pixel in pixels)


def run_tests(tests):
    wanted = sys.argv[1:]
    tests = [(name, test) for name, test in tests.items() if name.startswith("test_")]
    tests = [(name, test) for name, test in tests if not wanted or any(word in name for word in wanted)]
    failures = 0
    for name, test in tests:
        try:
            test()
            print(f"ok   {name}", flush=True)
        except Exception as error:
            failures += 1
            line = error.__traceback__.tb_next.tb_lineno
            print(f"NG   {name} ({line}行目) {type(error).__name__}: {error}", flush=True)
    print(f"{len(tests) - failures} / {len(tests)} 件成功")
    sys.exit(failures > 0)
