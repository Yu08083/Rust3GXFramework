import heapq
import itertools
from datetime import datetime
import struct
from dataclasses import dataclass, field

from services import FileSystem, Hid, IrRst, Opened, PluginLoader, Request, SdCard, ServiceManager
from unicorn import UC_ARCH_ARM, UC_HOOK_BLOCK, UC_HOOK_INTR, UC_HOOK_MEM_INVALID, UC_HOOK_MEM_READ
from unicorn import UC_HOOK_MEM_WRITE, UC_MEM_FETCH_UNMAPPED, UC_MEM_READ_UNMAPPED, UC_MEM_WRITE
from unicorn import UC_MEM_WRITE_UNMAPPED, UC_MODE_ARM, Uc, UcError
from unicorn.arm_const import (
    UC_ARM_REG_C1_C0_2, UC_ARM_REG_C13_C0_3, UC_ARM_REG_CPSR, UC_ARM_REG_FPEXC, UC_ARM_REG_LR,
    UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3, UC_ARM_REG_R4,
    UC_ARM_REG_R5, UC_ARM_REG_R6, UC_ARM_REG_R7, UC_ARM_REG_R8, UC_ARM_REG_R9, UC_ARM_REG_R10,
    UC_ARM_REG_R11, UC_ARM_REG_R12, UC_ARM_REG_SP, UC_CPU_ARM_11MPCORE,
)

ARGUMENTS = [UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3, UC_ARM_REG_R4, UC_ARM_REG_R5]
GENERAL = [
    UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3, UC_ARM_REG_R4, UC_ARM_REG_R5, UC_ARM_REG_R6,
    UC_ARM_REG_R7, UC_ARM_REG_R8, UC_ARM_REG_R9, UC_ARM_REG_R10, UC_ARM_REG_R11, UC_ARM_REG_R12, UC_ARM_REG_SP,
    UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_CPSR,
]
CONTEXT_ID = 0x5C
PRESERVED = [UC_ARM_REG_R4, UC_ARM_REG_R5, UC_ARM_REG_R6, UC_ARM_REG_R7, UC_ARM_REG_R8, UC_ARM_REG_R9,
             UC_ARM_REG_R10, UC_ARM_REG_R11]

PAGE = 0x1000
TICKS_PER_SECOND = 268_111_856
TICKS_PER_FRAME = 4_481_136

GAME_CODE, GAME_CODE_SIZE = 0x0010_0000, 0x2000
GAME_CONSTANTS, GAME_VARIABLES = 0x0010_2000, 0x0010_3000
GAME_HEAP, GAME_HEAP_SIZE = 0x0800_0000, 0x10_0000
GAME_STACK, GAME_STACK_SIZE = 0x0FFF_0000, 0x1_0000
PLUGIN = 0x0700_0000
CONFIG = 0x1FF8_0000
TLS = 0x1FF8_2000
TLS_SIZE = 0x200
KERNEL = 0xFFF0_0000
SCRATCH = 0x0F00_0000
RETURN = SCRATCH + 0x800

PHYSICAL = 0x8000_0000
HID_PAD = PHYSICAL | 0x1014_6000
LCD = PHYSICAL | 0x1040_0000
FILLS = PHYSICAL | 0x1020_2000
CONFIG_PHYSICAL = 0x1FFF_3000
VRAM = PHYSICAL | 0x1800_0000
EVENTS = PHYSICAL | 0x2000_0000

KEYS = {name: 1 << bit for bit, name in enumerate(
    ["A", "B", "SELECT", "START", "RIGHT", "LEFT", "UP", "DOWN", "R", "L", "X", "Y"])}
EXTRA_KEYS = {"ZL": 1 << 14, "ZR": 1 << 15, "C_RIGHT": 1 << 24, "C_LEFT": 1 << 25, "C_UP": 1 << 26, "C_DOWN": 1 << 27,
              "PAD_RIGHT": 1 << 28, "PAD_LEFT": 1 << 29, "PAD_UP": 1 << 30, "PAD_DOWN": 1 << 31}
HEIGHT = 240
BYTES_PER_PIXEL = [4, 3, 2, 2, 2]

LINES, FIRST_LINE, UPDATE_LINE = 414, 2, 402
TICKS_PER_LINE = TICKS_PER_FRAME // LINES
ACCESS_TICKS, NEXT_ACCESS_TICKS = 70, 4


@dataclass(frozen=True)
class Screen:
    width: int
    controller: int
    fill: int
    left: tuple
    right: tuple


TOP = Screen(400, LCD + 0x400, FILLS + 0x204, (VRAM, VRAM + 0x10_0000), (VRAM + 0x20_0000, VRAM + 0x30_0000))
BOTTOM = Screen(320, LCD + 0x500, FILLS + 0xA04, (VRAM + 0x40_0000, VRAM + 0x50_0000), (0, 0))
SCREENS = (TOP, BOTTOM)
MODES = {"2d": (1 << 6, 400), "3d": (1 << 5, 400), "wide": (0, 800)}

GAME_ENTRY = [0xE3A04302, 0xE5940000, 0xE2800001, 0xE5840000, 0xE3A00064, 0xE3A01007, 0xEB000078,
              0xE5840004, 0xE59F0008, 0xE3A01000, 0xEF00000A, 0xEAFFFFF4, 0x004C4B40]
GAME_DAMAGE = [0xE59F2010, 0xE92D4010, 0xE1A04080, 0xE0840001, 0xE0800002, 0xE8BD8010, 0x00001234]
RETURN_ONE = [0xE3A00001, 0xE12FFF1E]
DAMAGE, WALL_CHECK, VERSION = GAME_CODE + 0x200, GAME_CODE + 0x300, GAME_CODE + 0x380
SPEED_CODE = GAME_CODE + 0x3A0


@dataclass
class Thread:
    name: str
    index: int
    priority: int
    context: object = None
    state: str = "ready"
    wake_at: int = 0
    waits_for: int = 0
    is_locked: bool = False

    @property
    def tls(self):
        return TLS + self.index * TLS_SIZE

    @property
    def kernel_object(self):
        return KERNEL + self.index * 0x100


@dataclass
class Loaded:
    title: str
    flags: int
    heap: int
    heap_size: int
    size: int


@dataclass
class Record:
    log: list = field(default_factory=list)
    errors: list = field(default_factory=list)
    calls: list = field(default_factory=list)
    exceptions: list = field(default_factory=list)


class Crash(Exception):
    pass


class Console:
    def __init__(self, path, *, pixel_format=1, extra_stride=0, mode="2d", is_new=False, has_room=True,
                 plugin_path="/luma/plugins/0004000000086300/test.3gx"):
        self.cpu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        self.cpu.ctl_set_cpu_model(UC_CPU_ARM_11MPCORE)
        self.cpu.reg_write(UC_ARM_REG_C1_C0_2, 0xF << 20)
        self.cpu.reg_write(UC_ARM_REG_FPEXC, 1 << 30)

        self.now = 0
        self.instructions = 0
        self.record = Record()
        self.threads = []
        self.current = None
        self.objects = {}
        self.pending = None
        self.fault = None
        self.regions = []
        self.watchpoints = [None, None]
        self.slack = 1
        self._touched = None
        self._invalid = None
        self._has_called = False
        self.events = []
        self._event_order = itertools.count()
        self._next_access = None
        self.plugin_path = plugin_path

        self._map_memory()
        if not has_room:
            self.write_words(GAME_CODE + GAME_CODE_SIZE - 0x100, [0xFFFF_FFFF] * 0x40)
        self.write_words(CONFIG + 0x30, [7 if is_new else 0])
        self.set_clock(datetime(2026, 12, 24, 21, 5, 9))
        self.hid, self.ir = Hid(self), IrRst(self)
        self.loader, self.sd = PluginLoader(self), SdCard()
        self.sd.add(plugin_path, b"")
        self.services = {"hid:USER": self.hid, "ir:rst": self.ir, "fs:USER": FileSystem(self)}
        self.set_buttons()
        self.set_framebuffers(pixel_format, extra_stride, mode)
        self.cpu.hook_add(UC_HOOK_INTR, self._on_svc)
        self.cpu.hook_add(UC_HOOK_BLOCK, self._on_block)
        self.cpu.hook_add(UC_HOOK_MEM_READ | UC_HOOK_MEM_WRITE, self._on_physical_access,
                          begin=PHYSICAL, end=0xBFFF_FFFF)
        self.cpu.hook_add(UC_HOOK_MEM_INVALID, self._on_invalid_access)
        self.plugin = self._load_plugin(open(path, "rb").read())


    def _map(self, address, size, state):
        self.cpu.mem_map(address, size)
        if state:
            self.regions.append((address, size, state))
            self.regions.sort()

    def _map_memory(self):
        code, private, shared = 4, 5, 6
        self._map(GAME_CODE, GAME_CODE_SIZE, code)
        self._map(GAME_CONSTANTS, PAGE, code)
        self._map(GAME_VARIABLES, PAGE, private)
        self._map(GAME_HEAP, GAME_HEAP_SIZE, private)
        self._map(GAME_STACK, GAME_STACK_SIZE, private)
        self._map(CONFIG, 2 * PAGE, shared)
        for address, size in [(TLS, 2 * PAGE), (KERNEL, PAGE), (SCRATCH, PAGE), (HID_PAD, PAGE),
                              (LCD, PAGE), (FILLS, PAGE), (PHYSICAL | CONFIG_PHYSICAL, PAGE),
                              (VRAM, 0x60_0000), (EVENTS, PAGE)]:
            self._map(address, size, None)
        self.write_words(GAME_CODE, GAME_ENTRY)
        self.write_words(DAMAGE, GAME_DAMAGE)
        for function in (WALL_CHECK, VERSION, SPEED_CODE):
            self.write_words(function, RETURN_ONE)

    def read_word(self, address):
        return struct.unpack("<I", self.cpu.mem_read(address, 4))[0]

    def read_words(self, address, count):
        return list(struct.unpack(f"<{count}I", self.cpu.mem_read(address, count * 4)))

    def write_words(self, address, words):
        self.cpu.mem_write(address, struct.pack(f"<{len(words)}I", *words))
        if GAME_CODE <= address < GAME_CODE + GAME_CODE_SIZE:
            self.cpu.ctl_remove_cache(address, address + len(words) * 4)

    def _on_physical_access(self, _cpu, _access, address, size, _value, _data):
        if address % size:
            self.fault = f"物理メモリへの境界をまたぐアクセス: 0x{address:08X} ({size}バイト)"
            self.cpu.emu_stop()
        self.now += NEXT_ACCESS_TICKS if address == self._next_access else ACCESS_TICKS
        self._next_access = address + size
        if address in (TOP.controller + 0x54, BOTTOM.controller + 0x54):
            self.write_words(address, [self.line])


    def _load_plugin(self, file):
        word = lambda offset: struct.unpack_from("<I", file, offset)[0]
        assert file[:8] == b"3GX$0002"
        flags = word(0x30)
        assert flags & 0b11 == 0b11, "読み込み用と退避用の関数が必要"

        sizes = [word(offset) for offset in (0x64, 0x68, 0x6C)]
        image = file[word(0x58):word(0x58) + sum(sizes)]
        checksum = self._run_loader_function(file, word(0x74), image, file[0x38:0x48])
        assert checksum == word(0x34), "読み込み時の検査に失敗"
        for offset in (0x78, 0x7C):
            assert file[word(offset):][:128] == file[word(0x74):][:128]

        region = [5, 2, 10, 5][flags >> 2 & 3] << 20
        size = (0x100 + sum(sizes) + word(0x70) + PAGE) & ~(PAGE - 1)
        heap = 0x0600_0000 | 0x3_4000
        heap_size = region - size
        self._map(PLUGIN, size, 6)
        self._map(heap, heap_size, 6)
        self.cpu.mem_write(PLUGIN + 0x100, bytes(image))
        self.cpu.mem_write(PLUGIN + 0x100 + len(image), b"\xCD" * word(0x70))
        is_default = self.plugin_path.endswith("/default.3gx")
        self.write_words(PLUGIN, [0x24584733, word(8), heap, heap_size, size, int(is_default), EVENTS, EVENTS + 4, 0, 0])
        self.write_words(EVENTS, [0, 0])
        self.set_foreground(True)

        title = file[word(0x1C):][:word(0x18)].rstrip(b"\0").decode()
        return Loaded(title, flags, heap, heap_size, size)

    def _run_loader_function(self, file, offset, image, arguments):
        nop = 0xE320F000
        words = struct.unpack_from("<32I", file, offset)
        assert nop in words, "NOP の終端がない"
        self.write_words(SCRATCH, words[:words.index(nop)])
        self.cpu.mem_write(SCRATCH + 0x400, bytes(arguments))
        start = GAME_HEAP
        self.cpu.mem_write(start, bytes(image))
        result = self.call(SCRATCH, [start, start + len(image), SCRATCH + 0x400])
        self.cpu.mem_write(start, bytes(len(image)))
        return result

    def call(self, function, arguments):
        saved = self.cpu.context_save()
        for register, value in zip(ARGUMENTS, arguments):
            self.cpu.reg_write(register, value)
        self.cpu.reg_write(UC_ARM_REG_LR, RETURN)
        self.cpu.reg_write(UC_ARM_REG_SP, SCRATCH + PAGE)
        self.execute(function)
        result = self.cpu.reg_read(UC_ARM_REG_R0)
        self.cpu.context_restore(saved)
        return result

    def execute(self, function):
        calls = 0
        self.cpu.reg_write(UC_ARM_REG_PC, function)
        while (pc := self.cpu.reg_read(UC_ARM_REG_PC)) != RETURN:
            assert calls < 10_000 and not self.fault, f"関数から戻らない（{self.fault}）"
            self.cpu.emu_start(pc, RETURN)
            calls += 1


    def boot(self):
        game = self._new_thread("game", 0x30)
        stack = GAME_STACK + GAME_STACK_SIZE - 0x104
        preserved = [0xA0000000 + index for index in range(len(PRESERVED))]
        for register, value in zip(PRESERVED, preserved):
            self.cpu.reg_write(register, value)
        self.cpu.reg_write(UC_ARM_REG_SP, stack)
        self.cpu.reg_write(UC_ARM_REG_LR, RETURN)
        self.cpu.reg_write(UC_ARM_REG_PC, PLUGIN + 0x100)
        game.context = self.cpu.context_save()

        self.run_until(lambda: game.state == "ready" and self._pc_of(game) == RETURN, seconds=11)
        self.cpu.context_restore(game.context)
        assert self.cpu.reg_read(UC_ARM_REG_SP) == stack, "SP が戻っていない"
        assert [self.cpu.reg_read(register) for register in PRESERVED] == preserved

        self.cpu.reg_write(UC_ARM_REG_PC, GAME_CODE)
        game.context = self.cpu.context_save()
        return game

    def _new_thread(self, name, priority):
        thread = Thread(name, len(self.threads), priority)
        self.threads.append(thread)
        self.write_words(thread.kernel_object + 0x26 * 4, [thread.tls])
        return thread

    def _pc_of(self, thread):
        saved = self.cpu.context_save()
        self.cpu.context_restore(thread.context)
        pc = self.cpu.reg_read(UC_ARM_REG_PC)
        self.cpu.context_restore(saved)
        return pc

    def thread(self, name):
        return next(thread for thread in self.threads if thread.name == name)


    def run_frames(self, count):
        end = self.now + count * TICKS_PER_FRAME
        self.run_until(lambda: self.now >= end, seconds=count)

    def run_until(self, done, seconds=5.0):
        limit = self.now + int(seconds * TICKS_PER_SECOND)
        while not done():
            if self.now > limit:
                raise Crash(f"時間切れ（ログ: {self.record.log[-3:]}）")
            self._run_events()
            self._wake_sleepers()
            ready = [t for t in self.threads if t.state == "ready" and not t.is_locked]
            ready = [t for t in ready if self._pc_of(t) != RETURN]
            if ready:
                self._run_slice(min(ready, key=lambda thread: thread.priority))
            else:
                timed = [t.wake_at for t in self.threads if t.state != "ready" and t.wake_at > self.now]
                timed += [time for time, *_ in self.events[:1]]
                self.now = min(timed, default=self.now + TICKS_PER_FRAME)

    def schedule(self, delay, action):
        heapq.heappush(self.events, (self.now + delay, next(self._event_order), action))

    def _run_events(self):
        while self.events and self.events[0][0] <= self.now:
            heapq.heappop(self.events)[2]()

    @property
    def line(self):
        return self.now // TICKS_PER_LINE % LINES

    def _wake_sleepers(self):
        for thread in self.threads:
            if thread.state in ("sleep", "event") and 0 < thread.wake_at <= self.now:
                timed_out = thread.state == "event"
                self._resume(thread, 0x0940_1BFE if timed_out else 0)

    def _resume(self, thread, result):
        saved = self.cpu.context_save()
        self.cpu.context_restore(thread.context)
        self.cpu.reg_write(UC_ARM_REG_R0, result)
        thread.context = self.cpu.context_save()
        self.cpu.context_restore(saved)
        thread.state, thread.wake_at, thread.waits_for = "ready", 0, 0

    def _run_slice(self, thread):
        self.current = thread
        self.cpu.context_restore(thread.context)
        self.cpu.reg_write(UC_ARM_REG_C13_C0_3, thread.tls)
        try:
            self._execute(thread)
        except UcError as error:
            pc, lr = self.cpu.reg_read(UC_ARM_REG_PC), self.cpu.reg_read(UC_ARM_REG_LR)
            message = f"{thread.name}: {error} (pc=0x{pc:08X}, lr=0x{lr:08X}, ログ={self.record.log[-3:]})"
            if self._invalid is None:
                raise Crash(message)
            kind, status, address = self._invalid
            self._invalid = None
            self._raise_exception(thread, kind, status, address, message)
        if self.fault:
            raise Crash(self.fault)
        thread.context = self.cpu.context_save()
        if self.pending:
            pending, self.pending = self.pending, None
            pending()

    def _execute(self, thread):
        start = lambda count: self.cpu.emu_start(self.cpu.reg_read(UC_ARM_REG_PC), RETURN, count=count)
        self._has_called, self._touched = False, None
        if not any(self.watchpoints) or thread.name == "plugin":
            start(200_000)
        else:
            for _ in range(400):
                start(1)
                if self._touched or self._has_called or self.cpu.reg_read(UC_ARM_REG_PC) == RETURN:
                    break
        address, self._touched = self._touched, None
        if address:
            for _ in range(self.slack if thread.name != "plugin" else 0):
                if self.read_word(self.cpu.reg_read(UC_ARM_REG_PC)) & 0x0F00_0000 == 0x0F00_0000:
                    break
                start(1)
            data_abort, debug_event, self._touched = 1, 2, None
            self._raise_exception(thread, data_abort, debug_event, address, "監視しているメモリに触った")

    def _raise_exception(self, thread, kind, status, address, message):
        for owner in (thread, self.threads[0]):
            handler, stack, place = self.read_words(owner.tls + 0x40, 3)
            if handler:
                break
        else:
            raise Crash(message)
        assert PLUGIN <= handler < PLUGIN + self.plugin.size and (stack, place) == (1, 0), "受け取り方が違う"
        registers = [self.cpu.reg_read(register) for register in GENERAL]
        self.record.exceptions.append((thread.name, kind, status, address, registers[15]))
        for register in GENERAL[2:13]:
            self.cpu.reg_write(register, 0xDEAD_BEEF)
        top = (registers[13] & ~7) - 23 * 4
        self.write_words(top, [0xABCD_EF00 | kind, status, address, 0, 0, 0, *registers])
        self.cpu.reg_write(UC_ARM_REG_CPSR, registers[16] & 0x0FFF_FFDF)
        for register, value in ((UC_ARM_REG_R0, top), (UC_ARM_REG_R1, top + 24), (UC_ARM_REG_SP, top),
                                (UC_ARM_REG_LR, 0xDEAD_BEEF), (UC_ARM_REG_PC, handler)):
            self.cpu.reg_write(register, value)

    def _on_invalid_access(self, _cpu, access, address, _size, _value, _data):
        translation_fault, write = 5, 1 << 11
        self._invalid = {
            UC_MEM_FETCH_UNMAPPED: (0, translation_fault, address),
            UC_MEM_READ_UNMAPPED: (1, translation_fault, address),
            UC_MEM_WRITE_UNMAPPED: (1, translation_fault | write, address),
        }.get(access)
        return False

    def _on_watched_access(self, _cpu, access, address, size, _value, index):
        start, selected, kind, _hook = self.watchpoints[index]
        touched = any(address <= start + byte < address + size for byte in range(4) if selected >> byte & 1)
        if touched and kind & (2 if access == UC_MEM_WRITE else 1):
            self._touched = address

    def _on_block(self, _cpu, _address, size, _data):
        if self._touched:
            self.cpu.emu_stop()
        self.instructions += size // 4
        self.now += size // 4
        if self.events and self.events[0][0] <= self.now:
            self._run_events()


    def _on_svc(self, cpu, number, _data):
        if number != 2:
            pc = cpu.reg_read(UC_ARM_REG_PC)
            self.fault = f"例外 {number} (pc=0x{pc:08X}, ログ={self.record.log[-3:]})"
            cpu.emu_stop()
            return
        self._has_called = True
        call = self.read_word(cpu.reg_read(UC_ARM_REG_PC) - 4) & 0xFFFFFF
        arguments = [cpu.reg_read(register) for register in ARGUMENTS]
        self.record.calls.append((call, arguments, self.current.name))
        handler = getattr(self, f"_svc_{call:02x}", None)
        if handler is None:
            self.fault = f"未対応のカーネル呼び出し 0x{call:02X}"
            cpu.emu_stop()
            return
        for register, value in zip(ARGUMENTS, handler(*arguments) or ()):
            cpu.reg_write(register, value & 0xFFFFFFFF)
        cpu.emu_stop()

    def _block(self, state, *, nanoseconds=None, waits_for=0):
        thread = self.current
        thread.state, thread.waits_for = state, waits_for
        never = nanoseconds is None or nanoseconds < 0
        thread.wake_at = 0 if never else self.now + max(1, nanoseconds * TICKS_PER_SECOND // 1_000_000_000)

    def new_object(self, kind, **details):
        handle = 0x1_0000 + len(self.objects)
        self.objects[handle] = {"kind": kind, "signaled": False, "open": True, **details}
        return handle

    def _svc_02(self, _r0, _r1, address, *_):
        start = 0
        for base, size, state in self.regions:
            if address < base:
                return 0, start, base - start, 0, 0, 0
            if address < base + size:
                permission = {GAME_CODE: 5, GAME_CONSTANTS: 1}.get(base, 3)
                return 0, base, size, permission, state, 0
            start = base + size
        return 0, start, 0x4000_0000 - start, 0, 0, 0

    def _svc_08(self, priority, entry, argument, stack, processor, _):
        assert stack % 8 == 0, "スタックが8バイト境界ではない"
        assert processor in (0xFFFFFFFE, 0) and 0x18 <= priority <= 0x3F
        thread = self._new_thread("plugin", priority)
        saved = self.cpu.context_save()
        self.cpu.reg_write(UC_ARM_REG_PC, entry)
        self.cpu.reg_write(UC_ARM_REG_SP, stack)
        self.cpu.reg_write(UC_ARM_REG_R0, argument)
        self.cpu.reg_write(UC_ARM_REG_LR, 0)
        thread.context = self.cpu.context_save()
        self.cpu.context_restore(saved)
        return 0, self.new_object("thread")

    def _svc_09(self, *_):
        self.current.state = "dead"

    def _svc_0a(self, low, high, *_):
        self._block("sleep", nanoseconds=high << 32 | low)
        return (0,)

    def _svc_17(self, *_):
        return 0, self.new_object("event")

    def _svc_18(self, handle, *_):
        waiting = [t for t in self.threads if t.state == "event" and t.waits_for == handle]
        if waiting:
            thread = min(waiting, key=lambda t: t.priority)
            self._after_slice(lambda: self._resume(thread, 0))
        else:
            self.objects[handle]["signaled"] = True
        return (0,)

    def _svc_21(self, *_):
        return 0, self.new_object("arbiter")

    def _svc_22(self, arbiter, address, kind, value, *_):
        assert self.objects[arbiter]["kind"] == "arbiter"
        signed = lambda word: word - (1 << 32) if word >> 31 else word
        if kind == 0:
            waiting = [t for t in self.threads if t.state == "arbiter" and t.waits_for == address]
            count = signed(value) if signed(value) >= 0 else len(waiting)
            for thread in waiting[:count]:
                self._after_slice(lambda thread=thread: self._resume(thread, 0))
        elif signed(self.read_word(address)) < signed(value):
            self._block("arbiter", waits_for=address)
        return (0,)

    def _after_slice(self, action):
        previous = self.pending

        def run():
            if previous:
                previous()
            action()
        self.pending = run

    def _svc_23(self, handle, *_):
        item = self.objects[handle]
        if isinstance(item.get("service"), Opened) and not item["service"].is_closed:
            self.fault = f"{item['kind']} を閉じる前に接続を切った"
        item["open"] = False
        return (0,)

    def _svc_24(self, handle, _r1, low, high, *_):
        event = self.objects[handle]
        if event["signaled"]:
            event["signaled"] = False
        else:
            self._block("event", nanoseconds=high << 32 | low, waits_for=handle)
        return (0,)

    def _svc_28(self, *_):
        return self.now, self.now >> 32

    def _svc_29(self, _r0, handle, kind, *_):
        assert (handle, kind) == (0xFFFF8001, 0x10000)
        return 0, CONTEXT_ID, 0

    def _svc_7c(self, kind, first, second, third, *_):
        if kind == 0x10003:
            self.record.log.append("監視の機能を有効にした")
        elif kind == 0x10004:
            self._set_watchpoint(first, None)
        else:
            index = {0x10005: 0, 0x10006: 1}[kind]
            enabled, user_mode, linked = 1, 2 << 1, 1 << 20 | (4 + index) << 16
            settings = second & ~(3 << 3 | 0xF << 5)
            assert first % 4 == 0 and third == CONTEXT_ID and settings == enabled | user_mode | linked, hex(second)
            self._set_watchpoint(index, (first, second >> 5 & 0xF, second >> 3 & 3))
        return (0,)

    def _set_watchpoint(self, index, settings):
        if self.watchpoints[index]:
            self.cpu.hook_del(self.watchpoints[index][3])
            self.watchpoints[index] = None
        if settings:
            start = settings[0]
            hook = self.cpu.hook_add(UC_HOOK_MEM_READ | UC_HOOK_MEM_WRITE, self._on_watched_access, index,
                                     begin=start - 60, end=start + 3)
            self.watchpoints[index] = (*settings, hook)

    def _svc_2a(self, _r0, _kind, _parameter, *_):
        return 0xD8E0_07ED, 0, 0

    def _svc_2b(self, _r0, process, kind, *_):
        assert process == 0xFFFF8001
        value = {0x10001: 0x0004000000086300,
                 0x10002: GAME_CODE_SIZE, 0x10003: PAGE, 0x10004: PAGE,
                 0x10005: GAME_CODE, 0x10006: GAME_CONSTANTS, 0x10007: GAME_VARIABLES}[kind]
        return 0, value, value >> 32

    def _svc_1f(self, memory, address, permission, others, *_):
        item = self.objects[memory]
        assert item["kind"] == "memory" and item["open"]
        assert 0x1000_0000 <= address and address + PAGE < 0x1400_0000 and address % PAGE == 0
        assert (permission, others) == (1, 1 << 28), "許可の指定が違う"
        self._map(address, PAGE, 6)
        item["service"].address = address
        item["service"].publish()
        return (0,)

    def _svc_2d(self, _r0, name, *_):
        name = bytes(self.cpu.mem_read(name, 12)).split(b"\0")[0].decode()
        in_use = any(o["kind"] == name and o["open"] for o in self.objects.values())
        assert not in_use, f"{name} への接続を閉じ忘れている"
        service = {"plg:ldr": self.loader, "srv:": ServiceManager(self)}[name]
        return 0, self.new_object(name, service=service)

    def _svc_32(self, session, *_):
        target = self.objects[session]
        assert target["open"], "閉じた接続を使っている"
        service = target.get("service") or self.services[target["kind"]]
        try:
            service.handle(Request.read(self))
        except AssertionError as error:
            self.fault = f"{target['kind']}: {error}"
        return (0,)

    def _svc_3c(self, *_):
        raise Crash("プロセスが Break で停止")

    def _svc_3d(self, text, size, *_):
        self.record.log.append(bytes(self.cpu.mem_read(text, size)).decode())
        return (0,)

    def _svc_90(self, address, *_):
        assert address & ~0xFFF == CONFIG
        return (CONFIG_PHYSICAL | address & 0xFFF,)

    def _svc_92(self, *_):
        return ()

    def _svc_94(self, *_):
        return ()

    def _svc_b3(self, process, operation, lock, predicate, *_):
        assert process == 0xFFFF8001 and operation == 5
        self._after_slice(lambda: self._schedule(bool(lock), predicate))
        return (0,)

    def _schedule(self, lock, predicate):
        for thread in self.threads:
            if thread.state != "dead" and self.call(predicate, [thread.kernel_object]) & 0xFF:
                thread.is_locked = lock


    def set_clock(self, time):
        milliseconds = int((time - datetime(1900, 1, 1)).total_seconds() * 1000)
        reference = struct.pack("<QQQq", milliseconds, self.now, TICKS_PER_SECOND, 0)
        self.cpu.mem_write(CONFIG + PAGE, struct.pack("<I28x", 7) + b"\xEE" * 32 + reference)

    def set_buttons(self, *names, circle_pad=(0, 0), c_stick=(0, 0), touch=None):
        held = sum(KEYS[name] for name in names if name in KEYS)
        extra = sum(EXTRA_KEYS[name] for name in names if name not in KEYS)
        self.cpu.mem_write(HID_PAD, struct.pack("<H", ~held & 0xFFF))
        self.hid.update(held | extra & 0xF000_0000, circle_pad, touch)
        self.ir.update(extra & 0x0FFF_FFFF, c_stick)

    def touch(self, x, y, frames=2):
        self.press(touch=(x, y), frames=frames)

    def press(self, *names, frames=2, **others):
        self.set_buttons(*names, **others)
        self.run_frames(frames)
        self.set_buttons()
        self.run_frames(2)

    def reserve(self, frames, *names):
        for delay, held in ((frames, names), (frames + 2, ())):
            self.schedule(delay * TICKS_PER_FRAME, lambda held=held: self.set_buttons(*held))

    def set_foreground(self, is_running):
        self.write_words(PHYSICAL | CONFIG_PHYSICAL | 0xF0, [1 if is_running else 2])

    def notify(self, event):
        self.write_words(EVENTS, [event])
        self.write_words(EVENTS + 4, [0xFFFFFFFF])
        try:
            self.run_until(lambda: self.read_word(EVENTS + 4) == 0, seconds=1)
            return True
        except Crash:
            return False


    def set_framebuffers(self, pixel_format, extra_stride, mode):
        self.format, self.mode = pixel_format, mode
        self.stride = HEIGHT * BYTES_PER_PIXEL[pixel_format] + extra_stride
        for screen in SCREENS:
            for index, address in enumerate(self.buffers(screen)):
                size = self.stride * self.columns(screen)
                pattern = bytes((position * 7 + index * 50) & 0xFF for position in range(256))
                self.cpu.mem_write(address, (pattern * (size // 256 + 1))[:size])
            mode_bits = MODES[mode][0] if screen is TOP else 0
            to_physical = lambda addresses: [address & ~PHYSICAL for address in addresses]
            self.write_words(screen.controller + 0x68, to_physical(screen.left))
            self.write_words(screen.controller + 0x94, to_physical(screen.right))
            self.write_words(screen.controller + 0x70, [0x0008_0300 | mode_bits | pixel_format])
            self.write_words(screen.controller + 0x90, [self.stride])
            self.write_words(screen.controller + 0x00, [0x1C2])
            self.write_words(screen.controller + 0x24, [LINES - 1])
            self.write_words(screen.controller + 0x40, [(UPDATE_LINE + 4) << 16 | UPDATE_LINE])
            self.write_words(screen.fill, [0x0100_0000])
        self.show_buffer(0)

    def show_buffer(self, index):
        for screen in SCREENS:
            self.write_words(screen.controller + 0x78, [index])

    def columns(self, screen):
        return MODES[self.mode][1] if screen is TOP else screen.width

    def buffers(self, screen):
        return screen.left + screen.right if screen is TOP and self.mode == "3d" else screen.left

    def contents(self):
        shown = self.read_word(TOP.controller + 0x78) & 1
        by_state = {True: [], False: []}
        for screen in SCREENS:
            for index, address in enumerate(self.buffers(screen)):
                data = bytes(self.cpu.mem_read(address, self.stride * self.columns(screen)))
                by_state[index % 2 == shown].append(data)
        return by_state[True], by_state[False]

    def screenshot(self, *, right_eye=False):
        from PIL import Image
        shown = self.read_word(TOP.controller + 0x78) & 1
        size = BYTES_PER_PIXEL[self.format]
        picture = Image.new("RGB", (400, HEIGHT * 2))
        for screen, left, top in ((TOP, 0, 0), (BOTTOM, 40, HEIGHT)):
            address = (screen.right if right_eye and screen is TOP else screen.left)[shown]
            columns = self.columns(screen)
            raw = self.cpu.mem_read(address, self.stride * columns)
            image = Image.new("RGB", (columns, HEIGHT))
            pixels = image.load()
            for x in range(columns):
                for y in range(HEIGHT):
                    at = x * self.stride + (HEIGHT - 1 - y) * size
                    pixels[x, y] = decode(self.format, raw[at:at + size])
            picture.paste(image.resize((screen.width, HEIGHT), Image.NEAREST), (left, top))
        return picture


def decode(pixel_format, raw):
    if pixel_format == 0:
        return raw[3], raw[2], raw[1]
    if pixel_format == 1:
        return raw[2], raw[1], raw[0]
    value = raw[0] | raw[1] << 8
    shifts, widths = {
        2: ((11, 5, 0), (5, 6, 5)),
        3: ((11, 6, 1), (5, 5, 5)),
        4: ((12, 8, 4), (4, 4, 4)),
    }[pixel_format]
    return tuple((value >> s & (1 << w) - 1) * 255 // ((1 << w) - 1) for s, w in zip(shifts, widths))
