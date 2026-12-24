from dataclasses import dataclass

from ctr import BOTTOM, FIRST_LINE, HEIGHT, LINES, TICKS_PER_LINE, TOP, UPDATE_LINE

COLUMNS_PER_STEP = 10
MICROSECOND = 268


@dataclass
class Frame:
    left: bytes
    right: bytes
    game: bytes
    stride: int
    copies: int
    pixel_size: int

    @property
    def step(self):
        return self.stride * self.copies

    def boxes(self, eyes="both"):
        return [self._box(eye) for eye in (self.left, self.right) if eye is not None]

    def _box(self, shown):
        if shown == self.game:
            return None
        columns, rows = [], []
        for x in range(len(self.game) // self.step):
            ours, theirs = (data[x * self.step:(x + 1) * self.step] for data in (shown, self.game))
            if ours != theirs:
                changed = [at % self.stride // self.pixel_size for at in range(self.step) if ours[at] != theirs[at]]
                columns.append(x)
                rows += (min(changed), max(changed))
        return columns[0], HEIGHT - 1 - max(rows), columns[-1] + 1, HEIGHT - min(rows)

    def crop(self, box):
        left, top, right, bottom = box
        low, high = (HEIGHT - bottom) * self.pixel_size, (HEIGHT - top) * self.pixel_size
        starts = range(left * self.step, right * self.step, self.stride)
        return b"".join(self.left[start + low:start + high] for start in starts)


class Lcd:
    def __init__(self, console, *, screen=TOP, every=1, render_line=150, system_delay=40 * MICROSECOND):
        self.console = console
        self.screen, self.width = screen, screen.width
        self.first_line = FIRST_LINE + (80 if screen is BOTTOM else 0)
        self.is_stereo = console.mode == "3d" and screen is TOP
        self.every, self.render_line, self.system_delay = every, render_line, system_delay
        self.frames = []
        self.updates = self.drawn = 0
        self.wants_swap = False
        self.copies = 2 if console.mode == "wide" and screen is TOP else 1
        self.step = console.stride * self.copies
        self.pictures = [bytes(console.cpu.mem_read(address, self.step * self.width)) for address in screen.left]
        if self.is_stereo:
            for address, picture in zip(TOP.right, self.pictures):
                console.cpu.mem_write(address, picture)
        self._at_line(UPDATE_LINE, self._update)
        self._at_line(self.first_line, self._start)

    def _at_line(self, line, action):
        console = self.console
        now = console.now % (LINES * TICKS_PER_LINE)
        delay = (line * TICKS_PER_LINE - now) % (LINES * TICKS_PER_LINE)
        console.schedule(delay or LINES * TICKS_PER_LINE, action)

    @property
    def shown(self):
        return self.console.read_word(TOP.controller + 0x78) & 1


    def _update(self):
        self.updates += 1
        if self.wants_swap:
            self.console.schedule(self.system_delay, self._swap)
        if self.every and self.updates % self.every == 0 and not self.console.game.is_locked:
            self.console.schedule(self.render_line * TICKS_PER_LINE, self._render)
        self._at_line(UPDATE_LINE, self._update)

    def _swap(self):
        self.console.show_buffer(1 - self.shown)
        self.wants_swap = False

    def _render(self):
        back = 1 - self.shown
        self.drawn += 1
        pattern = bytes((position * 3 + self.drawn * 29) & 0xFF for position in range(253))
        size = self.step * self.width
        picture = (pattern * (size // len(pattern) + 1))[:size]
        for side in self._sides():
            self.console.cpu.mem_write(side[back], picture)
        self.pictures[back] = picture
        self.wants_swap = True


    def _start(self):
        self.latched, self.scanned = self.shown, ([], [])
        self._scan(0)
        self._at_line(self.first_line, self._start)

    def _sides(self):
        return (TOP.left, TOP.right) if self.is_stereo else (self.screen.left,)

    def _scan(self, column):
        for side, scanned in zip(self._sides(), self.scanned):
            start = side[self.latched] + column * self.step
            scanned.append(bytes(self.console.cpu.mem_read(start, self.step * COLUMNS_PER_STEP)))
        if column + COLUMNS_PER_STEP < self.width:
            self.console.schedule(COLUMNS_PER_STEP * TICKS_PER_LINE,
                                  lambda: self._scan(column + COLUMNS_PER_STEP))
            return
        left, right = (b"".join(scanned) if scanned else None for scanned in self.scanned)
        stride = self.console.stride
        game = self.pictures[self.latched]
        self.frames.append(Frame(left, right, game, stride, self.copies, stride // HEIGHT))

    def watch(self, count):
        first = len(self.frames)
        self.console.run_until(lambda: len(self.frames) >= first + count, seconds=count)
        return self.frames[first:first + count]
