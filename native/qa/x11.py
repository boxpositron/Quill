"""Drive and capture a real X11 window for QA (Xvfb in CI, any X server here).

    python x11.py windows                 list top-level windows and their names
    python x11.py shot OUT.png            capture the whole screen as a PNG
    python x11.py click X Y               left click at screen point X,Y
    python x11.py type TEXT               type ASCII text through XTest
    python x11.py key NAME [ctrl]         press one key (Return, BackSpace, b, ...)
    python x11.py focus NAME              give the window named NAME the keyboard (no WM in Xvfb)
    python x11.py geometry NAME           print the window's X Y WIDTH HEIGHT on the screen
    python x11.py place NAME X Y W H      move and resize the window, as a window manager would
    python x11.py close NAME              ask the window to close (WM_DELETE_WINDOW)

Needs python-xlib (pure Python). Reads DISPLAY from the environment.
"""

import struct
import sys
import time
import zlib

from Xlib import X, XK, display, protocol
from Xlib.ext import xtest


def png(width, height, rows):
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    raw = b"".join(b"\x00" + r for r in rows)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 6))
        + chunk(b"IEND", b"")
    )


def shot(d, out):
    root = d.screen().root
    g = root.get_geometry()
    image = root.get_image(0, 0, g.width, g.height, X.ZPixmap, 0xFFFFFFFF)
    data = image.data
    stride = len(data) // g.height
    rows = []
    for y in range(g.height):
        line = data[y * stride : y * stride + g.width * 4]
        rows.append(bytes(b for px in range(g.width) for b in (line[px * 4 + 2], line[px * 4 + 1], line[px * 4])))
    with open(out, "wb") as f:
        f.write(png(g.width, g.height, rows))


def windows(d):
    def walk(w, depth):
        name = w.get_wm_name()
        if name:
            g = w.get_geometry()
            print(f"{'  ' * depth}{name!r} {g.width}x{g.height}")
        for c in w.query_tree().children:
            walk(c, depth + 1)

    walk(d.screen().root, 0)


def find(w, name):
    if w.get_wm_name() == name:
        return w
    for c in w.query_tree().children:
        hit = find(c, name)
        if hit:
            return hit
    return None


def press(d, keysym, ctrl=False):
    code = d.keysym_to_keycode(keysym)
    shift = keysym in range(0x41, 0x5B) or chr(keysym) in '~!@#$%^&*()_+{}|:"<>?' if keysym < 0x100 else False
    mods = ([d.keysym_to_keycode(XK.XK_Control_L)] if ctrl else []) + ([d.keysym_to_keycode(XK.XK_Shift_L)] if shift else [])
    for m in mods:
        xtest.fake_input(d, X.KeyPress, m)
    xtest.fake_input(d, X.KeyPress, code)
    xtest.fake_input(d, X.KeyRelease, code)
    for m in reversed(mods):
        xtest.fake_input(d, X.KeyRelease, m)
    d.sync()
    time.sleep(0.03)


def main():
    d = display.Display()
    cmd, args = sys.argv[1], sys.argv[2:]
    if cmd == "windows":
        windows(d)
    elif cmd == "shot":
        shot(d, args[0])
    elif cmd == "click":
        x, y = int(args[0]), int(args[1])
        xtest.fake_input(d, X.MotionNotify, x=x, y=y)
        xtest.fake_input(d, X.ButtonPress, 1)
        xtest.fake_input(d, X.ButtonRelease, 1)
        d.sync()
    elif cmd == "type":
        # A printable ASCII character's keysym is its code point, punctuation included.
        for ch in " ".join(args):
            press(d, ord(ch))
    elif cmd == "focus":
        w = find(d.screen().root, args[0])
        if not w:
            sys.exit(f"no window named {args[0]!r}")
        w.set_input_focus(X.RevertToParent, X.CurrentTime)
        d.sync()
    elif cmd in ("geometry", "place", "close"):
        w = find(d.screen().root, args[0])
        if not w:
            sys.exit(f"no window named {args[0]!r}")
        if cmd == "geometry":
            at = w.translate_coords(d.screen().root, 0, 0)
            g = w.get_geometry()
            print(-at.x, -at.y, g.width, g.height)
        elif cmd == "place":
            x, y, width, height = (int(v) for v in args[1:5])
            w.configure(x=x, y=y, width=width, height=height)
            d.sync()
        else:
            protocols = d.intern_atom("WM_PROTOCOLS")
            delete = d.intern_atom("WM_DELETE_WINDOW")
            event = protocol.event.ClientMessage(window=w, client_type=protocols, data=(32, [delete, X.CurrentTime, 0, 0, 0]))
            w.send_event(event)
            d.sync()
    elif cmd == "key":
        press(d, XK.string_to_keysym(args[0]), ctrl="ctrl" in args[1:])
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
