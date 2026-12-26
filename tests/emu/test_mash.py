import random
import sys

from ctr import MODES
from harness import *
from pictures import bitmap

STEPS = 250
BUTTONS = {"A": 9, "B": 3, "X": 4, "Y": 2, "L": 1, "R": 1, "SELECT": 2, "START": 2,
           "UP": 5, "DOWN": 10, "LEFT": 3, "RIGHT": 3}
EXPECTED_ERRORS = ("deliberate", "memory allocation", "not enough memory")


STACK, STACK_SIZE = symbol("5STACK")


def stack_used(console):
    words = console.read_words(STACK, STACK_SIZE // 4)
    untouched = next(index for index, word in enumerate(words[1:], 1) if word)
    return STACK_SIZE - untouched * 4


def still_part(console):
    picture = console.screenshot()
    return picture.crop((0, 0, 400, 136)).tobytes() + picture.crop((40, 240, 360, 480)).tobytes()


def prepare(random):
    options = {"pixel_format": random.randrange(5), "mode": random.choice(list(MODES)),
               "extra_stride": random.choice((0, 16, 64)), "is_new": random.random() < 0.5}
    console = Console(PLUGIN, **options)
    if random.random() < 0.5:
        console.sd.add(HOME + "TopBackground.bmp", bitmap(34, 20, lambda x, y: (x * 7, y * 12, 90)))
        console.sd.add(HOME + "Guide/説明.txt", "説明\n".encode() * 40)
        console.sd.add(HOME + "Guide/絵.bmp", bitmap(28, 20, lambda x, y: (90, x * 9, y * 12)))
        console.sd.add(HOME + "cheats.txt", b"[a]\nD3000000 08000000\n00000200 00000001\nD2000000 00000000\n")
    console.game = console.boot()
    console.run_frames(5)
    return console


def step(console, random):
    if random.random() < 0.25:
        return console.touch(random.randrange(320), random.randrange(240), frames=random.choice((1, 2, 3)))
    if random.random() < 0.02:
        console.sd.is_full = not console.sd.is_full
    count = 1 if random.random() < 0.95 else 2
    keys = random.choices(list(BUTTONS), BUTTONS.values(), k=count)
    console.press(*keys, frames=random.choice((1, 1, 2, 3, 25)))


def mash(seed):
    chance = random.Random(seed)
    console = prepare(chance)
    original = still_part(console)
    if chance.random() < 0.7:
        open_tool(console, chance.randrange(TOOL_ABOUT))
    for _ in range(STEPS):
        step(console, chance)
        if console.record.errors:
            break
    if console.record.errors:
        (_, message), = console.record.errors
        assert any(expected in message for expected in EXPECTED_ERRORS), (seed, message)
        console.run_frames(5)
    for _ in range(30):
        if not console.game.is_locked:
            break
        console.press("B")
        console.run_frames(20)
    assert not console.game.is_locked, (seed, "ゲームが止まったまま")
    console.run_frames(5)
    if color_count(console, (224, 224, 224), (260, 0, 400, 24)) > 100:
        has_guide = HOME + "Guide/説明.txt" in console.sd.names()
        open_tool(console, TOOL_SPEED + int(has_guide))
        close_menu(console)
        console.run_frames(5)
    assert still_part(console) == original, (seed, "画面が元に戻っていない")
    loops = console.read_word(GAME_HEAP)
    console.run_frames(5)
    assert console.read_word(GAME_HEAP) != loops, (seed, "ゲームが動いていない")
    assert console.notify(4), (seed, "終了の知らせに返事がない")
    return stack_used(console), bool(console.record.errors)


if __name__ == "__main__":
    first, count = (int(argument) for argument in (sys.argv[1:] + ["0", "6"][len(sys.argv) - 1:]))
    results = [mash(seed) for seed in range(first, first + count)]
    panics = sum(is_panic for _, is_panic in results)
    print(f"{count}回とも無事（うち、わざとのパニック {panics}回）。スタックは最大 {max(used for used, _ in results)}"
          f" / {STACK_SIZE} バイト")
