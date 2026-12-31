"""Tiny RTMP server for testing on this PC only (127.0.0.1). Accepts one stream and counts frames."""
import socket, struct, sys, time
out = sys.argv[1]
def amf(*vals):
    b = b''
    for v in vals:
        if v is None: b += b'\5'
        elif isinstance(v, str): b += b'\2' + struct.pack('>H', len(v)) + v.encode()
        elif isinstance(v, dict): b += b'\3' + b''.join(struct.pack('>H', len(k)) + k.encode() + amf(x) for k, x in v.items()) + b'\0\0\t'
        else: b += b'\0' + struct.pack('>d', v)
    return b
s = socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind(('127.0.0.1', 19350)); s.listen(1); s.settimeout(100)
c, _ = s.accept(); c.settimeout(30); f = c.makefile('rb')
def rd(n):
    b = f.read(n)
    if len(b) < n: raise EOFError
    return b
def send(typ, body, sid=0, cs=3):
    h = bytes([cs]) + b'\0\0\0' + len(body).to_bytes(3, 'big') + bytes([typ]) + sid.to_bytes(4, 'little')
    c.sendall(h + b''.join((bytes([0xC0 | cs]) if i else b'') + body[i:i+128] for i in range(0, len(body), 128)))
rd(1); c1 = rd(1536); c.sendall(b'\3' + bytes(1536) + c1); rd(1536)
size, st, vid, aud, first, last, nbytes, names = 128, {}, 0, 0, None, 0, 0, []
try:
    while True:
        b = rd(1)[0]; fmt, cs = b >> 6, b & 63
        if cs == 0: cs = 64 + rd(1)[0]
        m = st.setdefault(cs, dict(ts=0, d=0, len=0, typ=0, sid=0, buf=b''))
        if fmt < 3:
            t = int.from_bytes(rd(3), 'big')
            if fmt < 2: m['len'] = int.from_bytes(rd(3), 'big'); m['typ'] = rd(1)[0]
            if fmt == 0: m['sid'] = int.from_bytes(rd(4), 'little')
            if t == 0xFFFFFF: t = int.from_bytes(rd(4), 'big')
            if fmt == 0: m['ts'] = t
            else: m['ts'] += t; m['d'] = t
        elif not m['buf']: m['ts'] += m['d']
        m['buf'] += rd(min(size, m['len'] - len(m['buf'])))
        if len(m['buf']) < m['len']: continue
        p, m['buf'], typ = m['buf'], b'', m['typ']; nbytes += len(p)
        if typ == 1: size = int.from_bytes(p, 'big')
        elif typ == 9:
            if p[1] == 1: vid += 1; first = m['ts'] if first is None else first; last = m['ts']
        elif typ == 8: aud += 1
        elif typ == 20:
            n = struct.unpack('>H', p[1:3])[0]; name = p[3:3+n].decode(); tid = struct.unpack('>d', p[4+n:12+n])[0]; names.append(name)
            if name == 'connect': send(5, struct.pack('>I', 5000000)); send(6, struct.pack('>IB', 5000000, 2)); send(20, amf('_result', tid, {'fmsVer': 'FMS/3,0,1,123', 'capabilities': 31}, {'level': 'status', 'code': 'NetConnection.Connect.Success', 'description': 'ok', 'objectEncoding': 0}))
            elif name == 'createStream': send(20, amf('_result', tid, None, 1))
            elif name == 'publish': send(20, amf('onStatus', 0, None, {'level': 'status', 'code': 'NetStream.Publish.Start', 'description': 'ok'}), 1)
except (EOFError, OSError) as e: pass
d = (last - (first or 0)) / 1000
open(out, 'w').write(f'commands {names}\nvideo frames {vid} over {d:.2f}s = {vid / d if d else 0:.1f} fps, audio packets {aud}, {nbytes * 8 / 1000 / d if d else 0:.0f} kbps\n')
