import struct

from ctr import (
    DAMAGE, EVENTS, GAME_CODE, GAME_DAMAGE, GAME_HEAP, HEIGHT, MODES, SCREENS, SPEED_CODE, VERSION,
    WALL_CHECK, Console,
)
from harness import *


def test_main_runs_before_the_game():
    console = Console(PLUGIN)
    console.boot()
    assert console.plugin.title == "テスト用プラグイン"
    assert console.record.log == ["ゲーム開始前: 周回数 Some(0)", "タイトルID 0004000000086300"]
    assert console.read_word(VERSION) == 0xE3A00002, "main での書き換えが済んでいない"
    console.run_frames(3)
    assert console.read_word(GAME_HEAP) > 0, "ゲームが進んでいない"
    assert console.read_word(VERSION) == 0xE3A00002, "main での書き換えは残る"


def test_a_dialog_can_be_shown_before_the_game():
    console = Console(PLUGIN)
    console.write_words(ASKS_FIRST, [1])
    shown = console.contents()
    console.reserve(30, "A")
    console.boot()
    assert console.record.log[-1] == "起動前の返事: true"
    assert console.now >= 30 * 4_481_136 and console.contents() == shown
    console.run_frames(3)
    assert console.read_word(GAME_HEAP) > 0, "ゲームが進んでいない"


def test_callbacks_run_every_frame():
    console = start()
    before = console.read_word(FRAMES)
    console.run_frames(30)
    assert 29 <= console.read_word(FRAMES) - before <= 31


def test_menu_restores_the_screens_in_every_format_and_mode():
    for pixel_format in range(5):
        for mode in MODES:
            for extra_stride in (0, 32):
                console = start(pixel_format=pixel_format, mode=mode, extra_stride=extra_stride)
                shown, hidden = console.contents()
                open_menu(console)
                assert all(console.read_word(screen.fill) == 0 for screen in SCREENS), "塗りつぶしで隠れている"
                now_shown, now_hidden = console.contents()
                assert all(a != b for a, b in zip(shown, now_shown)), "何も描かれていない画面がある"
                assert now_hidden == hidden, "表示していない方に描いた"
                close_menu(console)
                assert console.contents() == (shown, hidden), (pixel_format, mode, extra_stride)
                assert all(console.read_word(screen.fill) == 0x0100_0000 for screen in SCREENS)


def test_menu_looks_the_same_in_every_format_and_mode():
    windows = [TOP_WINDOW, BOTTOM_WINDOW]
    shots = []
    for pixel_format in range(5):
        for mode in MODES:
            console = start(pixel_format=pixel_format, mode=mode)
            open_menu(console)
            for right_eye in (False, True) if mode == "3d" else (False,):
                picture = console.screenshot(right_eye=right_eye)
                shots.append(b"".join(picture.crop(window).tobytes() for window in windows))
    assert len(shots) == 20
    for other in shots[1:]:
        assert all(abs(a - b) <= 17 for a, b in zip(shots[0], other)), "見た目が違う"


def test_menu_follows_a_late_buffer_swap():
    for mode in MODES:
        console = start(mode=mode)
        first, second = console.contents()
        open_menu(console)
        console.show_buffer(1)
        console.run_frames(2)
        now_second, now_first = console.contents()
        assert now_first == first, "元の画面が戻っていない"
        assert all(a != b for a, b in zip(second, now_second)), "新しい画面に描かれていない"
        close_menu(console)
        assert console.contents() == (second, first)


def test_menu_does_not_open_without_a_screen():
    console = start()
    console.write_words(SCREENS[1].controller + 0x68, [0, 0])
    console.press("SELECT")
    console.run_frames(4)
    assert not console.game.is_locked
    assert console.read_word(SCREENS[0].fill) == 0x0100_0000, "上画面の設定が戻っていない"
    (title, body), = console.record.errors
    assert "screen is off" in body and "bottom 80301 2D0 0 0 0 0 0" in body, body
    console.set_framebuffers(1, 0, "2d")
    open_menu(console)


def test_game_does_not_see_the_closing_button():
    console = start()
    open_menu(console)
    console.set_buttons("B")
    console.run_frames(5)
    assert console.game.is_locked, "ボタンを離す前に再開した"
    console.set_buttons()
    console.run_frames(2)
    assert not console.game.is_locked


def test_menu_opens_only_with_its_own_button():
    console = start()
    console.press("SELECT", "L")
    assert not console.game.is_locked, "余分なボタンがあるのに開いた"
    console.set_buttons("SELECT", "L")
    console.run_frames(2)
    console.set_buttons("SELECT")
    console.run_frames(2)
    assert not console.game.is_locked, "L を離しただけで開いた"


def test_folders_open_and_scroll():
    console = start()
    open_others(console, MANY)
    first_page = console.screenshot().tobytes()
    console.press("UP")
    assert color_count(console, GREEN, TOP_WINDOW) == 0
    console.press("A")
    assert color_count(console, GREEN, (30, 190, 370, 220)) > 0, "一番下の項目が ON になっていない"
    console.press("DOWN")
    assert console.screenshot().tobytes() == first_page, "先頭に戻っていない"
    for _ in range(2):
        console.press("B")
        assert console.game.is_locked, "途中の階層で閉じた"
    console.press("B")
    console.run_frames(2)
    assert not console.game.is_locked


def test_holding_a_direction_repeats():
    console = start()
    open_others(console, MANY)
    console.set_buttons("DOWN")
    console.run_frames(18 + 4 * 5 + 2)
    console.set_buttons()
    console.press("A")
    repeated = console.screenshot().tobytes()

    console = start()
    open_others(console, MANY)
    choose(console, 7)
    assert console.screenshot().tobytes() == repeated


def test_hook_changes_the_function_and_restores_it():
    for has_room in (True, False):
        console = start(has_room=has_room)
        assert damage(console) == NORMAL_DAMAGE
        toggle(console, HALF_DAMAGE)
        assert damage(console) == HALVED_DAMAGE
        changed = [index for index, (now, before) in enumerate(zip(
            console.read_words(DAMAGE, len(GAME_DAMAGE)), GAME_DAMAGE)) if now != before]
        assert changed == ([0] if has_room else [0, 1]), "余りがあるのに、2命令を書き換えた"
        toggle(console, HALF_DAMAGE)
        assert damage(console) == NORMAL_DAMAGE
        assert console.read_words(DAMAGE, len(GAME_DAMAGE)) == GAME_DAMAGE


def test_code_is_written_while_the_game_is_stopped_and_caches_are_synced():
    console = start(has_room=False)
    open_menu(console)
    choose(console, HALF_DAMAGE)
    console.record.calls.clear()
    close_menu(console)
    calls = [(call, arguments) for call, arguments, thread in console.record.calls if thread == "plugin"]
    order = [call for call, _ in calls if call in (0x91, 0x93, 0xB3)]
    assert order == [0xB3, 0x91, 0x93, 0xB3, 0x91, 0x93, 0xB3], [hex(call) for call in order]
    flushed = [arguments[:2] for call, arguments in calls if call == 0x93]
    assert flushed[1] == [DAMAGE, 8]


def test_patches_restore_themselves():
    for index, patched in ((NO_CLIP, 0xE3A00000), (NO_CLIP_BY_NOP, 0xE320F000)):
        console = start()
        for _ in range(2):
            toggle(console, index)
            assert console.read_word(WALL_CHECK) == patched
            toggle(console, index)
            assert console.read_word(WALL_CHECK) == 0xE3A00001


def test_two_cheats_cannot_patch_the_same_place():
    console = start()
    toggle(console, NO_CLIP)
    toggle(console, NO_CLIP_BY_NOP)
    assert console.read_word(WALL_CHECK) == 0xE3A00000, "後から入れた方が上書きした"
    open_menu(console)
    assert color_count(console, RED, BOTTOM_NOTE) == 0
    for _ in range(NO_CLIP_BY_NOP):
        console.press("DOWN")
    assert color_count(console, RED, BOTTOM_NOTE) > 50, "理由が表示されていない"
    console.press("A")
    assert color_count(console, RED, BOTTOM_NOTE) == 0, "切り替えたら消える"
    close_menu(console)
    console.run_frames(2)
    assert console.read_word(WALL_CHECK) == 0xE3A00000


def test_pointers_are_followed_only_when_valid():
    console = start()
    toggle(console, KEEP_HP)
    console.run_frames(3)
    console.write_words(GAME_HEAP + 0x10, [GAME_HEAP + 0x400])
    console.run_frames(3)
    console.write_words(GAME_HEAP + 0x420, [GAME_HEAP + 0x500])
    console.run_frames(3)
    assert struct.unpack("<H", console.cpu.mem_read(GAME_HEAP + 0x504, 2)) == (999,)


def test_a_failure_is_explained_in_the_menu():
    console = start()
    toggle(console, FAILS)
    console.run_frames(10)
    open_menu(console)
    for _ in range(FAILS):
        console.press("DOWN")
    assert color_count(console, RED, BOTTOM_NOTE) > 50, "理由が表示されていない"


def type_text(console, rows, text):
    row, column = 1, 1
    for character in text:
        target = next(index for index, characters in enumerate(rows) if character in characters)
        while row != target:
            console.press("DOWN" if row < target else "UP")
            row += 1 if row < target else -1
            column = min(column, len(rows[row]) - 1)
        while column != rows[row].index(character):
            step = 1 if column < rows[row].index(character) else -1
            console.press("RIGHT" if step > 0 else "LEFT")
            column += step
        console.press("A")


DECIMAL = ["789", "456", "123", "0"]
HEXADECIMAL = ["CDEF", "89AB", "4567", "0123"]
FRACTION = ["789", "456", "123", "0.-"]


def test_numbers_are_typed():
    console = start()
    console.write_words(COINS, [120])
    open_menu(console)
    choose(console, SET_COINS)
    console.press("X")
    assert console.read_word(COINS) == 120, "空のままでは決定できない"
    type_text(console, DECIMAL, "5899")
    console.press("X")
    assert console.read_word(COINS) == 120, "上限を超えたら決定できない"
    assert color_count(console, RED, (30, 45, 370, 100)) > 10, "赤くならない"
    console.press("B")
    console.press("X")
    assert console.read_word(COINS) == 589

    console.press("A")
    console.press("A")
    console.press("B")
    console.press("B")
    assert console.read_word(COINS) == 589, "取り消したら書き込まない"
    close_menu(console)


def test_hexadecimal_and_fractions_are_typed():
    for text, expected in (("-12.5", -12.5), ("0.0625", 0.0625), ("999999999999", 999999999999.0)):
        console = start()
        open_others(console, OTHER_NUMBERS)
        type_text(console, HEXADECIMAL, "FFFFFFFF0")
        assert color_count(console, RED, (30, 45, 370, 100)) > 10, "32ビットを超えたら赤くなる"
        console.press("B")
        console.press("X")
        assert console.record.log[-1] == "Some(FFFFFFFF)"
        type_text(console, FRACTION, text)
        console.press("X")
        shown = console.record.log[-1].removeprefix("Some(").removesuffix(")")
        assert struct.pack("<f", float(shown)) == struct.pack("<f", expected), (text, shown)


def test_choices_change_the_setting():
    console = start()
    toggle(console, SPEED)
    console.run_frames(2)
    speed = lambda: struct.unpack("<f", console.cpu.mem_read(SPEED_VALUE, 4))[0]
    assert speed() == 2.5

    def change_setting(choice):
        open_menu(console)
        choose(console, SPEED, key="X")
        choose(console, choice)
        for _ in range(SPEED):
            console.press("UP")
        close_menu(console)
        console.run_frames(2)

    change_setting(2)
    assert speed() == 10.0 and console.read_word(SPEED_CODE) == 0xE3A00002
    change_setting(0)
    assert speed() == 2.5 and console.read_word(SPEED_CODE) == 0xE3A00000
    toggle(console, SPEED)
    assert console.read_word(SPEED_CODE) == 0xE3A00001, "OFF にしても戻らない"
    change_setting(2)
    assert console.read_word(SPEED_CODE) == 0xE3A00001, "OFF の間の書き換えが残っている"


def test_questions_wait_for_an_answer():
    for answer, expected in (("B", 77), ("A", 0)):
        console = start()
        console.write_words(COINS, [77])
        open_menu(console)
        choose(console, CLEAR_COINS)
        for keys in ("X", "UP", "SELECT"):
            console.press(keys)
        assert console.read_word(COINS) == 77 and console.game.is_locked
        console.press(answer)
        assert console.read_word(COINS) == expected
        close_menu(console)


def test_a_cheat_can_open_a_dialog():
    console = start()
    shown, hidden = console.contents()
    open_dialog_from_a_cheat(console)
    assert console.contents()[0] != shown
    console.press("A")
    console.run_frames(2)
    assert not console.game.is_locked and console.contents() == (shown, hidden)
    assert console.record.log[-1] != "閉じた", "100ミリ秒待っていない"
    console.run_frames(10)
    assert console.record.log[-1] == "閉じた"
    console.run_frames(30)
    assert not console.game.is_locked, "OFF にしたのに、また出た"


def test_plugin_rests_while_home_menu_is_open():
    console = start()
    console.set_foreground(False)
    console.run_frames(2)
    before = console.read_word(FRAMES)
    console.press("SELECT")
    console.run_frames(5)
    assert not console.game.is_locked, "HOMEメニュー中にメニューが開いた"
    assert console.read_word(FRAMES) == before
    console.set_foreground(True)
    console.run_frames(2)
    open_menu(console)


def test_exit_is_acknowledged_at_any_time():
    def in_a_dialog(console):
        open_menu(console)
        choose(console, SET_COINS)

    def in_home_menu(console):
        console.set_foreground(False)

    for prepare in (lambda console: None, open_menu, in_a_dialog, open_dialog_from_a_cheat, in_home_menu):
        console = start()
        prepare(console)
        assert console.notify(4), "終了の通知に返事がない"
        console.run_frames(1)
        assert console.thread("plugin").state == "dead"
        assert not console.game.is_locked, "ゲームが止まったまま"


def test_early_reply_is_not_lost():
    console = start()
    console.write_words(EVENTS + 4, [0])
    console.write_words(EVENTS, [4])
    console.run_frames(1)
    console.write_words(EVENTS + 4, [0xFFFFFFFF])
    console.run_until(lambda: console.read_word(EVENTS + 4) == 0, seconds=1)


def test_sleep_notification_is_consumed():
    console = start()
    console.write_words(EVENTS, [1])
    console.run_frames(2)
    assert console.read_word(EVENTS) == 0


def test_hooks_are_lifted_while_the_plugin_is_swapped_out():
    console = start()
    toggle(console, HALF_DAMAGE)
    assert damage(console) == HALVED_DAMAGE

    assert console.notify(3), "退避の通知に返事がない"
    assert console.read_words(DAMAGE, len(GAME_DAMAGE)) == GAME_DAMAGE, "フックが残っている"
    assert console.read_word(VERSION) == 0xE3A00001
    console.press("SELECT")
    assert not console.game.is_locked, "退避中にメニューが開いた"
    assert damage(console) == NORMAL_DAMAGE

    console.write_words(EVENTS, [0])
    console.run_frames(2)
    assert damage(console) == HALVED_DAMAGE, "フックが戻っていない"
    assert console.read_word(VERSION) == 0xE3A00002
    open_menu(console)


def test_reloaded_code_is_patched_again_but_not_restored():
    console = start()
    toggle(console, NO_CLIP)
    console.write_words(WALL_CHECK, [0xE3A00005])
    console.run_frames(2)
    assert console.read_word(WALL_CHECK) == 0xE3A00000, "書き換え直していない"
    toggle(console, NO_CLIP)
    assert console.read_word(WALL_CHECK) == 0xE3A00005, "読み込み直した後の内容に戻っていない"

    toggle(console, NO_CLIP_BY_NOP)
    console.write_words(WALL_CHECK, [0xE3A00006])
    toggle(console, NO_CLIP_BY_NOP)
    assert console.read_word(WALL_CHECK) == 0xE3A00006, "読み込み直した内容を壊した"


def test_panic_stops_only_the_plugin():
    for index, message in ((PANIC, "????? (deliberate)"), (EXHAUST, "memory allocation of")):
        console = start()
        before = console.contents()
        open_others(console, index)
        console.run_frames(3)
        (title, body), = console.record.errors
        assert title == "R3F plugin error" and message in body, body
        assert console.contents() == before, "メニューの絵が残っている"
        assert all(console.read_word(screen.fill) == 0x0100_0000 for screen in SCREENS)
        assert "tests/plugin/src/main.rs" in body.replace("\\", "/") or index == EXHAUST, body
        loops = console.read_word(GAME_HEAP)
        console.run_frames(10)
        assert console.read_word(GAME_HEAP) > loops, "ゲームが続いていない"
        assert console.notify(4), "終了の通知に返事がない"


def test_running_out_of_memory_only_prevents_the_menu():
    console = start()
    before = console.contents()
    open_others(console, FILL_MEMORY)
    close_menu(console)
    console.press("SELECT")
    console.run_frames(4)
    assert not console.game.is_locked and console.contents() == before
    (title, body), = console.record.errors
    assert title == "R3F" and "not enough memory" in body, body


FUNCTIONS = [
    ("アドレス計算（add）", "add r0, pc, #0x34; mov r1, r1; add r0, r0, r1; bx lr",
     [0xE28F0034, 0xE1A01001, 0xE0800001, 0xE12FFF1E]),
    ("アドレス計算（sub）", "mov r1, r1; sub r0, pc, #0x20; bx lr",
     [0xE1A01001, 0xE24F0020, 0xE12FFF1E]),
    ("定数の読み込み", "ldr r2, 1f; ldr r3, 2f; eor r0, r2, r3; add r0, r0, r1; bx lr; 1: 2:",
     [0xE59F200C, 0xE59F300C, 0xE0220003, 0xE0800001, 0xE12FFF1E, 0x12345678, 0x9ABCDEF0]),
    ("条件分岐", "cmp r0, #5; bne 1f; mov r0, #1; bx lr; 1: add r0, r0, #100; bx lr",
     [0xE3500005, 0x1A000001, 0xE3A00001, 0xE12FFF1E, 0xE2800064, 0xE12FFF1E]),
    ("条件付きの復帰", "cmp r0, #5; bxeq lr; add r0, r0, #7; bx lr",
     [0xE3500005, 0x012FFF1E, 0xE2800007, 0xE12FFF1E]),
    ("関数の呼び出し", "push {r4, lr}; bl 1f; add r0, r0, #1; pop {r4, pc}; 1: lsl r0, r0, #3; bx lr",
     [0xE92D4010, 0xEB000001, 0xE2800001, 0xE8BD8010, 0xE1A00180, 0xE12FFF1E]),
    ("単精度の定数", "vldr s0, 1f; vmov r1, s0; eor r0, r0, r1; bx lr; 1:",
     [0xED9F0A02, 0xEE101A10, 0xE0200001, 0xE12FFF1E, 0x3FC00000]),
    ("倍精度の定数", "push {r4, lr}; vldr d1, 1f; vmov r2, r3, d1; eor r0, r2, r3; pop {r4, pc}; nop; 1:",
     [0xE92D4010, 0xED9F1B03, 0xEC532B11, 0xE0220003, 0xE8BD8010, 0xE320F000, 0x11112222, 0x33334444]),
    ("別のフックが入っている関数", "ldr pc, [pc, #-4]; .word . + 8; nop; add r0, r0, #9; bx lr",
     [0xE51FF004, 0x0010100C, 0xE320F000, 0xE2800009, 0xE12FFF1E]),
]


SHORT_FUNCTIONS = [
    ("1命令だけの関数", "bx lr", [0xE12FFF1E]),
    ("2命令目へ戻る繰り返し", "mov r2, #0; 1: add r2, r2, r0; subs r1, r1, #1; bpl 1b; mov r0, r2; bx lr",
     [0xE3A02000, 0xE0822000, 0xE2511001, 0x5AFFFFFC, 0xE1A00002, 0xE12FFF1E]),
]


def test_hooked_functions_return_the_same_results():
    target = GAME_CODE + 0x1000
    inputs = [(0, 0), (5, 1), (6, 2), (0xFFFFFFFF, 3)]
    cases = [(True, function) for function in FUNCTIONS + SHORT_FUNCTIONS]
    cases += [(False, function) for function in FUNCTIONS]
    for has_room, (name, _assembly, words) in cases:
        console = start(has_room=has_room)
        console.write_words(target, words)
        console.write_words(HOOK_TARGET, [target])
        expected = [console.call(target, arguments) for arguments in inputs]
        open_others(console, HOOK_REQUESTED)
        close_menu(console)
        console.run_frames(1)
        first = console.read_word(target)
        assert first >> 24 == 0xEA if has_room else first == 0xE51FF004, name
        actual = [console.call(target, arguments) for arguments in inputs]
        assert actual == expected, (name, expected, actual)


def test_text_and_blocks_are_read_and_written():
    console = start()
    place, size = GAME_HEAP + 0x4000, len(console.record.log)
    console.write_words(COMMAND, [40])
    console.run_frames(12)
    utf16 = "あい😀うえ".encode("utf-16-le")
    assert console.record.log[size:] == [
        "書く true true",
        '読む Some("あい😀うえ") Some("ab日本")',
        '短い Some("あ")',
        f"写す true Some({list(utf16[:2] + utf16[:8] + utf16[10:12])})",
        "端 true false",
        "端 Some([1, 1, 1, 1]) None",
        f"たどる Some({place + 0x324:X})",
        "たどれない None",
        "時計 2026-12-24 21:05:09 true",
    ], console.record.log[size:]


def measure(console, frames):
    plugin, counts = console.thread("plugin"), [0]
    run_slice = console._run_slice

    def measured(thread):
        before = console.instructions
        run_slice(thread)
        if thread is plugin:
            counts[-1] += console.instructions - before
    console._run_slice = measured
    for _ in range(frames):
        console.run_frames(1)
        counts.append(0)
    console._run_slice = run_slice
    return sum(counts) / frames, max(counts)


def test_idle_cost_is_small():
    console = start()
    idle, _ = measure(console, 60)
    toggle(console, HALF_DAMAGE)
    toggle(console, NO_CLIP)
    active, _ = measure(console, 60)
    print(f"    1フレームあたりの負荷: 待機中 {idle:.0f} 命令、チート2つで {active:.0f} 命令")
    assert idle < 700 and active < 2_000


if __name__ == "__main__":
    run_tests(globals())
