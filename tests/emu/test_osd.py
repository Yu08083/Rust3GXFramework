from ctr import BOTTOM, HEIGHT, MODES, TICKS_PER_FRAME, decode
from harness import *
from lcd import MICROSECOND, Lcd

ONCE, SEVEN, FIXED, CHANGING, REPEATED, METER, ON_BOTTOM, LINES, GAUGE = range(1, 10)
SAVED = (400 - 4 - (6 * 12 + 8), 220, 396, 236)
FIXED_BOX = (4, 4, 4 + 7 * 12 + 8, 20)


def ask(console, command):
    console.write_words(COMMAND, [command])


def assert_steady(frames, box):
    for number, frame in enumerate(frames):
        assert set(frame.boxes()) == {box}, f"{number}回目の更新で {frame.boxes()}"
    pictures = {frame.crop(box) for frame in frames}
    assert len(pictures) == 1, "文字の絵が途中で変わった"


def assert_clean(frames):
    for number, frame in enumerate(frames):
        assert set(frame.boxes()) == {None}, f"{number}回目の更新で {frame.boxes()}"


def test_a_notice_never_flickers_and_leaves_nothing():
    for mode in MODES:
        for every in (1, 2, 3, 0):
            console = start(mode=mode)
            lcd = Lcd(console, every=every)
            assert_clean(lcd.watch(3))
            ask(console, ONCE)
            lcd.watch(2)
            assert_steady(lcd.watch(176), SAVED)
            lcd.watch(4)
            assert_clean(lcd.watch(8))


def test_notices_look_right_in_every_format():
    for pixel_format in range(5):
        console = start(pixel_format=pixel_format)
        lcd = Lcd(console)
        ask(console, ONCE)
        lcd.watch(2)
        assert_steady(lcd.watch(10), SAVED)


def test_a_late_buffer_switch_is_followed():
    for microseconds in (10, 100, 300, 900):
        console = start()
        lcd = Lcd(console, system_delay=microseconds * MICROSECOND)
        ask(console, ONCE)
        lcd.watch(2)
        if microseconds < 560:
            assert_steady(lcd.watch(30), SAVED)


def test_text_at_the_left_edge_does_not_flicker():
    for every in (1, 2, 0):
        console = start()
        lcd = Lcd(console, every=every)
        ask(console, FIXED)
        lcd.watch(3)
        assert_steady(lcd.watch(60), FIXED_BOX)
        ask(console, 0)
        lcd.watch(5)
        assert_clean(lcd.watch(5))


def test_changing_text_is_never_blank():
    for every in (1, 2, 0):
        console = start()
        lcd = Lcd(console, every=every)
        ask(console, CHANGING)
        lcd.watch(3)
        frames = lcd.watch(60)
        boxes = {box for frame in frames for box in frame.boxes()}
        assert boxes == {(4, 4, 4 + 5 * 6 + 8, 20)}, boxes
        assert len({frame.crop((4, 4, 42, 20)) for frame in frames}) >= 58, "数字が進んでいない"


def test_the_bottom_screen_works_the_same():
    for mode in MODES:
        for every in (1, 2, 0):
            console = start(mode=mode)
            lcd = Lcd(console, screen=BOTTOM, every=every)
            ask(console, ON_BOTTOM)
            lcd.watch(3)
            assert_steady(lcd.watch(40), (0, 4, 7 * 12 + 8, 20))
            ask(console, 0)
            lcd.watch(5)
            assert_clean(lcd.watch(5))


def test_lines_may_overlap():
    for every in (1, 2, 0):
        console = start()
        lcd = Lcd(console, every=every)
        before = console.contents()
        ask(console, LINES)
        lcd.watch(3)
        assert_steady(lcd.watch(40), (4, 4, 4 + 2 * 12 + 8, 40))
        ask(console, 0)
        lcd.watch(5)
        assert_clean(lcd.watch(5))
        assert every or console.contents() == before


def test_a_gauge_moves_without_a_gap():
    for every in (1, 2, 0):
        console = start()
        lcd = Lcd(console, every=every)
        ask(console, GAUGE)
        lcd.watch(3)
        frames = lcd.watch(110)
        assert {box for frame in frames for box in frame.boxes()} == {(20, 40, 120, 56)}
        lengths = []
        for frame in frames:
            row = frame.crop((20, 54, 120, 55))
            colors = [decode(1, row[at:at + 3]) for at in range(0, len(row), 3)]
            green = colors.count(GREEN)
            assert colors == [GREEN] * green + [(64, 64, 64)] * (100 - green), colors
            lengths.append(green)
        assert len(set(lengths)) >= 100, "棒が動いていない"
        ask(console, 0)
        lcd.watch(5)
        assert_clean(lcd.watch(5))


def test_notices_stack_and_the_oldest_gives_way():
    console = start()
    lcd = Lcd(console)
    ask(console, SEVEN)
    lcd.watch(2)
    frame = lcd.watch(1)[0]
    rows = [220 - 20 * row for row in range(5)]
    assert all(any(frame.crop((350, y, 396, y + 16))) for y in rows)
    left, top, right, bottom = frame.boxes()[0]
    assert (top, right, bottom) == (140, 396, 236)


def test_repeated_notices_become_one():
    console = start()
    lcd = Lcd(console)
    ask(console, REPEATED)
    lcd.watch(3)
    width = 8 * 12 - 12 + 8
    assert_steady(lcd.watch(200), (396 - width, 220, 396, 236))


def test_the_way_to_open_the_menu_is_shown_once():
    console = start(greets=True)
    lcd = Lcd(console)
    assert_clean(lcd.watch(150))
    lcd.watch(30)
    assert_steady(lcd.watch(140), (396 - (15 * 12 + 7 * 6 + 8), 220, 396, 236))
    lcd.watch(45)
    assert_clean(lcd.watch(200))


def test_hooks_can_notify():
    console = start()
    lcd = Lcd(console)
    open_others(console, REPORT_DAMAGE)
    close_menu(console)
    lcd.watch(3)
    assert_steady(lcd.watch(20), (396 - (4 * 12 + 4 * 6 + 8), 220, 396, 236))


def test_the_menu_hides_the_text():
    console = start()
    lcd = Lcd(console, every=0)
    before = console.contents()
    ask(console, FIXED)
    lcd.watch(4)
    assert console.contents() != before
    console.press("SELECT")
    console.run_frames(3)
    assert console.game.is_locked
    shown = lcd.watch(1)[0].boxes()[0]
    assert shown == TOP_WINDOW, shown
    close_menu(console)
    lcd.watch(3)
    assert_steady(lcd.watch(3), FIXED_BOX)
    ask(console, 0)
    lcd.watch(6)
    assert console.contents() == before


def test_nothing_is_drawn_over_the_home_menu():
    console = start()
    lcd = Lcd(console)
    ask(console, FIXED)
    lcd.watch(3)
    console.set_foreground(False)
    lcd.watch(2)
    assert_clean(lcd.watch(10))
    console.set_foreground(True)
    lcd.watch(4)
    assert_steady(lcd.watch(3), FIXED_BOX)


def test_a_panic_removes_the_text():
    console = start()
    before = console.contents()
    ask(console, ONCE)
    console.run_frames(3)
    assert console.contents() != before
    open_others(console, PANIC)
    console.run_frames(3)
    assert console.contents() == before


def test_the_frame_rate_is_measured():
    for every, expected in ((1, 60), (2, 30), (3, 20), (0, 0)):
        console = start()
        lcd = Lcd(console, every=every)
        ask(console, METER)
        lcd.watch(130)
        fps = console.read_word(FPS_RESULT)
        assert abs(fps - expected) <= 1, (every, fps)


def test_the_plugin_wakes_right_after_every_update():
    console = start()
    wakes = []
    resume = console._resume

    def watched(thread, result):
        if thread.name == "plugin":
            wakes.append((console.now // TICKS_PER_FRAME, console.line))
        resume(thread, result)
    console._resume = watched
    console.run_frames(20)
    assert {line for _, line in wakes} <= {405, 406, 407} and len(wakes) in (19, 20, 21), wakes
    assert len({frame for frame, _ in wakes}) == len(wakes), "1回の更新で2度起きた"


def load(console, lcd, command):
    ask(console, command)
    lcd.watch(130)
    return console.read_word(LOAD_RESULT)


def test_the_load_is_small():
    for mode in ("2d", "3d"):
        loads = []
        for command in (0, ONCE, FIXED, CHANGING):
            console = start(mode=mode)
            loads.append(load(console, Lcd(console), command))
        quiet, notice, text, changing = loads
        print(f"    {mode}: 1フレーム（約16700us）のうち 文字なし {quiet}us、通知1つ {notice}us、"
              f"決まった文字 {text}us、変わる文字 {changing}us")
        assert quiet < 50 and max(loads) < 1500, loads


if __name__ == "__main__":
    run_tests(globals())
