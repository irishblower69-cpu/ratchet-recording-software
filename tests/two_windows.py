"""Two windows of one program, then a third from a second copy of it, brought to the front in turn. Gives the front back at the end."""
import ctypes, subprocess, sys, tkinter
u = ctypes.windll.user32; u.GetForegroundWindow.restype = ctypes.c_void_p; u.SetForegroundWindow.argtypes = [ctypes.c_void_p]; u.GetParent.restype = ctypes.c_void_p; u.GetParent.argtypes = [ctypes.c_void_p]
def front(h): u.keybd_event(0x12, 0, 0, 0); u.SetForegroundWindow(h); u.keybd_event(0x12, 0, 2, 0)
second = sys.argv[1:] == ['second']; was = u.GetForegroundWindow(); t = tkinter.Tk(); t.withdraw()
def make(name, color, x):
    w = tkinter.Toplevel(t); w.title(name); w.geometry(f'640x360+{x}+250'); c = tkinter.Canvas(w, bg=color, highlightthickness=0); c.pack(fill='both', expand=1); c.create_text(320, 150, text=name, font=('Segoe UI', 40), fill='white'); b = c.create_rectangle(0, 250, 80, 330, fill='white'); n = [0]
    def go(): n[0] += 6; c.moveto(b, n[0] % 560, 250); w.after(16, go)
    go(); w.update(); return w
def show(w): w.lift(); front(u.GetParent(w.winfo_id()))
if second: w = make('Second copy', '#207030', 300); w.lower(); t.after(8200, lambda: show(w)); t.after(14500, t.destroy)
else:
    a, b = make('Window one', '#c05010', 60), make('Window two', '#1040a0', int(sys.argv[1]) if len(sys.argv) > 1 else 560); p = subprocess.Popen([sys.executable, __file__, 'second'])
    for ms, w in ((1200, a), (4700, b), (11700, a)): t.after(ms, lambda w=w: show(w))
    t.after(15500, lambda: (front(was), t.destroy()))
t.mainloop()
