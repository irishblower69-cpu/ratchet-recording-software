"""look.py OUT_DIR FILE...: plays MP4s in hidden Edge, saves two pictures of each, and measures the 440 and 880 Hz tones."""
import base64, http.server, os, re, subprocess, sys, tempfile, threading
edge = next(p for p in (r'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe', r'C:\Program Files\Microsoft\Edge\Application\msedge.exe') if os.path.exists(p))
out = sys.argv[1]; times = os.environ.get("TIMES", ".7,1.4")
for n, f in enumerate(sys.argv[2:]):
    d = base64.b64encode(open(f, 'rb').read()).decode()
    page = f'''<body><pre id=o>waiting</pre><script>const B=Uint8Array.from(atob("{d}"),c=>c.charCodeAt(0));(async()=>{{let r=[];try{{
const v=document.createElement('video');v.muted=true;v.src=URL.createObjectURL(new Blob([B],{{type:'video/mp4'}}));await new Promise((a,b)=>{{v.onloadeddata=a;v.onerror=()=>b(v.error.message)}});
for(const t of [{times}]){{v.currentTime=t;await new Promise(a=>v.onseeked=a);const c=document.createElement('canvas');c.width=640;c.height=360;c.getContext('2d').drawImage(v,0,0,640,360);r.push('IMG'+c.toDataURL('image/png'))}}
const a=await new OfflineAudioContext(2,48000,48000).decodeAudioData(B.buffer.slice(0));const x=a.getChannelData(0),s=24000,N=48000;let e=0;for(let i=s;i<s+N;i++)e+=x[i]*x[i];const p=h=>{{let c=0,q=0;for(let i=0;i<N;i++){{const w=2*Math.PI*h*i/48000;c+=x[s+i]*Math.cos(w);q+=x[s+i]*Math.sin(w)}}return (2*Math.hypot(c,q)/N*1e5).toFixed(1)}};
r.push('TXT length '+v.duration.toFixed(2)+'s, sound level '+(Math.sqrt(e/N)*1e5).toFixed(1)+', 440 Hz '+p(440)+', 880 Hz '+p(880))}}catch(e){{r.push('TXT ERROR '+e)}}await fetch('/',{{method:'POST',body:r.join('\\n')}})}})()</script>'''
    got, done = [], threading.Event()
    class H(http.server.BaseHTTPRequestHandler):
        def do_GET(self): self.send_response(200); self.send_header('Content-Type', 'text/html'); self.end_headers(); self.wfile.write(page.encode())
        def do_POST(self): got.append(self.rfile.read(int(self.headers['Content-Length'])).decode()); self.send_response(200); self.end_headers(); done.set()
        def log_message(self, *a): pass
    srv = http.server.ThreadingHTTPServer(('127.0.0.1', 0), H); threading.Thread(target=srv.serve_forever, daemon=True).start()
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as t:
        e = subprocess.Popen([edge, '--headless=new', '--no-first-run', '--user-data-dir=' + t + '/u', f'http://127.0.0.1:{srv.server_port}/'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        done.wait(20); e.terminate(); e.wait(5)
    srv.shutdown(); h = got[0] if got else ''
    for i, m in enumerate(re.findall(r'IMGdata:image/png;base64,([A-Za-z0-9+/=]+)', h)): open(f'{out}/look{n}-{i}.png', 'wb').write(base64.b64decode(m))
    print(os.path.basename(f), re.findall(r'TXT (.*)', h.replace('</pre>', '\n')) or 'no answer')
