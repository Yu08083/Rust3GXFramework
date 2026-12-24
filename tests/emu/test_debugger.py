import struct

from ctr import DAMAGE, GAME_CODE, GAME_DAMAGE
from harness import *
from test_viewer import FIND_USES, STOP, TRACE, ask, go_to, open_viewer, picture

CODE_VIEW = 2
ADD = DAMAGE + 0xC
CALL = GAME_CODE + 0x18
FORGET = 4
STOPPED, _ = symbol("7STOPPED")
NAMES = [f"s{index}" for index in range(16)] + ["cpsr", "fpscr", "sp"] + [f"r{index}" for index in range(13)] + \
        ["lr", "pc"]


def stopped(console):
    address = console.read_word(STOPPED)
    return dict(zip(NAMES, console.read_words(address, len(NAMES)))) if address else None


def mark(console, address, action):
    open_viewer(console, address, CODE_VIEW)
    ask(console, action)
    if action == STOP:
        console.press("SELECT")
    else:
        leave(console)


def wait_for_stop(console, frames=20):
    for _ in range(frames):
        console.run_frames(1)
        if stopped(console) and console.game.is_locked:
            console.run_frames(5)
            return stopped(console)
    raise AssertionError("止まらない")


def press_step(console, button="R"):
    console.press(button)
    console.run_frames(2)
    return stopped(console)


def test_hits_are_recorded():
    for has_room in (True, False):
        console = start(has_room=has_room)
        console.sd.add(HOME + "Symbols.txt", f"{GAME_CODE:08X} Game_Main\n{DAMAGE:08X} Player_Damage\n".encode())
        mark(console, ADD, TRACE)
        before = console.read_word(GAME_HEAP)
        console.run_frames(30)
        loops = console.read_word(GAME_HEAP) - before
        assert loops > 50 and damage(console) == NORMAL_DAMAGE, "ゲームの動きが変わった"
        open_tool(console, TOOL_DEBUGGER)
        picture(console, "debugger_list")
        console.press("A")
        picture(console, "debugger_details")
        console.press("X")
        console.press("A")
        text = console.sd.read(HOME + "Trace.txt").decode()
        lines = text.splitlines()
        hits = int(lines[0].split("] ")[1].split("回")[0])
        assert lines[0].startswith(f"[{ADD:08X} Player_Damage+0xC] ") and hits >= loops, lines[0]
        assert lines[1] == f"呼出元 {CALL:08X} Game_Main+0x18 {hits}回", lines[1]
        assert lines[2].startswith(f"{hits}回目 r0=00000064 r1=00000007 r2=00001234 "), lines[2]
        assert " r4=000000C8 " in lines[2] and f" pc={ADD:08X} " in lines[2]
        assert sum(line.startswith(" スタック") for line in lines) == 32
        assert lines[4].split()[2] == f"{CALL + 4:08X}", lines[4]

        console.press("DOWN")
        console.press("A")
        picture(console, "debugger_registers")


def test_a_trace_can_be_forgotten():
    for has_room in (True, False):
        console = start(has_room=has_room)
        mark(console, ADD, TRACE)
        assert console.read_words(DAMAGE, 7) != GAME_DAMAGE
        mark(console, ADD, FORGET)
        assert console.read_words(DAMAGE, 7) == GAME_DAMAGE
        assert damage(console) == NORMAL_DAMAGE


def test_the_game_stops_and_steps():
    console = start()
    mark(console, DAMAGE, STOP)
    registers = wait_for_stop(console)
    assert (registers["pc"], registers["r0"], registers["r1"]) == (DAMAGE, 100, 7)
    picture(console, "stop")
    loops = console.read_word(GAME_HEAP)
    expected = [(4, "r2", 0x1234), (8, "r4", None), (0xC, "r4", 200), (0x10, "r0", 207), (0x14, "r0", 207 + 0x1234)]
    for offset, name, value in expected:
        registers = press_step(console)
        assert registers["pc"] == DAMAGE + offset, (offset, registers)
        assert value is None or registers[name] == value, (offset, name, registers[name])
    registers = press_step(console)
    assert registers["pc"] == CALL + 4, "呼び出し元に戻っていない"
    picture(console, "stop_after")
    assert console.read_word(GAME_HEAP) == loops, "他の命令まで動いた"
    console.press("B")
    assert wait_for_stop(console)["pc"] == DAMAGE
    assert console.read_word(GAME_HEAP) == loops + 1


def test_the_next_instruction_may_be_too_close_without_room():
    console = start(has_room=False)
    mark(console, DAMAGE, STOP)
    assert wait_for_stop(console)["pc"] == DAMAGE
    assert press_step(console)["pc"] == DAMAGE
    picture(console, "stop_too_close")
    console.press("A")
    for _ in range(2):
        console.press("DOWN")
    ask(console, 0)
    console.run_frames(3)
    assert stopped(console)["pc"] == DAMAGE + 8
    assert press_step(console)["pc"] == DAMAGE + 8, "2命令をまとめて実行してしまい、止まれない"


def test_calls_are_entered_or_skipped():
    console = start()
    mark(console, CALL, STOP)
    assert wait_for_stop(console)["pc"] == CALL
    assert press_step(console, "L")["pc"] == DAMAGE, "関数の中に入っていない"
    console.press("B")
    assert wait_for_stop(console)["pc"] == CALL
    registers = press_step(console, "R")
    assert (registers["pc"], registers["r0"]) == (CALL + 4, NORMAL_DAMAGE)


def test_the_game_runs_to_the_chosen_instruction():
    console = start()
    mark(console, DAMAGE, STOP)
    wait_for_stop(console)
    for _ in range(4):
        console.press("DOWN")
    ask(console, 0)
    console.run_frames(3)
    registers = stopped(console)
    assert (registers["pc"], registers["r0"]) == (DAMAGE + 0x10, 207)


def test_a_far_goal_is_waited_for_in_the_game():
    console = start()
    mark(console, DAMAGE, STOP)
    wait_for_stop(console)
    ask(console, 1)
    type_number(console, f"{WALL_CHECK:X}", HEX)
    ask(console, 0)
    console.run_frames(30)
    assert stopped(console)["pc"] == DAMAGE


def test_registers_are_changed():
    console = start()
    mark(console, DAMAGE + 0x10, STOP)
    wait_for_stop(console)
    console.press("START")
    picture(console, "stop_registers")
    console.press("Y")
    retype(console, 8, "1000")
    console.press("B")
    assert stopped(console)["r0"] == 0x1000
    console.press("B")
    wait_for_stop(console)
    assert console.read_word(GAME_HEAP + 4) == 0x1000 + 0x1234


def test_flags_decide_the_next_instruction():
    console = start()
    target = GAME_CODE + 0x1000
    console.write_words(target, [0xE3500064, 0x03A00001, 0x13A00002, 0xE12FFF1E])
    console.write_words(CALL, [0xEB000000 | (target - CALL - 8) // 4])
    mark(console, target + 4, STOP)
    wait_for_stop(console)
    picture(console, "stop_condition")
    console.press("START")
    for _ in range(16):
        console.press("DOWN")
    console.press("Y")
    pick(console, 1)
    console.press("B")
    console.press("B")
    wait_for_stop(console)
    assert console.read_word(GAME_HEAP + 4) == 2


def test_conditions_select_hits():
    console = start()
    mark(console, ADD, TRACE)
    open_tool(console, TOOL_DEBUGGER)
    console.press("X")
    pick(console, 2)
    pick(console, 1)
    type_number(console, "8", HEX)
    console.press("X")
    pick(console, 4)
    console.press("Y")
    picture(console, "debugger_condition")
    close_menu(console)
    console.run_frames(20)
    assert stopped(console) is None, "条件に合わないのに止まった"
    console.write_words(GAME_CODE + 0x14, [0xE3A01008])
    registers = wait_for_stop(console)
    assert registers["r1"] == 8


def test_exit_works_while_stopped():
    console = start()
    mark(console, DAMAGE, STOP)
    wait_for_stop(console)
    assert console.notify(4), "終了の知らせに返事がない"
    loops = console.read_word(GAME_HEAP)
    console.run_frames(10)
    assert not console.game.is_locked and console.read_word(GAME_HEAP) > loops, "止まったまま"


def test_traced_calls_are_still_found():
    console = start()
    mark(console, CALL, TRACE)
    open_viewer(console, DAMAGE, CODE_VIEW)
    ask(console, FIND_USES)
    console.press("A")
    console.press("A")
    retype(console, 8, "E320F000")
    assert console.read_word(CALL) >> 24 == 0xEA
    console.press("A")
    close_menu(console)
    assert damage(console) == NORMAL_DAMAGE


def test_recording_is_cheap():
    console = start()
    mark(console, ADD, TRACE)
    console.run_frames(5)
    before = console.instructions
    console.call(DAMAGE, [100, 7])
    print(f"    1回の記録に {console.instructions - before - 6} 命令")


if __name__ == "__main__":
    run_tests(globals())
