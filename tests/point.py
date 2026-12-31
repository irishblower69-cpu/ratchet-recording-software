"""Clicks the toy window in the app's window picker, by messages to the picker only."""
import ctypes, time
from ctypes import wintypes as w
u = ctypes.windll.user32; u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4)); u.FindWindowW.restype = w.HWND; u.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]; u.SetWindowPos.argtypes = [w.HWND, w.HWND] + [ctypes.c_int] * 4 + [w.UINT]
for _ in range(100):
    h = u.FindWindowW('RatchetPoint', None)
    if h: break
    time.sleep(.1)
t = u.FindWindowW(None, 'Ratchet test: toy #1'); u.SetWindowPos(t, w.HWND(-1), 0, 0, 0, 0, 0x13); time.sleep(.3)
r = w.RECT(); u.GetWindowRect(t, ctypes.byref(r)); x, y = r.left + 200, r.top + 200
for m in (0x200, 0x201): u.PostMessageW(h, m, 0, y << 16 | x); time.sleep(.15)
print('clicked', x, y)
