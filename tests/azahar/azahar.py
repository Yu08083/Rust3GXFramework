import os
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

from PIL import Image
from Xlib import X, XK, display
from Xlib.ext import xtest

EXECUTABLE = os.environ.get("AZAHAR", "azahar")
KEYS = {"A": "a", "B": "s", "X": "z", "Y": "x", "L": "q", "R": "w", "SELECT": "n", "START": "m",
        "UP": "t", "DOWN": "g", "LEFT": "f", "RIGHT": "h",
        "PAD_UP": "Up", "PAD_DOWN": "Down", "PAD_LEFT": "Left", "PAD_RIGHT": "Right", "ZL": "1", "ZR": "2"}
SETTINGS = {"Renderer": {"graphics_api": 0, "use_vsync": "false", "async_presentation": "false"},
            "Debugging": {"instant_debug_log": "true"},
            "System": {"plugin_loader": "true", "is_new_3ds": "false"},
            "UI": {"firstStart": "false", "confirmClose": "false", "enable_discord_presence": "false"},
            "Miscellaneous": {"log_filter": "*:Info Debug.Emulated:Debug", "check_for_update_on_start": "false"}}
MENU_BAR = 20


class Azahar:

    def __init__(self, game, files, is_new=False):
        self.folder = Path(tempfile.mkdtemp(prefix="azahar"))
        self.sd = self.folder / "data/azahar-emu/sdmc"
        for path, content in files.items():
            target = self.sd / path.lstrip("/")
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(content)
        self._write_settings(is_new)
        self.screen = self._start_screen()
        environment = os.environ | {"DISPLAY": self.screen, "QT_XCB_GL_INTEGRATION": "none"}
        environment |= {f"XDG_{kind.upper()}_HOME": str(self.folder / kind) for kind in ("data", "config", "cache")}
        self.output = open(self.folder / "output.txt", "wb")
        self.process = subprocess.Popen([EXECUTABLE, str(game)], env=environment, stdout=self.output,
                                        stderr=self.output)
        self.display = display.Display(self.screen)
        self.origin = self._find_window()

    def _write_settings(self, is_new):
        path = self.folder / "config/azahar-emu/qt-config.ini"
        path.parent.mkdir(parents=True)
        lines = []
        for section, values in SETTINGS.items():
            lines.append(f"[{section}]")
            if section == "System":
                values = values | {"is_new_3ds": str(is_new).lower()}
            for name, value in values.items():
                lines += [f"{name}={value}", f"{name}\\default=false"]
        path.write_text("\n".join(lines) + "\n")

    def _start_screen(self):
        read, write = os.pipe()
        self.xvfb = subprocess.Popen(["Xvfb", "-displayfd", str(write), "-screen", "0", "1280x1024x24"],
                                     pass_fds=[write], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        os.close(write)
        with os.fdopen(read) as number:
            return ":" + number.readline().strip()

    def _find_window(self):
        for _ in range(200):
            time.sleep(0.1)
            assert self.process.poll() is None, (self.folder / "output.txt").read_text()
            for window in self.display.screen().root.query_tree().children:
                size = window.get_geometry()
                if size.width > 600 and window.get_attributes().map_state == X.IsViewable:
                    window.set_input_focus(X.RevertToParent, X.CurrentTime)
                    self.display.sync()
                    self.window = window
                    return size.x + (size.width - 400) // 2, size.y + MENU_BAR
        raise AssertionError("ウィンドウが出ない")


    def wait(self, seconds):
        time.sleep(seconds)
        assert self.process.poll() is None, "エミュレーターが終了した"

    def _key(self, name, is_down):
        code = self.display.keysym_to_keycode(XK.string_to_keysym(KEYS[name]))
        xtest.fake_input(self.display, X.KeyPress if is_down else X.KeyRelease, code)
        self.display.sync()

    def press(self, *names, seconds=0.1):
        for name in names:
            self._key(name, True)
        self.wait(seconds)
        for name in names:
            self._key(name, False)
        self.wait(0.15)

    def touch(self, x, y):
        left, top = self.origin
        xtest.fake_input(self.display, X.MotionNotify, x=left + 40 + x, y=top + 240 + y)
        xtest.fake_input(self.display, X.ButtonPress, 1)
        self.display.sync()
        self.wait(0.1)
        xtest.fake_input(self.display, X.ButtonRelease, 1)
        self.display.sync()
        self.wait(0.15)


    def screenshot(self):
        left, top = self.origin
        root = self.display.screen().root
        raw = root.get_image(left, top, 400, 480, X.ZPixmap, 0xFFFFFFFF)
        return Image.frombytes("RGB", (400, 480), raw.data, "raw", "BGRX")

    @property
    def log(self):
        path = self.folder / "data/azahar-emu/log/azahar_log.txt"
        return path.read_text(errors="replace") if path.exists() else ""

    def close(self):
        self.process.kill()
        self.process.wait(10)
        self.display.close()
        self.xvfb.terminate()
        self.xvfb.wait(10)

    def __enter__(self):
        return self

    def __exit__(self, kind, *_):
        self.close()
        if kind is None:
            shutil.rmtree(self.folder)
        else:
            print("エミュレーターの記録:", self.folder)
