from ctr import EVENTS, GAME_CODE
from harness import *
from test_debugger import press_step, stopped, wait_for_stop
from test_viewer import ask, open_viewer, picture

RESULT = GAME_HEAP + 4
STORE_RESULT = GAME_CODE + 0x1C
LOAD_LOOPS, STORE_LOOPS = GAME_CODE + 4, GAME_CODE + 0xC
WATCH = 2
WRITES, READS, BOTH = range(3)
WORDS = 1
MAIN_TLS = 0x1FF8_2000


def watch(console, address, kind):
    open_viewer(console, address, WORDS)
    ask(console, WATCH)
    pick(console, kind)
    console.press("A")
    leave(console)


def found(console):
    open_tool(console, TOOL_DEBUGGER)
    console.press("A")
    console.press("X")
    console.press("A")
    leave(console)
    lines = console.sd.read(HOME + "Trace.txt").decode().splitlines()
    del console.sd.files[(HOME + "Trace.txt").lower()]
    counts = [line.split() for line in lines if line.startswith("命令 ")]
    return {int(words[1], 16): int(words[-1].rstrip("回")) for words in counts}


def test_the_writing_instruction_is_found():
    for slack in range(4):
        console = start()
        console.slack = slack
        watch(console, RESULT, WRITES)
        console.run_frames(20)
        assert damage(console) == NORMAL_DAMAGE, "ゲームの動きが変わった"
        result = found(console)
        assert list(result) == [STORE_RESULT] and result[STORE_RESULT] > 10, (slack, result)


def test_reads_and_writes_are_told_apart():
    for kind, expected in ((WRITES, [STORE_LOOPS]), (READS, [LOAD_LOOPS]), (BOTH, [LOAD_LOOPS, STORE_LOOPS])):
        console = start()
        watch(console, GAME_HEAP, kind)
        console.run_frames(20)
        assert sorted(found(console)) == expected, kind


def test_instructions_before_a_branch_are_found():
    target = GAME_CODE + 0x1000
    loops = GAME_HEAP + 0x700
    loop = [0xE92D4010, 0xE59F4010, 0xE3A01003, 0xE2511001, 0xE5841000, 0x1AFFFFFC, 0xE8BD8010, loops]
    leaf = [0xE59F1004, 0xE5810000, 0xE12FFF1E, loops]
    for words, store in ((loop, target + 0x10), (leaf, target + 4)):
        for slack in range(5):
            console = start()
            console.slack = slack
            console.write_words(target, words)
            console.write_words(GAME_CODE + 0x18, [0xEB000000 | (target - GAME_CODE - 0x20) // 4])
            watch(console, loops, WRITES)
            console.run_frames(20)
            assert list(found(console)) == [store], (hex(store), slack)


def test_the_game_stops_where_a_value_is_written():
    console = start()
    watch(console, RESULT, WRITES)
    open_tool(console, TOOL_DEBUGGER)
    picture(console, "watch_list")
    console.press("Y")
    console.press("SELECT")
    registers = wait_for_stop(console)
    assert registers["pc"] == STORE_RESULT + 8 and registers["r4"] == GAME_HEAP
    picture(console, "watch_stop")
    assert press_step(console)["pc"] == STORE_RESULT + 12
    console.press("B")
    assert wait_for_stop(console)["pc"] == STORE_RESULT + 8


def test_details_are_shown():
    console = start()
    watch(console, GAME_HEAP, BOTH)
    console.run_frames(10)
    open_tool(console, TOOL_DEBUGGER)
    console.press("A")
    picture(console, "watch_details")


def test_watching_ends_cleanly():
    console = start()
    assert console.read_words(MAIN_TLS + 0x40, 3) == [0, 0, 0]
    watch(console, RESULT, WRITES)
    assert console.watchpoints[0] and console.read_word(MAIN_TLS + 0x40)
    open_tool(console, TOOL_DEBUGGER)
    console.press("X")
    pick(console, 3)
    leave(console)
    assert console.watchpoints == [None, None] and console.read_words(MAIN_TLS + 0x40, 3) == [0, 0, 0]
    assert damage(console) == NORMAL_DAMAGE


def test_only_two_places_can_be_watched():
    console = start()
    for offset in (0, 4, 8):
        watch(console, GAME_HEAP + 0x500 + offset, WRITES)
    assert [point[0] for point in console.watchpoints] == [GAME_HEAP + 0x500, GAME_HEAP + 0x504]


def test_the_plugin_may_read_watched_memory():
    console = start()
    watch(console, RESULT, READS)
    open_viewer(console, RESULT, WORDS)
    console.press("A")
    console.press("SELECT")
    leave(console)
    assert any(name == "plugin" for name, *_ in console.record.exceptions), "試したいことが起きていない"
    assert not console.record.errors and damage(console) == NORMAL_DAMAGE


def test_watching_pauses_while_the_plugin_is_swapped_out():
    console = start()
    watch(console, RESULT, WRITES)
    assert console.notify(3), "退避の通知に返事がない"
    assert console.watchpoints == [None, None] and console.read_word(MAIN_TLS + 0x40) == 0
    console.write_words(EVENTS, [0])
    console.run_frames(2)
    assert console.watchpoints[0] and console.read_word(MAIN_TLS + 0x40)


def test_an_error_in_the_plugin_spares_the_game():
    console = start()
    console.write_words(COMMAND, [50])
    console.run_frames(5)
    (title, body), = console.record.errors
    assert title == "R3F plugin error" and "Read error at 00001234 (pc=07" in body, body
    loops = console.read_word(GAME_HEAP)
    console.run_frames(5)
    assert console.read_word(GAME_HEAP) > loops and console.notify(4)


def catch_crashes(console):
    open_tool(console, TOOL_SETTINGS)
    for _ in range(3):
        console.press("DOWN")
    console.press("A")
    picture(console, "settings")
    leave(console)


def test_a_crash_of_the_game_can_be_examined_and_fixed():
    console = start()
    catch_crashes(console)
    text = console.sd.read(HOME + "R3F-settings.txt").decode()
    assert "エラーで止める=はい" in text, text
    original = console.read_word(LOAD_LOOPS)
    console.write_words(LOAD_LOOPS, [0xE5930000])
    registers = wait_for_stop(console)
    assert (registers["pc"], registers["r3"]) == (LOAD_LOOPS, 0)
    picture(console, "crash")
    console.press("START")
    for _ in range(3):
        console.press("DOWN")
    console.press("Y")
    retype(console, 8, f"{GAME_HEAP:X}")
    console.press("B")
    console.write_words(LOAD_LOOPS, [original])
    console.press("B")
    console.run_frames(5)
    loops = console.read_word(GAME_HEAP)
    console.run_frames(5)
    assert console.read_word(GAME_HEAP) > loops and not console.game.is_locked


def test_a_crash_can_be_left_to_the_system():
    console = start()
    catch_crashes(console)
    console.write_words(LOAD_LOOPS, [0xE5930000])
    wait_for_stop(console)
    console.press("B")
    picture(console, "crash_question")
    console.press("B")
    console.run_frames(5)
    assert stopped(console), "「いいえ」なのに続けた"
    console.press("B")
    try:
        console.press("A")
        console.run_frames(5)
    except Crash as error:
        assert "game" in str(error)
        return
    raise AssertionError("ゲームが終わらない")


def test_crashes_are_not_caught_by_default():
    console = start()
    console.write_words(LOAD_LOOPS, [0xE5930000])
    try:
        console.run_frames(5)
    except Crash:
        return
    raise AssertionError("例外が伝わっていない")


if __name__ == "__main__":
    run_tests(globals())
