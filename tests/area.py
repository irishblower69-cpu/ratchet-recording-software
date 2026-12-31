"""Drags an area in the picker and moves the area frame, by messages to the app's own windows (the real mouse is not touched)."""
import ctypes, time
from ctypes import wintypes as w
u = ctypes.windll.user32; u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4)); u.FindWindowW.restype = w.HWND; u.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]; u.SetWindowPos.argtypes = [w.HWND, w.HWND] + [ctypes.c_int] * 4 + [w.UINT]
def find(c):
    for _ in range(100):
        h = u.FindWindowW(c, None)
        if h: return h
        time.sleep(.1)
    raise SystemExit(c + ' never appeared')
h = find('RatchetPick'); time.sleep(.2); p = lambda m, x, y: (u.PostMessageW(h, m, 0, y << 16 | x), time.sleep(.05))
p(0x201, 300, 200); [p(0x200, 300 + i * 80, 200 + i * 45) for i in range(1, 11)]; p(0x202, 1100, 650); print('picked 300,200 to 1100,650')
f = find('RatchetFrame'); time.sleep(1); r = w.RECT(); u.GetWindowRect(f, ctypes.byref(r)); print('frame', r.left, r.top, r.right - r.left, r.bottom - r.top)
u.SetWindowPos(f, None, r.left + 100, r.top + 60, 0, 0, 0x15); print('moved by 100,60')
