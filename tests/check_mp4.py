"""Counts the video frames and gaps in MP4/MOV files, straight from their index."""
import struct, sys
def boxes(b, a, z):
    while a + 8 <= z:
        n, t = struct.unpack('>I4s', b[a:a+8]); h = 8
        if n == 1: n = struct.unpack('>Q', b[a+8:a+16])[0]; h = 16
        if n < h: return
        yield t, a + h, min(a + n, z); a += n
def find(b, a, z, path):
    if not path: yield a, z; return
    for t, x, y in boxes(b, a, z):
        if t == path[0]: yield from find(b, x, y, path[1:])
for p in sys.argv[1:]:
    b = open(p, 'rb').read(); r = []
    for a, z in find(b, 0, len(b), [b'moov', b'trak', b'mdia']):
        kind = next(b[x+8:x+12] for x, _ in find(b, a, z, [b'hdlr'])); scale = next(struct.unpack('>I', b[x+(20 if b[x] else 12):][:4])[0] for x, _ in find(b, a, z, [b'mdhd']))
        x = next(find(b, a, z, [b'minf', b'stbl', b'stts']))[0]; n = struct.unpack('>I', b[x+4:x+8])[0]; e = [struct.unpack('>II', b[x+8+8*i:x+16+8*i]) for i in range(n)]
        d = next(find(b, a, z, [b'minf', b'stbl', b'stsd']))[0]; code = b[d+12:d+16].decode(); c = sum(k for k, _ in e); t = sum(k * v for k, v in e) / scale
        if kind == b'vide': w, h = struct.unpack('>HH', b[d+8+32:d+8+36]); r.append(f'{code} {w}x{h}, {c} frames, {t:.2f}s, {c/t if t else 0:.2f} fps, longest gap {max(v for _, v in e)/scale*1000:.1f} ms')
        else:
            z = next(find(b, a, z, [b'minf', b'stbl', b'stsz']))[0]; n = struct.unpack('>I', b[z+8:z+12])[0]; r.append(f'{code} audio {t:.2f}s at {sum(struct.unpack(f">{n}I", b[z+12:z+12+4*n]))*8/1000/t if t else 0:.0f} kbps')
    print(p.replace('\\', '/').split('/')[-1], '|', ' | '.join(r) or 'NO INDEX', f'| {len(b)/1e6:.1f} MB')
