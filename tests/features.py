"""End-to-end checks. Build first:

    cargo build --release --features testhooks --target-dir target-test
    python tests/features.py [screenshot-dir]
"""
import ctypes
import os
import subprocess
import sys
import tempfile
import time

from harness import App, EXE, u, class_name

SAVE, UNDO, FIND, FIND_NEXT, REPLACE, GO_TO, SELECT_ALL = 104, 120, 128, 129, 131, 132, 133
NEW_TAB, NEW_MARKDOWN, CLOSE_TAB, ZOOM_IN, WORD_WRAP = 100, 102, 109, 140, 144
VIEW_SYNTAX, BOLD, HEADING1 = 146, 300, 311
VK_RETURN, VK_ESCAPE = 13, 27

work = tempfile.mkdtemp(prefix="nl-test-")
profile = os.path.join(work, "profile")
shots = sys.argv[1] if len(sys.argv) > 1 else os.path.join(work, "shots")
os.makedirs(shots, exist_ok=True)
failures = []


def check(name, ok, detail=""):
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else f"  {detail}"))
    if not ok:
        failures.append(name)


def path(name, data):
    p = os.path.join(work, name)
    with open(p, "wb") as f:
        f.write(data)
    return p


def read(p):
    with open(p, "rb") as f:
        return f.read()


def text(app):
    h = app.editor()
    n = u.SendMessageW(h, 0x000E, 0, 0)
    b = ctypes.create_unicode_buffer(n + 2)
    u.SendMessageW(h, 0x000D, n + 1, ctypes.addressof(b))
    return b.value.replace("\r\n", "\n").replace("\r", "\n")


def set_text(h, s):
    b = ctypes.create_unicode_buffer(s)
    u.SendMessageW(h, 0x000C, 0, ctypes.addressof(b))


def selection(app):
    r = u.SendMessageW(app.editor(), 0x00B0, 0, 0)
    return r & 0xFFFF, (r >> 16) & 0xFFFF


def dialog(app):
    d = app.children("NotepadLiteDialog")
    return d[0] if d else None


# ---- encodings and line endings survive an edit and save ----------------------
body = ["héllo wörld", "second line", ""]
cases = {
    "utf8-crlf": ("utf-8", b"", "\r\n"),
    "utf8bom-lf": ("utf-8", b"\xef\xbb\xbf", "\n"),
    "utf16le-crlf": ("utf-16-le", b"\xff\xfe", "\r\n"),
    "utf16be-lf": ("utf-16-be", b"\xfe\xff", "\n"),
    "ansi-crlf": ("cp1252", b"", "\r\n"),
    "utf8-cr": ("utf-8", b"", "\r"),
}
for name, (codec, bom, eol) in cases.items():
    original = bom + eol.join(body).encode(codec)
    p = path(name + ".txt", original)
    a = App(profile, p)
    try:
        a.command(SAVE)
        check(f"{name}: unchanged save is byte-identical", read(p) == original, read(p))
        a.type("X")
        a.command(SAVE)
        want = bom + ("X" + eol.join(body)).encode(codec)
        check(f"{name}: edited save keeps encoding and line ends", read(p) == want, read(p))
    finally:
        a.kill()

# ---- editing, find, replace, go to --------------------------------------------
p = path("edit.txt", b"alpha beta\r\ngamma beta\r\ndelta BETA\r\n")
a = App(profile, p)
try:
    a.type("Z")
    check("typing marks the tab modified", a.title() == "*edit.txt - Notepad", a.title())
    a.command(UNDO)
    check("undo", text(a).startswith("alpha"), text(a)[:20])

    a.command(FIND)
    find = a.children("NotepadLiteFind")[0]
    box = a.children("Edit", find)[0]
    set_text(box, "beta")
    a.key(VK_RETURN, box)
    check("find selects the first match", selection(a) == (6, 10), selection(a))
    a.command(FIND_NEXT)
    check("find next", selection(a) == (17, 21), selection(a))
    a.shot(os.path.join(shots, "found.png"))
    a.command(REPLACE)
    boxes = a.children("Edit", find)
    set_text(boxes[1], "B")
    r = ctypes.wintypes.RECT()
    u.GetClientRect(find, ctypes.byref(r))
    a.click(r.right - 53, 65, find)
    check("replace all is case-insensitive by default", text(a) == "alpha B\ngamma B\ndelta B\n", repr(text(a)))
    a.command(UNDO)
    check("one undo reverts replace all", text(a) == "alpha beta\ngamma beta\ndelta BETA\n", repr(text(a)))
    a.key(VK_ESCAPE, box)

    a.command(GO_TO)
    d = dialog(a)
    inp = a.children("Edit", d)[0]
    set_text(inp, "3")
    a.key(VK_RETURN, inp)
    check("go to line", selection(a)[0] == 22, selection(a))

    # The dialog pre-fills the caret's line, which exercises the line index.
    for offset, line in ((0, "1"), (10, "1"), (11, "2"), (22, "3"), (33, "4")):
        u.SendMessageW(a.editor(), 0x00B1, offset, offset)
        a.command(GO_TO)
        inp = a.children("Edit", dialog(a))[0]
        b = ctypes.create_unicode_buffer(16)
        u.SendMessageW(inp, 0x000D, 16, ctypes.addressof(b))
        check(f"line number at offset {offset}", b.value == line, b.value)
        a.key(VK_ESCAPE, inp)
    u.SendMessageW(a.editor(), 0x00B1, 26, 26)
    a.shot(os.path.join(shots, "column.png"))  # should read Ln 3, Col 5

    a.command(ZOOM_IN)
    a.command(ZOOM_IN)
    a.command(WORD_WRAP)
    a.shot(os.path.join(shots, "zoomed.png"))
    a.command(WORD_WRAP)
    check("still running after zoom and wrap", a.alive())

    # Closing a modified tab asks first; Escape cancels.
    a.command(NEW_TAB)
    a.type("scratch note")
    a.command(CLOSE_TAB)
    check("close asks about unsaved changes", dialog(a) is not None)
    a.shot(os.path.join(shots, "saveprompt.png"))
    a.key(VK_ESCAPE, dialog(a))
    check("cancel keeps the tab", a.title() == "*scratch note - Notepad", a.title())

    # Closing the window keeps unsaved work for next time.
    a.post(0x0010)
    time.sleep(0.8)
    check("window closes without prompting", not a.alive())
finally:
    a.kill()

a = App(profile, fresh=False)
try:
    check("session restores the unsaved tab", a.title() == "*scratch note - Notepad", a.title())
    check("restored text", text(a) == "scratch note", repr(text(a)))
    a.shot(os.path.join(shots, "restored.png"))

    # A second launch hands its file to the running window.
    other = path("forwarded.txt", b"from the second process")
    q = subprocess.Popen([EXE, other], env=dict(os.environ, NOTEPADLITE_DATA=profile))
    try:
        q.wait(5)
    except subprocess.TimeoutExpired:
        q.kill()
    time.sleep(0.5)
    check("second launch opens a tab in the first window", a.title() == "forwarded.txt - Notepad", a.title())

    a.command(CLOSE_TAB)
    check("closing the last tab in the row", a.alive() and a.title() == "*scratch note - Notepad", a.title())
    a.command(CLOSE_TAB)  # the scratch tab prompts
    d = dialog(a)
    check("prompt for the scratch tab", d is not None)
    a.key(VK_ESCAPE, d)
finally:
    a.kill()

# ---- closing tabs in every position -------------------------------------------
a = App(profile, path("one.txt", b"1"))
try:
    for n in ("two", "three", "four"):
        a.post(0x8001, NEW_TAB)
    a.command(CLOSE_TAB)  # last
    a.key(0x31)           # ignored without Ctrl
    check("close blank tab at the end", a.alive())
    a.click(80, 26)       # activate the first tab
    a.command(CLOSE_TAB)  # first
    check("close first tab", a.alive())
    a.command(CLOSE_TAB)
    check("close down to one tab", a.alive())
    a.command(CLOSE_TAB)
    time.sleep(0.5)
    check("closing the only tab exits", not a.alive() and a.p.returncode == 0, a.p.returncode)
finally:
    a.kill()

# ---- Markdown -------------------------------------------------------------------
source = b"# Title\r\n\r\nSome **bold**, *italic*, ~~struck~~ and `code`.\r\n\r\n## Subtitle\r\n- one\r\n- [link](https://example.com)\r\n"
p = path("doc.md", source)
a = App(profile, p)
try:
    a.shot(os.path.join(shots, "markdown_formatted.png"))
    a.command(SAVE)
    check("formatted view saves the source unchanged", read(p) == source, read(p))
    a.command(VIEW_SYNTAX)
    a.shot(os.path.join(shots, "markdown_syntax.png"))
    a.command(NEW_MARKDOWN)
    a.type("word")
    a.command(SELECT_ALL)
    a.command(BOLD)
    check("bold wraps the selection", text(a) == "**word**", repr(text(a)))
    a.command(BOLD)
    check("bold toggles off", text(a) == "word", repr(text(a)))
    a.command(HEADING1)
    check("heading", text(a) == "# word", repr(text(a)))
    a.menu(2)
    a.shot(os.path.join(shots, "view_menu_md.png"))
    a.key(VK_ESCAPE)
finally:
    a.kill()

# ---- .LOG files ------------------------------------------------------------------
p = path("log.txt", b".LOG\r\n")
a = App(profile, p)
try:
    check(".LOG appends a timestamp", len(text(a).strip().split("\n")) >= 2, repr(text(a)))
finally:
    a.kill()

# ---- light theme and settings -----------------------------------------------------
a = App(profile, path("light.txt", b"Light theme"), settings="theme=0\nx=-1500\ny=120\nw=1100\nh=750\n")
try:
    a.shot(os.path.join(shots, "light.png"))
    a.settings(True)
    a.shot(os.path.join(shots, "light_settings.png"))
    a.click(300, 220)  # expand "App theme"
    a.click(300, 420)
    a.shot(os.path.join(shots, "settings_expanded.png"))
    check("settings page survives clicks", a.alive())
finally:
    a.kill()

# ---- RTF-looking text must stay plain text ------------------------------------------
raw = b"{\\rtf1 this is not rich text}"
p = path("rtf.txt", raw)
a = App(profile, p)
try:
    check("RTF markup is shown literally", text(a) == raw.decode(), repr(text(a)))
finally:
    a.kill()

print()
print("screenshots:", shots)
print(f"{len(failures)} failure(s)")
sys.exit(1 if failures else 0)
