from ctr import DAMAGE
from harness import *

R3F = ROOT / "dist/R3F.3gx"


def start_r3f(**options):
    console = Console(R3F, **options)
    console.game = console.boot()
    console.run_frames(5)
    return console


def test_tools_are_on_the_first_page():
    console = start_r3f()
    before = console.contents()
    open_menu(console)
    picture(console, "r3f_menu")
    listed = console.screenshot().crop(TOP_WINDOW)
    console.press("START")
    console.run_frames(2)
    assert console.screenshot().crop(TOP_WINDOW).tobytes() == listed.tobytes(), "START で画面が変わった"
    choose(console, TOOL_VIEWER)
    console.run_frames(4)
    assert console.screenshot().crop(TOP_WINDOW).tobytes() != listed.tobytes(), "ツールが開かない"
    picture(console, "r3f_viewer")
    leave(console)
    console.run_frames(3)
    assert console.contents() == before, "画面が元に戻っていない"
    assert not console.record.errors, console.record.errors


def test_the_speed_is_shown_until_it_is_switched_off():
    console = start_r3f()
    corner = (260, 0, 400, 24)
    before = console.screenshot().crop(corner).tobytes()
    toggle(console, TOOL_SPEED)
    console.run_frames(130)
    picture(console, "r3f_speed")
    assert color_count(console, (224, 224, 224), corner) > 100, "速さが出ていない"
    toggle(console, TOOL_SPEED)
    console.run_frames(10)
    assert console.screenshot().crop(corner).tobytes() == before, "速さが消えていない"


def test_a_guide_comes_first():
    console = Console(R3F)
    console.sd.add(HOME + "Guide/使い方.txt", "テスト".encode())
    console.game = console.boot()
    console.run_frames(5)
    open_menu(console)
    picture(console, "r3f_guide")
    choose(console, TOOL_ABOUT + 1)
    picture(console, "r3f_about")
    assert not console.record.errors, console.record.errors


if __name__ == "__main__":
    run_tests(globals())
