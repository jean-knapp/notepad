"""Drives a `--features testhooks` build using window messages only.

No real mouse or keyboard input is generated and the window is shown without
taking focus, so it is safe to run while someone is using the computer.
"""
import ctypes
import os
import shutil
import subprocess
import time
from ctypes import wintypes as w

from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EXE = os.path.join(ROOT, "target-test", "release", "Notepad.exe")

u = ctypes.WinDLL("user32")
g = ctypes.WinDLL("gdi32")
u.SetProcessDPIAware()
u.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
u.SendMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
u.SendMessageW.restype = w.LPARAM
u.PrintWindow.argtypes = [w.HWND, w.HDC, w.UINT]
u.GetDC.restype = w.HDC
u.GetDC.argtypes = [w.HWND]
g.CreateCompatibleDC.restype = w.HDC
g.CreateCompatibleDC.argtypes = [w.HDC]
g.CreateCompatibleBitmap.restype = w.HBITMAP
g.CreateCompatibleBitmap.argtypes = [w.HDC, ctypes.c_int, ctypes.c_int]
g.SelectObject.argtypes = [w.HDC, w.HGDIOBJ]
g.SelectObject.restype = w.HGDIOBJ
g.GetDIBits.argtypes = [w.HDC, w.HBITMAP, w.UINT, w.UINT, ctypes.c_void_p, ctypes.c_void_p, w.UINT]
g.DeleteObject.argtypes = [w.HGDIOBJ]
g.DeleteDC.argtypes = [w.HDC]
u.ReleaseDC.argtypes = [w.HWND, w.HDC]
EnumProc = ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [("size", w.DWORD), ("width", w.LONG), ("height", w.LONG), ("planes", w.WORD),
                ("bits", w.WORD), ("compression", w.DWORD), ("image", w.DWORD), ("x", w.LONG),
                ("y", w.LONG), ("used", w.DWORD), ("important", w.DWORD)]


def class_name(h):
    b = ctypes.create_unicode_buffer(512)
    u.GetClassNameW(h, b, 512)
    return b.value


def window_rect(h):
    r = w.RECT()
    u.GetWindowRect(h, ctypes.byref(r))
    return r


def capture(h):
    r = window_rect(h)
    width, height = r.right - r.left, r.bottom - r.top
    screen = u.GetDC(None)
    dc = g.CreateCompatibleDC(screen)
    bmp = g.CreateCompatibleBitmap(screen, width, height)
    old = g.SelectObject(dc, bmp)
    u.PrintWindow(h, dc, 2)
    info = BITMAPINFOHEADER(ctypes.sizeof(BITMAPINFOHEADER), width, -height, 1, 32)
    buf = ctypes.create_string_buffer(width * height * 4)
    g.GetDIBits(dc, bmp, 0, height, buf, ctypes.byref(info), 0)
    g.SelectObject(dc, old)
    g.DeleteObject(bmp)
    g.DeleteDC(dc)
    u.ReleaseDC(None, screen)
    return Image.frombuffer("RGB", (width, height), buf.raw, "raw", "BGRX", 0, 1)


class App:
    def __init__(self, profile, *args, fresh=True, settings="x=-1500\ny=120\nw=1100\nh=750\n"):
        if fresh:
            shutil.rmtree(profile, ignore_errors=True)
            os.makedirs(profile)
            with open(os.path.join(profile, "settings.ini"), "w") as f:
                f.write(settings)
        si = subprocess.STARTUPINFO()
        si.dwFlags = subprocess.STARTF_USESHOWWINDOW
        si.wShowWindow = 4  # SW_SHOWNOACTIVATE
        env = dict(os.environ, NOTEPADLITE_DATA=profile)
        self.p = subprocess.Popen([EXE, *args], env=env, startupinfo=si)
        self.hwnd = None
        for _ in range(100):
            time.sleep(0.05)
            found = [h for h in self.windows() if class_name(h).startswith("NotepadLite:")]
            if found:
                self.hwnd = found[0]
                break
        assert self.hwnd, "window did not appear"
        time.sleep(0.8)

    def windows(self):
        out = []

        def each(h, _):
            pid = w.DWORD()
            u.GetWindowThreadProcessId(h, ctypes.byref(pid))
            if pid.value == self.p.pid and u.IsWindowVisible(h):
                out.append(h)
            return True

        u.EnumWindows(EnumProc(each), 0)
        return out

    def children(self, cls, parent=None):
        out = []

        def each(h, _):
            if class_name(h).upper() == cls.upper() and u.IsWindowVisible(h):
                out.append(h)
            return True

        u.EnumChildWindows(parent or self.hwnd, EnumProc(each), 0)
        return out

    def post(self, msg, wp=0, lp=0, hwnd=None, wait=0.35):
        u.PostMessageW(hwnd or self.hwnd, msg, wp, lp)
        time.sleep(wait)

    def command(self, n):
        self.post(0x8001, n)

    def menu(self, n):
        self.post(0x8002, n)

    def settings(self, on=True):
        self.post(0x8003, int(on))

    def context(self):
        self.post(0x8004)

    def key(self, vk, hwnd=None):
        self.post(0x100, vk, 0, hwnd)

    def click(self, x, y, hwnd=None):
        lp = (y << 16) | (x & 0xFFFF)
        self.post(0x201, 1, lp, hwnd, 0.05)
        self.post(0x202, 0, lp, hwnd)

    def editor(self):
        return self.children("RICHEDIT50W")[0]

    def type(self, text, hwnd=None):
        for ch in text:
            self.post(0x102, ord("\r" if ch == "\n" else ch), 0, hwnd or self.editor(), 0.01)
        time.sleep(0.4)

    def title(self):
        b = ctypes.create_unicode_buffer(512)
        u.GetWindowTextW(self.hwnd, b, 512)
        return b.value

    def shot(self, path):
        time.sleep(0.3)
        base = capture(self.hwnd)
        origin = window_rect(self.hwnd)
        for h in reversed(self.windows()):
            if class_name(h) == "NotepadLiteMenu":
                r = window_rect(h)
                base.paste(capture(h), (r.left - origin.left, r.top - origin.top))
        base.save(path)

    def alive(self):
        return self.p.poll() is None

    def kill(self):
        if self.alive():
            self.p.kill()
            self.p.wait()
