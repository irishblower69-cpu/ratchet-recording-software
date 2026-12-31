"""check_portable.py PATH...: looks inside files, folders and zips for folders or addresses that belong to one PC. Add your own words with --also WORD."""
import getpass, os, re, socket, sys, zipfile
args = sys.argv[1:]; also = []
while '--also' in args: i = args.index('--also'); also.append(args[i + 1]); del args[i:i + 2]
words = [r'[A-Z]:[\\/]+Users[\\/]+(?!runneradmin|Public)[^\\/\s"\'<>|]+', r'192\.168\.\d+\.\d+', r'(?<![\w.-])10\.\d+\.\d+\.\d+(?![\w.])', re.escape(socket.gethostname()), *map(re.escape, also)]
rx = re.compile('|'.join(words), re.I); bad = 0; count = 0
def look(name, b):
    global bad, count; count += 1
    # Both plain text and Windows' two-byte text, at either alignment
    for t in (b.decode('latin1'), b.decode('utf-16le', 'replace'), b[1:].decode('utf-16le', 'replace')):
        for m in sorted({m.group(0) for m in rx.finditer(t)}): bad += 1; print(f'{name}: {m!r}')
for a in args:
    if os.path.isdir(a):
        for r, _, fs in os.walk(a):
            for f in fs: look(os.path.join(r, f), open(os.path.join(r, f), 'rb').read())
    elif a.endswith('.zip'):
        z = zipfile.ZipFile(a)
        for n in z.namelist(): look(a + ' > ' + n, z.read(n))
    else: look(a, open(a, 'rb').read())
print(f'{count} files checked, {bad} finds'); sys.exit(bad > 0)
