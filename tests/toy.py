"""A moving test window, behind the others. `toy.py tone FILE SECS` also plays a quiet tone; `toy.py wav FILE` only writes one."""
import io, math, struct, sys, tkinter, wave, winsound, random
def tone(hz):
    f = io.BytesIO(); w = wave.open(f, 'wb'); w.setparams((1, 2, 48000, 0, 'NONE', '')); w.writeframes(b''.join(struct.pack('<h', int(260 * (math.sin(i * hz / 7639.4) + random.random() - .5))) for i in range(48000))); w.close(); return f.getvalue()
if sys.argv[1] == 'wav': open(sys.argv[2], 'wb').write(tone(880)); sys.exit()
if sys.argv[1] == 'tone': open(sys.argv[2], 'wb').write(tone(440)); winsound.PlaySound(sys.argv[2], winsound.SND_FILENAME | winsound.SND_ASYNC | winsound.SND_LOOP)
t = tkinter.Tk(); t.title('Ratchet test: toy #1'); t.geometry('640x360+300+300'); t.lower(); t.focusmodel('passive'); c = tkinter.Canvas(t, bg='#ff9622'); c.pack(fill='both', expand=1); b = [c.create_rectangle(0, 0, 90, 90, fill=x) for x in ('white', 'blue', 'green', 'black')]; n = 0
def go():
    global n; n += 5
    for i, k in enumerate(b): c.moveto(k, (n * (i + 1)) % 600, 20 + 70 * i)
    t.after(16, go)
go(); t.after(int(float(sys.argv[3]) * 1000), t.destroy); t.mainloop()
