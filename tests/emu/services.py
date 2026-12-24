import struct
from dataclasses import dataclass, field

OK = 0
NOT_FOUND = 0xC880_4478
ALREADY_EXISTS = 0xC820_44BE
CARD_FULL = 0xC860_4664


@dataclass
class Buffer:
    kind: str
    detail: int
    address: int
    size: int


@dataclass
class Request:
    header: int
    words: list
    buffers: list = field(default_factory=list)
    process_id: bool = False

    @classmethod
    def read(cls, console):
        words = console.read_words(console.current.tls + 0x80, 64)
        header = words[0]
        normal, translated = header >> 6 & 0x3F, header & 0x3F
        request = cls(header, words[1:1 + normal])
        rest = words[1 + normal:1 + normal + translated]
        while rest:
            descriptor, value, *rest = rest
            if descriptor == 0x20:
                request.process_id = True
            elif descriptor & 0x8:
                request.buffers.append(Buffer("mapped", descriptor >> 1 & 3, value, descriptor >> 4))
            elif descriptor & 0xF == 0x2:
                request.buffers.append(Buffer("static", descriptor >> 10 & 0xF, value, descriptor >> 14))
            else:
                raise AssertionError(f"知らない引数の種類 0x{descriptor:X}")
        return request


class Service:

    def __init__(self, console):
        self.console = console

    def handle(self, request):
        handler = getattr(self, f"_{request.header:08x}", None)
        assert handler, f"{type(self).__name__}: 未対応の要求 0x{request.header:08X}"
        reply = handler(request) or [OK]
        self.console.write_words(self.console.current.tls + 0x80, [request.header & 0xFFFF_0000 | len(reply) << 6, *reply])

    def memory(self, buffer):
        return bytes(self.console.cpu.mem_read(buffer.address, buffer.size))


class PluginLoader(Service):
    arbiter = None

    def _00090000(self, _request):
        if self.arbiter is None:
            self.arbiter = self.console.new_object("arbiter")
        return [OK, 0, self.arbiter]

    def _00070044(self, request):
        texts = []
        for buffer in request.buffers:
            assert (buffer.kind, buffer.detail) == ("mapped", 1), "読み取り専用バッファの指定が違う"
            text = self.memory(buffer)
            assert text.endswith(b"\0")
            texts.append(text[:-1].decode("ascii"))
        self.console.record.errors.append(tuple(texts))

    def _000a0002(self, request):
        buffer, = request.buffers
        assert buffer.kind == "mapped" and buffer.detail & 2 and buffer.size >= 255
        self.console.cpu.mem_write(buffer.address, self.console.plugin_path.encode() + b"\0")
        return [OK, buffer.size << 4 | 0xE, buffer.address]


class ServiceManager(Service):
    is_registered = False

    def _00010002(self, request):
        assert request.process_id
        self.is_registered = True

    def _00050100(self, request):
        assert self.is_registered, "登録していない"
        low, high, length, flags = request.words
        name = struct.pack("<II", low, high)[:length].decode()
        assert flags == 1, "空きがないときに待ち続けてしまう"
        if name not in self.console.services:
            return [0xD040_6401]
        return [OK, 0x10, self.console.new_object(name)]


class SharedMemoryService(Service):

    def __init__(self, console, size):
        super().__init__(console)
        self.content = bytearray(size)
        self.address = None

    def put(self, at, *words):
        struct.pack_into(f"<{len(words)}I", self.content, at * 4, *words)

    def publish(self):
        if self.address is not None:
            self.console.cpu.mem_write(self.address, bytes(self.content))


class Hid(SharedMemoryService):

    def __init__(self, console):
        super().__init__(console, 0x2B0)
        self.index = 0
        self.update(0, (0, 0), None)

    def _000a0000(self, _request):
        handles = [self.console.new_object("memory", service=self)]
        handles += [self.console.new_object("event") for _ in range(5)]
        return [OK, 0x1400_0000, *handles]

    def update(self, keys, circle_pad, touch):
        self.index = (self.index + 1) % 8
        time = self.console.now
        pack = lambda x, y: (x & 0xFFFF) | (y & 0xFFFF) << 16
        for entry in range(8):
            is_newest = entry == self.index
            self.put(10 + entry * 4, keys if is_newest else 0xFFFF_FFFF, 0, 0,
                     pack(*circle_pad) if is_newest else 0x7FFF_7FFF)
            self.put(50 + entry * 2, pack(*(touch or (0, 0))) if is_newest else 0x0042_0042,
                     int(touch is not None) if is_newest else 1)
        self.put(0, time & 0xFFFF_FFFF, time >> 32, 0, 0, self.index)
        self.put(42, time & 0xFFFF_FFFF, time >> 32, 0, 0, self.index)
        self.publish()


class IrRst(SharedMemoryService):

    def __init__(self, console):
        super().__init__(console, 0x98)
        self.is_started = False
        self.index = 0

    def _00010000(self, _request):
        return [OK, 0x0400_0000, self.console.new_object("memory", service=self), self.console.new_object("event")]

    def _00020080(self, request):
        assert request.words[0] >= 10
        assert not self.is_started, "二重に始めている"
        self.is_started = True

    def update(self, keys, stick):
        if not self.is_started:
            return
        self.index = (self.index + 1) % 8
        self.put(6 + self.index * 4, keys, 0, 0, (stick[0] & 0xFFFF) | (stick[1] & 0xFFFF) << 16)
        self.put(0, self.console.now & 0xFFFF_FFFF, 0, 0, 0, self.index)
        self.publish()


class SdCard:

    def __init__(self):
        self.files, self.folders = {}, {"/": "/"}
        self.is_full = False
        self.speed = 1

    def add(self, path, content):
        for at in [at for at, letter in enumerate(path) if letter == "/" and at]:
            self.folders.setdefault(path[:at].lower(), path[:at])
        self.files[path.lower()] = (path, bytearray(content))

    def read(self, path):
        return bytes(self.files[path.lower()][1])

    def names(self):
        return sorted(path for path, _ in self.files.values())

    def has_parent(self, path):
        return (path.rsplit("/", 1)[0] or "/").lower() in self.folders

    def children(self, folder):
        prefix = folder.lower().rstrip("/") + "/"
        inside = lambda key: key != "/" and key.startswith(prefix) and "/" not in key[len(prefix):]
        found = [(path, True, 0) for key, path in self.folders.items() if inside(key)]
        found += [(path, False, len(content)) for key, (path, content) in self.files.items() if inside(key)]
        return [(path.rsplit("/", 1)[1], *rest) for path, *rest in found]


class FileSystem(Service):
    ARCHIVE = (0x1234_5678, 0x9ABC_DEF0)
    is_initialized = False

    def path(self, words, buffer, identifier):
        kind, size = words
        assert (buffer.kind, buffer.detail, buffer.size) == ("static", identifier, size)
        assert kind == 4, "場所は UTF-16 で渡す"
        text = self.memory(buffer).decode("utf-16-le")
        assert text.endswith("\0") and "\0" not in text[:-1] and text.startswith("/"), repr(text)
        assert text == "/\0" or not text.endswith("/\0"), "最後の / は要らない"
        return text[:-1]

    def _08010002(self, request):
        assert request.process_id
        self.is_initialized = True

    def _080c00c2(self, request):
        assert self.is_initialized, "初期化していない"
        buffer, = request.buffers
        assert request.words == [9, 1, 1] and (buffer.kind, buffer.detail, buffer.size) == ("static", 0, 1)
        return [OK, *self.ARCHIVE]

    def _080201c2(self, request):
        zero, low, high, kind, size, access, attributes = request.words
        assert (zero, low, high, attributes) == (0, *self.ARCHIVE, 0)
        sd, path = self.console.sd, self.path((kind, size), request.buffers[0], 0)
        if path.lower() not in sd.files:
            if not access & 4 or not sd.has_parent(path) or path.lower() in sd.folders:
                return [NOT_FOUND, 0, 0]
            if sd.is_full:
                return [CARD_FULL, 0, 0]
            sd.files[path.lower()] = (path, bytearray())
        session = OpenedFile(self.console, sd.files[path.lower()][1], access)
        return [OK, 0x10, self.console.new_object("file", service=session)]

    def _080b0102(self, request):
        low, high, *path = request.words
        assert (low, high) == self.ARCHIVE
        path = self.path(path, request.buffers[0], 0)
        if path.lower() not in self.console.sd.folders:
            return [NOT_FOUND, 0, 0]
        session = OpenedDirectory(self.console, self.console.sd.children(path))
        return [OK, 0x10, self.console.new_object("directory", service=session)]

    def _08090182(self, request):
        zero, low, high, kind, size, attributes = request.words
        assert (zero, low, high, attributes) == (0, *self.ARCHIVE, 0)
        sd, path = self.console.sd, self.path((kind, size), request.buffers[0], 0)
        if path.lower() in sd.folders:
            return [ALREADY_EXISTS]
        if not sd.has_parent(path):
            return [NOT_FOUND]
        sd.folders[path.lower()] = path

    def _08040142(self, request):
        return self.delete(request, self.console.sd.files)

    def _08060142(self, request):
        return self.delete(request, self.console.sd.folders)

    def delete(self, request, items):
        zero, low, high, *path = request.words
        assert (zero, low, high) == (0, *self.ARCHIVE)
        path = self.path(path, request.buffers[0], 0)
        if path.lower() not in items or items is self.console.sd.folders and self.console.sd.children(path):
            return [NOT_FOUND]
        del items[path.lower()]

    def _08050244(self, request):
        zero, low, high, kind, size, low2, high2, kind2, size2 = request.words
        assert (zero, low, high, low2, high2) == (0, *self.ARCHIVE, *self.ARCHIVE)
        source = self.path((kind, size), request.buffers[0], 1)
        target = self.path((kind2, size2), request.buffers[1], 2)
        files = self.console.sd.files
        if source.lower() not in files or not self.console.sd.has_parent(target):
            return [NOT_FOUND]
        if target.lower() in files:
            return [ALREADY_EXISTS]
        files[target.lower()] = (target, files.pop(source.lower())[1])


class Opened(Service):
    is_closed = False

    def close(self):
        assert not self.is_closed
        self.is_closed = True


class OpenedFile(Opened):
    def __init__(self, console, content, access):
        super().__init__(console)
        self.content, self.access = content, access

    def spend(self, microseconds):
        self.console.now += int(268 * microseconds / self.console.sd.speed)

    def _08040000(self, _request):
        return [OK, len(self.content), 0]

    def _08050080(self, request):
        assert self.access & 2 and request.words[1] == 0
        size = request.words[0]
        self.content[size:] = b"\xEE" * max(0, size - len(self.content))

    def _080200c2(self, request):
        offset, high, size = request.words
        buffer, = request.buffers
        assert high == 0 and (buffer.kind, buffer.detail) == ("mapped", 2) and 0 < size == buffer.size
        data = bytes(self.content[offset:offset + size])
        self.console.cpu.mem_write(buffer.address, data)
        self.spend(300 + len(data) // 8)
        return [OK, len(data)]

    def _08030102(self, request):
        offset, high, size, _flags = request.words
        buffer, = request.buffers
        assert self.access & 2 and high == 0
        assert (buffer.kind, buffer.detail) == ("mapped", 1) and 0 < size == buffer.size
        self.spend(300 + size // 4)
        if self.console.sd.is_full:
            return [CARD_FULL, 0]
        if offset > len(self.content):
            self.content.extend(b"\xEE" * (offset - len(self.content)))
        self.content[offset:offset + size] = self.memory(buffer)
        return [OK, size]

    def _08080000(self, _request):
        self.close()


class OpenedDirectory(Opened):
    def __init__(self, console, entries):
        super().__init__(console)
        self.entries = entries

    def _08010042(self, request):
        count, = request.words
        buffer, = request.buffers
        assert (buffer.kind, buffer.detail, buffer.size) == ("mapped", 2, count * 0x228)
        taken, self.entries = self.entries[:count], self.entries[count:]
        for index, (name, is_folder, size) in enumerate(taken):
            raw = name.encode("utf-16-le").ljust(0x20C, b"\0") + bytes(14) + b"\1\0"
            raw += struct.pack("<IQ", 1 if is_folder else 1 << 16, size)
            self.console.cpu.mem_write(buffer.address + index * 0x228, raw)
        return [OK, len(taken)]

    def _08020000(self, _request):
        self.close()
