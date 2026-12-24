from harness import *
from pictures import bitmap

SETTINGS = HOME + "R3F-settings.txt"
YELLOW = (232, 192, 80)


def saved(console):
    return console.sd.read(SETTINGS).decode() if SETTINGS in console.sd.names() else ""


def test_buttons_on_the_bottom_screen_can_be_touched():
    console = start()
    open_menu(console)
    console.touch(20 + 20, 20 + 182)
    assert color_count(console, GREEN, (30, 40, 370, 60)) > 0, "ON になっていない"
    close_menu(console)
    assert damage(console) == HALVED_DAMAGE
    open_menu(console)
    console.touch(5, 5)
    console.touch(20 + 100, 20 + 60)
    assert console.game.is_locked, "何もない場所で閉じた"
    console.touch(20 + 215, 20 + 182)
    console.run_frames(3)
    assert not console.game.is_locked


def test_the_circle_pad_moves_the_selection():
    shots = []
    for keys in (["DOWN"], ["PAD_DOWN"]):
        console = start()
        open_menu(console)
        for _ in range(3):
            console.press(*keys)
        shots.append(console.screenshot().tobytes())
    assert shots[0] == shots[1]


def test_the_menu_opens_while_moving():
    console = start()
    console.press("SELECT")
    console.run_frames(3)
    close_menu(console)
    console.set_buttons("PAD_LEFT", circle_pad=(-150, 0))
    console.run_frames(3)
    console.set_buttons("PAD_LEFT", "SELECT", circle_pad=(-150, 0))
    console.run_frames(6)
    assert console.game.is_locked


def test_favorites_are_gathered_and_remembered():
    console = start()
    open_menu(console)
    console.press("DOWN")
    console.press("Y")
    assert color_count(console, YELLOW, (30, 40, 370, 60)) > 0
    console.press("A")
    console.press("A")
    console.press("UP")
    console.press("UP")
    console.press("A")
    console.press("A")
    close_menu(console)
    assert console.read_word(WALL_CHECK) == 0xE3A00000, "お気に入りから ON にできない"
    assert saved(console) == "[お気に入り]\n壁抜け\n", saved(console)

    console = restart(console)
    assert console.read_word(WALL_CHECK) == 0xE3A00001, "覚えない設定なのに ON になった"
    open_menu(console)
    console.press("A")
    console.press("A")
    console.press("Y")
    console.press("B")
    close_menu(console)
    assert console.read_word(WALL_CHECK) == 0xE3A00000
    assert saved(console) == "", "印を外したのに残っている"


def open_hotkeys(console):
    open_menu(console)
    choose(console, OTHERS)
    choose(console, HOTKEYS, "X")


def test_hotkeys_can_be_changed():
    console = start()
    open_others(console, HOTKEYS)
    close_menu(console)
    coins = lambda: console.read_word(COINS)
    console.press("L", "UP")
    assert coins() == 1

    open_menu(console)
    console.press("X")
    assert console.record.log[-1] != "作者の設定"
    console.press("A")
    assert console.record.log[-1] == "作者の設定"
    console.press("DOWN")
    console.press("A")
    console.set_buttons("R")
    console.run_frames(3)
    console.set_buttons("R", "X")
    console.run_frames(3)
    console.set_buttons("X")
    console.run_frames(3)
    console.set_buttons()
    console.run_frames(3)
    console.press("B")
    close_menu(console)
    console.press("L", "UP")
    assert coins() == 1, "前のボタンに反応した"
    console.press("R", "X")
    assert coins() == 2
    console.press("L", "DOWN")
    assert coins() == 1
    assert saved(console) == "[ボタン]\nその他/ホットキー/増やす=R+X\n", saved(console)

    console = restart(console)
    open_others(console, HOTKEYS)
    console.press("X")
    console.press("DOWN")
    close_menu(console)
    console.press("R", "X")
    assert console.read_word(COINS) == 1, "変えたボタンを覚えていない"
    open_menu(console)
    console.press("X")
    console.press("DOWN")
    console.press("Y")
    close_menu(console)
    console.press("L", "UP")
    assert console.read_word(COINS) == 2 and saved(console) == "", "最初の割り当てに戻らない"


def test_choosing_a_hotkey_can_be_cancelled():
    console = start()
    open_hotkeys(console)
    console.press("DOWN")
    console.press("A")
    console.touch(100, 100)
    close_menu(console)
    assert saved(console) == ""


OPEN_KEY, SCREENSHOT_KEY, REMEMBER = range(3)


def open_settings(console, index):
    open_menu(console)
    console.press("START")
    choose(console, TOOL_SETTINGS)
    choose(console, index)


def test_enabled_cheats_come_back_only_if_asked():
    console = start()
    toggle(console, NO_CLIP)
    assert saved(console) == ""
    open_settings(console, REMEMBER)
    close_menu(console)
    assert saved(console) == "[設定]\nONを覚える=はい\n[ON]\n壁抜け\n", saved(console)

    again = restart(console)
    assert again.read_word(WALL_CHECK) == 0xE3A00000, "ON に戻っていない"
    safe = restart(console, buttons=["SELECT"])
    assert safe.read_word(WALL_CHECK) == 0xE3A00001, "開くボタンを押して起動したのに、ON になった"


def test_the_open_button_can_be_changed():
    console = start()
    open_settings(console, OPEN_KEY)
    console.press("L", "START")
    console.press("B")
    console.press("B")
    console.press("L", "START")
    console.run_frames(3)
    assert not console.game.is_locked, "新しいボタンで閉じない"
    for again in (console, restart(console)):
        again.press("SELECT")
        again.run_frames(5)
        assert not again.game.is_locked, "前のボタンで開いた"
        again.press("L", "START")
        again.run_frames(5)
        assert again.game.is_locked


def test_nothing_is_written_when_nothing_changed():
    console = start()
    open_menu(console)
    console.press("DOWN")
    close_menu(console)
    assert console.sd.names() == [HOME + "test.3gx"], console.sd.names()


def test_text_is_typed_by_touch_and_buttons():
    console = start()
    open_others(console, TYPE_NAME)
    key = lambda column, row: (20 + 15 + column * 25 + 12, 20 + 9 + row * 27 + 12)
    console.touch(*key(1, 0))
    console.press("Y")
    console.press("R")
    console.touch(*key(9, 4))
    for _ in range(3):
        console.touch(*key(0, 0))
    console.press("X")
    assert console.record.log[-1] == "名前 あがンアア", console.record.log[-1]

    console.press("A")
    console.press("B")
    console.press("B")
    assert console.record.log[-1] == "やめた"
    console.press("A")
    console.press("SELECT")
    assert console.record.log[-1] == "やめた" and console.game.is_locked


def test_holding_b_deletes_quickly():
    console = start()
    open_others(console, TYPE_NAME)
    for _ in range(4):
        console.press("A")
    console.set_buttons("B")
    console.run_frames(18 + 4 * 2 + 2)
    console.set_buttons()
    console.run_frames(3)
    console.press("X")
    assert console.record.log[-1] == "名前 あ", console.record.log[-1]


TOP_SIZE, BOTTOM_SIZE = (340, 200), (280, 200)
FLAGS = {"TopBackground.bmp": (TOP_WINDOW, TOP_SIZE), "BottomBackground.bmp": (BOTTOM_WINDOW, BOTTOM_SIZE)}


def gradient(width, height):
    return lambda x, y: (x * 255 // width, y * 255 // height, (x + y) % 2 * 120)


def with_pictures(make, **options):
    console = Console(PLUGIN, **options)
    for name, (_, size) in FLAGS.items():
        console.sd.add(HOME + name, make(*size))
    console.game = console.boot()
    console.run_frames(5)
    open_menu(console)
    console.run_frames(20)
    return console


def difference(console, expected, tolerance):
    shot = console.screenshot().load()
    worst = 0
    for name, ((left, top, right, bottom), size) in FLAGS.items():
        color = expected(*size)
        for x in range(right - 80, right - 14):
            for y in range(top + 130, bottom - 40, 3):
                pair = zip(shot[x, y], color(x - left, y - top))
                worst = max(worst, max(abs(a - b) for a, b in pair))
    assert worst <= tolerance, f"色が {worst} 違う"


def test_background_pictures_are_shown_in_every_format():
    tolerances = {0: 0, 1: 0, 2: 8, 3: 8, 4: 17}
    for pixel_format, tolerance in tolerances.items():
        console = with_pictures(lambda *size: bitmap(*size, gradient(*size)), pixel_format=pixel_format)
        difference(console, gradient, tolerance)
        before = console.contents()
        close_menu(console)
        assert console.contents() != before


def test_background_pictures_of_other_kinds():
    simple = lambda width, height: lambda x, y: (x // 32 * 20, y // 32 * 30, 90)
    difference(with_pictures(lambda *size: bitmap(*size, gradient(*size), bits=32)), gradient, 0)
    difference(with_pictures(lambda *size: bitmap(*size, gradient(*size), bits=32, compression=3)), gradient, 0)
    difference(with_pictures(lambda *size: bitmap(*size, gradient(*size), top_down=True)), gradient, 0)
    difference(with_pictures(lambda *size: bitmap(*size, simple(*size), bits=8)), simple, 0)
    double = lambda width, height: bitmap(width * 2, height * 2, gradient(width * 2, height * 2))
    difference(with_pictures(double), lambda width, height: lambda x, y: (x * 255 // width, y * 255 // height, 0), 2)


def test_wrong_pictures_are_ignored():
    plain = start()
    open_menu(plain)
    plain.run_frames(20)
    expected = plain.screenshot().tobytes()
    good = lambda *size: bitmap(*size, gradient(*size))
    for make in (lambda *_: b"", lambda *_: b"BM", lambda *size: good(*size)[:9000],
                 lambda *size: b"PNG" + good(*size)[3:], lambda *size: bitmap(*size, gradient(*size), compression=1)):
        assert with_pictures(make).screenshot().tobytes() == expected


def test_background_pictures_are_read_only_once():
    console = with_pictures(lambda *size: bitmap(*size, gradient(*size)))
    close_menu(console)
    opened = lambda: len([item for item in console.objects.values() if item["kind"] == "file"])
    before = opened()
    open_menu(console)
    difference(console, gradient, 0)
    close_menu(console)
    assert opened() == before


def test_the_plugin_folder_is_shared_by_default_plugins():
    console = Console(PLUGIN, plugin_path="/luma/plugins/default.3gx")
    for name, (_, size) in FLAGS.items():
        console.sd.add("/luma/plugins/" + name, bitmap(*size, gradient(*size)))
    console.game = console.boot()
    console.run_frames(5)
    open_menu(console)
    console.run_frames(20)
    difference(console, gradient, 0)


if __name__ == "__main__":
    run_tests(globals())
