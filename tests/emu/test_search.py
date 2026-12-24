import struct

from ctr import GAME_HEAP_SIZE, TICKS_PER_SECOND
from harness import *

KIND, METHOD, VALUE, RANGE, STEP, RUN, RESULTS, UNDO, RESET = range(9)
UNKNOWN = 6
SAME_AS_VALUE, CHANGED, UNCHANGED, INCREASED, DECREASED, INCREASED_BY, DECREASED_BY = range(7)
VIEW, FREEZE, KEEP_WATCHING, FIND_POINTERS, EXPORT_ONE, EXPORT_ALL = range(6)
SPOTS = [GAME_HEAP + 0x1234, GAME_HEAP + 0x5678, GAME_HEAP + 0xF_FFFC]


def search_from(console):
    open_tool(console, TOOL_SEARCH)
    console.row = KIND


def go_to(console, row):
    for _ in range(abs(row - console.row)):
        console.press("DOWN" if row > console.row else "UP")
    console.row = row


def set_value(console, number):
    go_to(console, VALUE)
    console.press("A")
    type_number(console, number)


def choose_method(console, index, current=0):
    go_to(console, METHOD)
    console.press("A")
    for _ in range(abs(index - current)):
        console.press("DOWN" if index > current else "UP")
    console.press("A")


def run_search(console, seconds=60):
    plugin = console.thread("plugin")
    began, calls = console.now, len(console.record.calls)
    console.set_buttons("X")
    console.run_frames(2)
    console.set_buttons()
    quiet = 0
    while quiet < 4:
        before = console.instructions
        console.run_frames(1)
        quiet = quiet + 1 if console.instructions - before < 20_000 else 0
        assert console.now - began < seconds * TICKS_PER_SECOND, "終わらない"
    return (console.now - began) / TICKS_PER_SECOND


def count_files(console):
    return [name for name in console.sd.names() if name.endswith(".tmp")]


def play(console, change):
    close_menu(console)
    change()
    console.run_frames(5)
    console.press("SELECT")
    console.run_frames(5)
    assert console.game.is_locked


def test_a_known_value_is_found_and_changed():
    console = start()
    console.write_words(SPOTS[0], [12345])
    console.write_words(SPOTS[1], [12345])
    search_from(console)
    set_value(console, 12345)
    run_search(console)
    play(console, lambda: console.write_words(SPOTS[1], [12340]))
    console.row = VALUE
    set_value(console, 12340)
    run_search(console)

    console.press("UP")
    console.press("Y")
    console.press("A")
    for _ in range(5):
        console.press("B")
    type_number(console, 777)
    assert console.read_words(SPOTS[0], 1) + console.read_words(SPOTS[1], 1) == [12345, 777]


def open_results(console):
    go_to(console, RESULTS)
    console.press("A")
    console.run_frames(2)


def test_a_result_becomes_a_code():
    console = start()
    console.write_words(SPOTS[0], [98765])
    search_from(console)
    set_value(console, 98765)
    run_search(console)
    open_results(console)
    console.press("X")
    pick(console, FREEZE)
    console.press("X")
    console.press("A")
    close_menu(console)
    console.write_words(SPOTS[0], [1])
    console.run_frames(3)
    assert console.read_word(SPOTS[0]) == 98765, "固定されていない"
    text = console.sd.read(HOME + "cheats.txt").decode()
    assert text == f"[{SPOTS[0]:08X}]\n{SPOTS[0]:08X} {98765:08X}\n\n", text


def test_results_are_exported():
    console = start()
    for spot in SPOTS:
        console.write_words(spot, [54321])
    search_from(console)
    set_value(console, 54321)
    run_search(console)
    open_results(console)
    console.press("DOWN")
    for choice in (EXPORT_ONE, EXPORT_ALL):
        console.press("X")
        pick(console, choice)
        console.press("A")
    lines = console.sd.read(HOME + "ExportedAddresses.txt").decode().splitlines()
    assert lines == [f"{spot:08X}: 54321" for spot in [SPOTS[1], *SPOTS]], lines


def expected_lines(console, spots):
    open_results(console)
    console.press("X")
    pick(console, EXPORT_ALL)
    console.press("A")
    text = console.sd.read(HOME + "ExportedAddresses.txt").decode()
    del console.sd.files[(HOME + "ExportedAddresses.txt").lower()]
    console.press("B")
    return [int(line.split(":")[0], 16) for line in text.splitlines()]


def test_an_unknown_value_is_narrowed_down():
    console = start()
    spot = SPOTS[1]
    console.write_words(spot, [100])
    search_from(console)
    choose_method(console, UNKNOWN)
    seconds = run_search(console)
    assert count_files(console) == [HOME + "search1.tmp"]
    size = len(console.sd.read(HOME + "search1.tmp"))
    print(f"    1MB を全て覚えるのに {seconds:.2f} 秒、ファイルは {size // 1024} KB")
    assert size < 200_000, "空のページまで書いている"

    play(console, lambda: console.write_words(spot, [130]))
    run_search(console)
    choose_method(console, INCREASED, CHANGED)
    play(console, lambda: console.write_words(spot, [150]))
    run_search(console)
    choose_method(console, DECREASED_BY, INCREASED)
    set_value(console, 5)
    play(console, lambda: console.write_words(spot, [145]))
    run_search(console)
    choose_method(console, UNCHANGED, DECREASED_BY)
    play(console, lambda: None)
    run_search(console)
    assert expected_lines(console, [spot]) == [spot]


def test_one_step_can_be_undone():
    console = start()
    for spot in SPOTS:
        console.write_words(spot, [2222])
    search_from(console)
    set_value(console, 2222)
    run_search(console)
    set_value(console, 3333)
    run_search(console)
    go_to(console, UNDO)
    console.press("A")
    assert expected_lines(console, SPOTS) == SPOTS
    go_to(console, RESET)
    console.press("A")
    assert count_files(console) == []


def test_a_long_search_can_be_cancelled():
    console = start()
    console.cpu.mem_write(GAME_HEAP + 0x1000, bytes(range(1, 256)) * 4000)
    search_from(console)
    choose_method(console, UNKNOWN)
    console.sd.speed = 0.02
    console.press("X")
    console.run_frames(60)
    before = console.instructions
    console.press("B", frames=20)
    console.run_frames(30)
    console.sd.speed = 1
    assert console.game.is_locked
    before = console.instructions
    console.run_frames(5)
    assert console.instructions - before < 50_000, "まだ動いている"


def test_a_full_card_is_explained():
    console = start()
    console.sd.is_full = True
    search_from(console)
    choose_method(console, UNKNOWN)
    run_search(console)
    console.press("A")
    go_to(console, KIND)
    console.press("A")
    console.press("B")
    close_menu(console)


def test_other_kinds_are_found():
    console = start()
    console.cpu.mem_write(SPOTS[0], struct.pack("<f", 87.9))
    search_from(console)
    console.press("A")
    for _ in range(2):
        console.press("DOWN")
    console.press("A")
    set_value(console, 87)
    run_search(console)
    assert expected_lines(console, [SPOTS[0]]) == [SPOTS[0]], "表示されない端数があっても見つける"


def test_searching_is_fast():
    console = start()
    search_from(console)
    set_value(console, 12345)
    before = console.instructions
    run_search(console)
    count = console.instructions - before
    print(f"    4バイトの値を1MBから探すのに {count / 1e6:.2f}M 命令（1か所あたり {count / (GAME_HEAP_SIZE / 4):.1f}）、"
          f"64MB なら約 {count * 64 / TICKS_PER_SECOND:.1f} 秒")


def test_results_open_in_the_viewer():
    console = start()
    console.write_words(SPOTS[0], [13579])
    search_from(console)
    set_value(console, 13579)
    run_search(console)
    open_results(console)
    console.press("X")
    console.press("A")
    console.press("A")
    retype(console, 2, "0")
    assert console.read_word(SPOTS[0]) == 13579 & ~0xFF


if __name__ == "__main__":
    run_tests(globals())
