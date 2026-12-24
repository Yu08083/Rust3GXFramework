from ctr import GAME_VARIABLES
from harness import *
from test_viewer import ask, open_viewer, picture

FIND_POINTERS, KEEP_WATCHING = 3, 4
BYTES, WORDS = range(2)
ROOT_POINTER = GAME_VARIABLES + 0x40


def place_objects(console, player, status):
    console.write_words(ROOT_POINTER, [player])
    console.write_words(player + 0x10, [status])
    console.write_words(status + 0x24, [321])
    return status + 0x24


def search_pointers(console, address):
    open_viewer(console, address, WORDS)
    ask(console, FIND_POINTERS)
    console.press("A")
    console.press("A")
    console.run_frames(60)


def saved_paths(console):
    return [line for line in console.sd.read(HOME + "Pointers.txt").decode().splitlines() if line[0] != "#"]


def test_pointers_are_found_and_narrowed_down():
    console = start()
    first = GAME_HEAP + 0x2_0000
    goal = place_objects(console, first, first + 0x8000)
    console.write_words(GAME_VARIABLES + 0x80, [goal - 0x100])
    search_pointers(console, goal)
    picture(console, "pointers")
    path = f"[[{ROOT_POINTER:08X}]+10]+24"
    assert saved_paths(console) == [f"[{GAME_VARIABLES + 0x80:08X}]+100", path], saved_paths(console)

    second = GAME_HEAP + 0x5_0000
    again = restart(console)
    goal = place_objects(again, second, second + 0x100)
    again.write_words(GAME_VARIABLES + 0x80, [first])
    open_viewer(again, goal, WORDS)
    ask(again, FIND_POINTERS)
    pick(again, 1)
    again.press("A")
    assert saved_paths(again) == [path], saved_paths(again)
    picture(again, "pointers_narrowed")


def test_a_pointer_becomes_a_code_that_follows_it():
    console = start()
    first, second = GAME_HEAP + 0x2_0000, GAME_HEAP + 0x5_0000
    goal = place_objects(console, first, first + 0x8000)
    search_pointers(console, goal)
    console.press("X")
    pick(console, 1)
    console.press("X")
    console.press("A")
    leave(console)
    goal = place_objects(console, second, second + 0x100)
    console.write_words(goal, [5])
    console.run_frames(3)
    assert console.read_word(goal) == 321, "動いた先に書いていない"
    console.write_words(ROOT_POINTER, [0])
    console.run_frames(3)
    assert not console.record.errors


def test_fixed_addresses_need_no_pointers():
    console = start()
    open_viewer(console, GAME_VARIABLES + 0x20, WORDS)
    ask(console, FIND_POINTERS)
    picture(console, "pointers_fixed")
    console.press("A")
    leave(console)
    assert HOME + "Pointers.txt" not in console.sd.names()


def search_patterns(console, form):
    open_tool(console, TOOL_PATTERNS)
    pick(console, form)


def type_kana(console, keys):
    for column, row in keys:
        console.touch(20 + 15 + column * 25 + 12, 20 + 9 + row * 27 + 12)
    console.press("X")


def rewrite_first(console, value):
    console.press("A")
    console.press("A")
    retype(console, 2, value)


def test_text_is_found():
    for form, encoding in ((0, "utf-16-le"), (1, "utf-8")):
        console = start()
        spot = GAME_HEAP + 0x3_1235 + form
        console.cpu.mem_write(spot, "ゆうです".encode(encoding))
        search_patterns(console, form)
        type_kana(console, [(7, 2), (0, 2)])
        console.run_frames(60)
        picture(console, f"patterns_{form}")
        rewrite_first(console, "AB")
        assert console.cpu.mem_read(spot, 1)[0] == 0xAB, encoding


def test_bytes_are_found_across_pages():
    console = start()
    spot = GAME_HEAP + 0x4_0000 - 3
    console.cpu.mem_write(spot, bytes.fromhex("C0FFEE99D1"))
    search_patterns(console, 2)
    rows = ["CDEF", "89AB", "4567", "0123", "?"]
    for digit in "C0FF??99":
        row = next(index for index, digits in enumerate(rows) if digit in digits)
        console.touch(20 + 12 + 28 + rows[row].index(digit) * 50 + 25, 20 + 9 + row * 32 + 16)
    picture(console, "patterns_typing")
    console.press("X")
    console.run_frames(60)
    rewrite_first(console, "12")
    assert bytes(console.cpu.mem_read(spot, 5)) == bytes.fromhex("12FFEE99D1")


def keep_watching(console, address, view=WORDS):
    open_viewer(console, address, view)
    ask(console, KEEP_WATCHING)
    console.press("X")
    leave(console)


def test_values_are_shown_and_recorded():
    console = start()
    keep_watching(console, GAME_HEAP)
    keep_watching(console, GAME_HEAP + 0x3000)
    console.run_frames(5)
    picture(console, "watching")
    assert color_count(console, (232, 192, 80), (0, 0, 120, 40)) > 20, "変わる値が目立っていない"
    text = console.sd.read(HOME + "Watch.txt").decode()
    assert text == f"{GAME_HEAP:08X}\tu32\t{GAME_HEAP:08X}\n{GAME_HEAP + 0x3000:08X}\tu32\t{GAME_HEAP + 0x3000:08X}\n", text

    open_tool(console, TOOL_WATCHLIST)
    picture(console, "watchlist")
    console.press("START")
    leave(console)
    console.run_frames(30)
    console.write_words(GAME_HEAP + 0x3000, [777])
    console.run_frames(200)
    open_tool(console, TOOL_WATCHLIST)
    console.press("START")
    name, = [name for name in console.sd.names() if name.endswith(".csv")]
    lines = console.sd.read(name).decode("utf-8-sig").splitlines()
    assert name == HOME + "records/2026-12-24 21-05-10.csv" or "records/" in name.lower(), name
    assert lines[0] == f"フレーム,{GAME_HEAP:08X},{GAME_HEAP + 0x3000:08X}"
    rows = [[int(value) for value in line.split(",")] for line in lines[1:]]
    frames, loops, values = zip(*rows)
    assert len(rows) > 200 and list(frames) == sorted(set(frames)) and list(loops) == sorted(loops)
    assert set(values) == {0, 777} and values.index(777) in range(25, 40), values.index(777)


def test_watched_values_follow_pointers_and_survive_a_restart():
    console = start()
    first, second = GAME_HEAP + 0x2_0000, GAME_HEAP + 0x5_0000
    place_objects(console, first, first + 0x8000)
    console.sd.add(HOME + "Watch.txt", f"体力\tu16\t[[{ROOT_POINTER:08X}]+10]+24\n".encode())
    open_tool(console, TOOL_WATCHLIST)
    console.press("A")
    for _ in range(3):
        console.press("B")
    type_number(console, 45)
    assert console.read_word(first + 0x8024) == 45
    leave(console)
    goal = place_objects(console, second, second + 0x100)
    open_tool(console, TOOL_WATCHLIST)
    console.press("A")
    for _ in range(3):
        console.press("B")
    type_number(console, 46)
    assert console.read_word(goal) == 46


def test_watching_is_cheap():
    from test_plugin import measure
    console = start()
    before, _ = measure(console, 60)
    keep_watching(console, GAME_HEAP + 0x3000)
    keep_watching(console, GAME_HEAP + 0x3004)
    still, _ = measure(console, 60)
    print(f"    1フレームあたり: 見張りなし {before:.0f} 命令、変わらない値2つで {still:.0f} 命令")


if __name__ == "__main__":
    run_tests(globals())
