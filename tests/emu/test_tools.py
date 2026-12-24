from ctr import GAME_CODE, GAME_HEAP_SIZE, GAME_STACK, GAME_STACK_SIZE, GAME_VARIABLES, MODES
from harness import *
from lcd import Lcd
from pictures import bitmap, parse

HEX = ["CDEF", "89AB", "4567", "0123"]
GUIDE_COLORS = [(200, 40, 40), (40, 200, 40), (40, 40, 200)]


def type_hex(console, text):
    width = 50
    for digit in text:
        row = next(index for index, digits in enumerate(HEX) if digit in digits)
        left = (256 - width * 4) // 2
        console.touch(32 + left + HEX[row].index(digit) * width + 25, 42 + row * 34 + 17)
    console.press("X")


def assign_screenshot(console):
    open_tool(console, TOOL_SETTINGS)
    console.press("DOWN")
    console.press("A")
    console.press("R", "Y", frames=40)
    console.run_frames(10)
    close_menu(console)


def shoot(console):
    console.press("R", "Y")
    console.run_frames(20)


def pictures_on(console):
    names = [name for name in console.sd.names() if "/Screenshots/" in name]
    return {name.rsplit("/", 1)[1]: console.sd.read(name) for name in names}


def assert_same_picture(content, console, before, screen):
    (width, height), color = parse(content)
    assert (width, height) == ((400, 240) if screen == "top" else (320, 240))
    left, top = (0, 0) if screen == "top" else (40, 240)
    for x in range(0, width, 7):
        for y in range(0, height, 5):
            shown, wanted = color(x, y), before.getpixel((left + x, top + y))
            assert all(abs(a - b) <= 8 for a, b in zip(shown, wanted)), (screen, x, y, shown, wanted)


def test_screenshots_show_both_screens():
    for options in ({}, {"pixel_format": 0}, {"pixel_format": 2}, {"pixel_format": 3}, {"pixel_format": 4},
                    {"mode": "3d"}, {"extra_stride": 48}):
        console = start(**options)
        before = console.screenshot()
        assign_screenshot(console)
        shoot(console)
        pictures = pictures_on(console)
        top, bottom = sorted(pictures, reverse=True)
        assert top.startswith("2026-12-24 21-05-") and top.endswith(" top.bmp"), top
        assert bottom.endswith(" bottom.bmp")
        assert_same_picture(pictures[top], console, before, "top")
        assert_same_picture(pictures[bottom], console, before, "bottom")
        assert not console.game.is_locked


def test_notices_are_not_in_the_picture():
    console = start()
    assign_screenshot(console)
    console.set_clock(__import__("datetime").datetime(2026, 1, 2, 3, 4, 5))
    lcd = Lcd(console, every=0)
    console.write_words(COMMAND, [1])
    lcd.watch(20)
    before = lcd.pictures[lcd.shown]
    shoot(console)
    console.set_clock(__import__("datetime").datetime(2026, 1, 2, 3, 4, 5))
    shoot(console)
    pictures = pictures_on(console)
    assert "2026-01-02 03-04-05 (2) top.bmp" in pictures, list(pictures)
    for name, content in pictures.items():
        if name.endswith("top.bmp"):
            _, color = parse(content)
            for x in range(300, 400, 3):
                for y in range(200, 240, 3):
                    at = x * console.stride + (239 - y) * 3
                    assert color(x, y) == tuple(before[at:at + 3][::-1]), (name, x, y)
    frame = lcd.watch(3)[-1]
    assert frame.boxes() != [None], "保存したことが画面に出ていない"


def test_a_failed_screenshot_is_reported():
    console = start()
    assign_screenshot(console)
    console.sd.is_full = True
    before = console.screenshot()
    shoot(console)
    after = console.screenshot().crop((0, 200, 400, 240))
    assert after.tobytes() != before.crop((0, 200, 400, 240)).tobytes()
    red = color_count(console, RED, (0, 200, 400, 240))
    assert red > 50, red
    assert not console.game.is_locked


def test_screenshots_need_a_button():
    console = start()
    shoot(console)
    assert pictures_on(console) == {}


def test_all_memory_is_dumped():
    console = start()
    open_tool(console, TOOL_DUMP)
    console.press("A")
    console.run_frames(60)
    console.press("A")
    regions = {f"{GAME_CODE:08X}-{GAME_VARIABLES + 0x1000:08X}": GAME_CODE,
               f"{GAME_HEAP:08X}-{GAME_HEAP + GAME_HEAP_SIZE:08X}": GAME_HEAP,
               f"{GAME_STACK:08X}-{GAME_STACK + GAME_STACK_SIZE:08X}": GAME_STACK}
    dumps = [name for name in console.sd.names() if "/Dumps/" in name]
    assert dumps == [f"{HOME}Dumps/{name}.bin" for name in regions], dumps
    for name, address in regions.items():
        content = console.sd.read(f"{HOME}Dumps/{name}.bin")
        assert content == bytes(console.cpu.mem_read(address, len(content))), name
    close_menu(console)


def test_a_part_is_dumped():
    console = start()
    console.write_words(GAME_HEAP + 0x1230, [1, 2, 3, 4])
    open_tool(console, TOOL_DUMP)
    console.press("DOWN")
    console.press("A")
    type_hex(console, "8001234")
    type_hex(console, "800123E")
    console.press("A")
    content = console.sd.read(HOME + "Dumps/08001234-0800123E.bin")
    assert content == bytes.fromhex("02000000030000000400"), content
    close_menu(console)


def test_a_dump_can_be_cancelled_and_fail():
    console = start()
    open_tool(console, TOOL_DUMP)
    console.sd.speed = 0.05
    console.press("A")
    console.run_frames(20)
    console.press("B", frames=20)
    console.sd.speed = 1
    console.run_frames(10)
    size = sum(len(console.sd.read(name)) for name in console.sd.names() if "/Dumps/" in name)
    assert 0 < size < GAME_HEAP_SIZE, size
    console.sd.is_full = True
    console.press("A")
    console.press("A")
    console.run_frames(10)
    console.press("A")
    close_menu(console)


def solid(color):
    return bitmap(280, 200, lambda _x, _y: color)


def guide_console():
    first = start()
    red, green, blue = map(solid, GUIDE_COLORS)
    first.sd.add(HOME + "Guide/はじめに.txt", ("１行目\n" + "長い説明。" * 200).encode())
    first.sd.add(HOME + "Guide/地図/1.BMP", red)
    first.sd.add(HOME + "Guide/地図/2.bmp", green)
    first.sd.add(HOME + "Guide/地図/見方.txt", "地図の見方".encode())
    first.sd.add(HOME + "Guide/地図/中/3.bmp", blue)
    first.sd.add(HOME + "Guide/関係ない.dat", b"x")
    console = restart(first)
    open_tool(console, 0)
    return console


def picture_shown(console):
    counts = [color_count(console, color, BOTTOM_WINDOW) for color in GUIDE_COLORS]
    return [index for index, count in enumerate(counts) if count == 280 * 200]


def test_guides_show_text_and_pictures():
    console = guide_console()
    assert picture_shown(console) == []
    console.press("A")
    assert picture_shown(console) == [0]
    console.press("R")
    assert picture_shown(console) == [1]
    console.press("R")
    assert picture_shown(console) == [0], "端で反対側へ回る"
    console.press("L")
    assert picture_shown(console) == [1]
    console.press("DOWN")
    before = console.screenshot().crop(TOP_WINDOW).tobytes()
    console.press("A")
    assert picture_shown(console) == [1], "文を読んでいる間も出したままにする"
    assert console.screenshot().crop(TOP_WINDOW).tobytes() != before
    console.press("R")
    assert picture_shown(console) == [0]
    console.press("B")
    console.press("UP")
    console.press("A")
    assert picture_shown(console) == [2]
    console.press("B")
    assert picture_shown(console) == [0], "元のフォルダーの画像に戻る"
    console.press("B")
    assert picture_shown(console) == []
    console.press("DOWN")
    console.press("A")
    top = console.screenshot().crop(TOP_WINDOW).tobytes()
    console.press("RIGHT")
    assert console.screenshot().crop(TOP_WINDOW).tobytes() != top, "文が動かない"
    close_menu(console)


def test_the_menu_looks_normal_after_a_guide():
    console = guide_console()
    console.press("B")
    before = console.screenshot().tobytes()
    console.press("A")
    console.press("A")
    console.press("B")
    console.press("B")
    assert console.screenshot().tobytes() == before


def test_guides_can_be_resumed():
    console = guide_console()
    console.press("A")
    close_menu(console)
    console.press("SELECT")
    console.run_frames(5)
    assert console.game.is_locked and picture_shown(console) == []


def test_there_is_no_guide_without_the_folder():
    console = start()
    open_tool(console, 0)
    assert console.sd.names() != [] and not any("Guide" in name for name in console.sd.names())
    close_menu(console)


if __name__ == "__main__":
    run_tests(globals())
