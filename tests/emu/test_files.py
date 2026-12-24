from harness import *

USE_FILES, USE_BIG_FILES, FAIL = 30, 31, 32


def run(console, command):
    console.record.log.clear()
    console.write_words(COMMAND, [command])
    console.run_until(lambda: console.read_word(COMMAND) == 0, seconds=5)
    return console.record.log


def assert_nothing_is_open(console):
    left = [item["kind"] for item in console.objects.values() if item["open"]]
    assert not {"file", "directory", "srv:"} & set(left), left


def test_files_and_folders():
    console = start()
    for number in range(40):
        console.sd.add(f"/多い/{number}.txt", b"")
    log = run(console, USE_FILES)
    failures = [line for line in log if line.startswith(("ファイル", "フォルダーを", "名前", "SD"))]
    assert [line for line in log if line not in failures] == [
        "書く true",
        "足す true true",
        'Some("いちに")'.join(["読む ", ""]),
        "短く書き直す true Some([120])",
        "空 true Some([])",
        "ない None false true",
        "変える true false",
        "消す true false",
        "作る true true",
        "フォルダー true false",
        "消す false true",
        "中身 記録 true 0",
        "中身 test.3gx false 0",
        "一覧 None 40",
        "共有 None",
    ], log
    assert failures == [
        "名前を変えられません：ない.txt（0xC8804478）",
        "ファイルを消せません：新しい.txt（0xC8804478）",
        "フォルダーを消せません：/x/y（0xC8804478）",
    ], failures
    assert console.sd.read(HOME + "記録/a.txt") == b"x"
    assert HOME + "記録/空.txt" in console.sd.names()
    assert_nothing_is_open(console)


def test_default_plugins_use_a_folder_for_each_title():
    console = start(plugin_path="/luma/plugins/default.3gx")
    console.sd.add("/luma/plugins/shared.txt", "\N{BYTE ORDER MARK}みんなの".encode())
    log = run(console, USE_FILES)
    assert log[-1] == '共有 Some("みんなの")', log[-1]
    assert HOME + "記録/a.txt" in console.sd.names(), console.sd.names()
    console.sd.add(HOME + "shared.txt", b"mine")
    assert run(console, USE_FILES)[-1] == '共有 Some("mine")'


def test_big_files_are_used_in_pieces():
    console = start()
    log = run(console, USE_BIG_FILES)
    assert log == ["大きさ 3145728 全て false", "端 Some(10) [47, 47, 47, 47, 47, 47, 47, 47, 47, 47, 47, 47]"], log
    content = console.sd.read("/big.bin")
    assert len(content) == 3 << 20 and all(content[at << 16] == at for at in range(48))
    assert_nothing_is_open(console)


def test_a_full_card_is_reported():
    console = start()
    console.sd.is_full = True
    log = run(console, FAIL)
    assert log == ["SDカードに書けません：/full.txt（0xC8604664）", "書けない false"], log


if __name__ == "__main__":
    run_tests(globals())
