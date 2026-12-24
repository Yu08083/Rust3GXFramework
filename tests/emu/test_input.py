from harness import *

REPORT_INPUTS = 20
SIGNED = lambda word: word - (1 << 32) if word >> 31 else word


def read_inputs(console):
    console.run_frames(2)
    words = console.read_words(INPUTS, 7)
    touch = tuple(words[:2]) if words[0] != 0xFFFF else None
    names = ["ZL", "ZR", "PAD_LEFT", "C_UP", "TOUCH", "A"]
    keys = {name for bit, name in enumerate(reversed(names)) if words[6] >> bit & 1}
    return touch, tuple(map(SIGNED, words[2:4])), tuple(map(SIGNED, words[4:6])), keys


def connected(**options):
    console = start(**options)
    console.write_words(COMMAND, [REPORT_INPUTS])
    console.run_frames(3)
    return console


def test_nothing_is_connected_until_it_is_used():
    console = start()
    console.run_frames(5)
    kinds = {item["kind"] for item in console.objects.values()}
    assert not kinds & {"hid:USER", "ir:rst"}, kinds


def test_touch_and_circle_pad_are_read():
    console = connected()
    assert read_inputs(console) == (None, (0, 0), (0, 0), set())
    console.set_buttons("A", "PAD_LEFT", circle_pad=(-150, 20), touch=(319, 0))
    assert read_inputs(console) == ((319, 0), (-150, 20), (0, 0), {"A", "PAD_LEFT", "TOUCH"})
    console.set_buttons(touch=(0, 239))
    assert read_inputs(console) == ((0, 239), (0, 0), (0, 0), {"TOUCH"})
    console.set_buttons()
    assert read_inputs(console) == (None, (0, 0), (0, 0), set())


def test_new_3ds_keys_are_read():
    console = connected(is_new=True)
    console.set_buttons("ZL", "C_UP", c_stick=(3, 140))
    assert read_inputs(console) == (None, (0, 0), (3, 140), {"ZL", "C_UP"})
    console.set_buttons("ZR", "A")
    assert read_inputs(console) == (None, (0, 0), (0, 0), {"ZR", "A"})


def test_old_3ds_does_not_look_for_new_keys():
    console = connected()
    assert "ir:rst" not in {item["kind"] for item in console.objects.values()}


def test_buttons_work_without_the_service():
    console = start()
    del console.services["hid:USER"]
    console.write_words(COMMAND, [REPORT_INPUTS])
    console.run_frames(3)
    console.set_buttons("A", "PAD_LEFT", touch=(10, 10))
    assert read_inputs(console) == (None, (0, 0), (0, 0), {"A"})
    assert len([line for line in console.record.log if "使えません" in line]) == 1, "毎フレーム試している"


def test_no_handles_are_leaked():
    console = connected(is_new=True)
    left = [item["kind"] for item in console.objects.values() if item["open"] and "is_kept" not in item]
    assert sorted(left) == ["arbiter", "arbiter", "fs:USER", "ir:rst", "thread"], left


if __name__ == "__main__":
    run_tests(globals())
