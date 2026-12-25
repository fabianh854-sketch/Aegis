# Nachgebautes gh: Releases liegen als Ordner unter C:\gh\<tag>.
import sys, json, pathlib, shutil
S = pathlib.Path(r'C:\gh'); a = sys.argv[1:]
def opt(n): return [a[i+1] for i, x in enumerate(a) if x == n]
if a[:2] == ['auth', 'status']: sys.exit(0)
if a[0] == 'api':
    for d in sorted(S.iterdir()):
        print(json.dumps(dict(tagName=d.name, isDraft=False, isPrerelease=False, assets=[f.name for f in d.iterdir()])))
    sys.exit(0)
assert a[0] == 'release', a
d = S / a[2]
if a[1] == 'view':
    if not d.exists(): sys.exit(1)
    print(json.dumps(dict(assets=[dict(name=f.name) for f in d.iterdir()])))
elif a[1] == 'download':
    for p in opt('-p'): shutil.copy(d / p, pathlib.Path(opt('--dir')[0]) / p)
elif a[1] in ('create', 'upload'):
    files = [x for x in a[3:] if pathlib.Path(x).is_file() and x not in opt('--notes-file')]
    d.mkdir(exist_ok=a[1] == 'upload')
    for f in files: shutil.copy(f, d)
else: sys.exit('unbekannt: ' + repr(a))
