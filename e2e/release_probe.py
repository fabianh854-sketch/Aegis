# Spielt beide Notfaelle mit Wegwerfschluesseln und den echten Skripten und Programmen durch.
import os, re, sys, json, time, base64, shutil, hashlib, pathlib, subprocess, threading, ssl, datetime
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from winpty import PtyProcess
P = pathlib.Path; ROOT = P.cwd(); SRC = ROOT/'src'; ALT = ROOT/'alt'; PART = sys.argv[1]; GH = P(r'C:\gh'); SIG = P(os.environ['USERPROFILE'])/'.aegis-signing'
WORDS = 'Flumbatz grönkel  Haus tavirex mondkuchen züxxy'; ANSI = re.compile(r'\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)')
n = [0, 0]
def ok(name, cond, extra=''):
    n[0 if cond else 1] += 1; print(('OK    ' if cond else 'FEHLT ')+name, extra if not cond else '', flush=True)
def sh(*c, cwd=SRC): subprocess.run(c, cwd=cwd, check=True)
def ps(script, args, answers, timeout=1500, root=None): return run(script, ['pwsh', '-NoProfile', '-File', str((root or SRC)/'scripts'/script), *args], answers, timeout)
def run(script, cmd, answers, timeout):
    print('\n>>>', script, *cmd[4:], flush=True); t0 = time.time()
    p = PtyProcess.spawn(cmd, cwd=str(SRC), dimensions=(50, 400))
    buf = ['']
    def rd():
        while True:
            try: buf[0] += p.read(65536)
            except EOFError: return
    th = threading.Thread(target=rd, daemon=True); th.start(); pos = 0
    text = lambda: ANSI.sub('', buf[0])
    for pat, ans in answers:
        while True:
            m = re.search(pat, text()[pos:])
            if m: pos += m.end(); break
            if not p.isalive() or time.time()-t0 > timeout:
                print(text()[-3000:]); p.close(force=True); ok(f'{script}: Frage „{pat}“ kommt', False); return 99, text()
            time.sleep(.2)
        time.sleep(.5); p.write(ans+'\r\n') if ans is not None else None
    while p.isalive() and time.time()-t0 < timeout: time.sleep(.3)
    th.join(5); out = text(); print('\n'.join(l.rstrip() for l in out.splitlines() if l.strip() and not re.search(r'Compiling|\.\.\. ok', l))[-6000:], f'\n<<< {p.exitstatus} nach {time.time()-t0:.0f}s', flush=True)
    return p.exitstatus, out
RW = lambda o: re.findall(r'RW[A-Za-z0-9+/]{54}', o)
kid = lambda k: base64.b64decode(k)[2:10][::-1].hex().upper()
def version(v):
    c = SRC/'Cargo.toml'; c.write_text(re.sub(r'(?m)^version = ".*"', f'version = "{v}"', c.read_text(), count=1)); sh('cargo', 'check', '-q', '-p', 'aegis-sign')
def tag(v):
    sh('git', 'add', '-A'); sh('git', 'commit', '-qm', v); sh('git', 'tag', 'v'+v); sh('git', 'push', '-q', 'C:/bare', 'v'+v)
PW = 'Password: |Passwor[dt][^\n]*: '
def release(v, pw, sec, change=False, delete=False, pw2=None):
    q = [('eingeben', 'geprüft'), (r'signiert\. \(j/n\)', 'j'), (PW, pw), ('== Installer signieren ==', None), (PW, pw2 or pw)]
    if not pw2: q.append((r'veröffentlichen\? \(j/n\)', 'j'))
    if delete: q.append((r'endgültig löschen\? \(j/n\)', 'j'))
    return ps('release.ps1', ['-Version', v]+(['-Security'] if sec else []), q)

# Prueft wie ein Nutzer nach README: das echte minisign, Schluessel aus dem README.
def readme_key(): return RW((SRC/'README.md').read_text(encoding='utf-8'))[0]
def mini(f, key): 
    r = subprocess.run(['minisign', '-Vm', str(f), '-P', key], capture_output=True, text=True); o = (r.stdout+r.stderr).strip(); print('   minisign:', r.returncode, o.replace('\n', ' | ')); return r.returncode, o
def setup_of(v): return GH/('v'+v)/f'aegis-v{v}-setup.exe'
def signed(v, key=None):
    c, o = mini(setup_of(v), key or readme_key()); return c == 0 and 'Signature and comment signature verified' in o and f'aegis-setup file=aegis-v{v}-setup.exe' in o
def fake():
    T = P(r'C:\fake'); shutil.rmtree(T, ignore_errors=True); T.mkdir(); a = setup_of('0.3.6'); f = T/'aegis-v0.3.6-setup.exe'
    b = bytearray(a.read_bytes()); b[len(b)//2] ^= 1; f.write_bytes(b); shutil.copy(str(a)+'.minisig', T)
    ok('ein verändertes Byte im Installer fällt auf', mini(f, readme_key())[0] != 0)
    n9 = T/'aegis-v0.4.5-setup.exe'; shutil.copy(a, n9); shutil.copy(str(a)+'.minisig', str(n9)+'.minisig')
    c, o = mini(n9, readme_key()); ok('umbenannter alter Installer verrät seine Version', c == 0 and 'file=aegis-v0.3.6-setup.exe' in o and '0.4.5' not in o.split('omment:')[-1])
    m = T/'aegis-manifest.json'; shutil.copy(a, m); shutil.copy(str(a)+'.minisig', str(m)+'.minisig')
    ok('ohne Signatur schlägt die Prüfung fehl', mini(shutil.copy(a, T/'ohne.exe'), readme_key())[0] != 0)

# ---------- Nachgebautes GitHub fuer den echten Updater
class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        host = self.headers['Host'].split(':')[0]; pre = '/fabianh854-sketch/Aegis/releases/download/'; data = None
        if host == 'api.github.com':
            data = json.dumps([dict(tag_name=d.name, draft=False, prerelease=False, assets=[dict(name=f.name, browser_download_url='https://github.com'+pre+d.name+'/'+f.name) for f in d.iterdir()]) for d in GH.iterdir()]).encode()
        elif self.path == '/ca.crl': data = P(r'C:\tls\ca.crl').read_bytes()
        elif self.path.startswith(pre) and (GH/self.path[len(pre):]).is_file(): data = (GH/self.path[len(pre):]).read_bytes()
        self.send_response(200 if data is not None else 404); self.send_header('Content-Length', str(len(data or b''))); self.end_headers(); self.wfile.write(data or b'')
def tls():
    from cryptography import x509; from cryptography.x509.oid import NameOID; from cryptography.hazmat.primitives import hashes, serialization as s; from cryptography.hazmat.primitives.asymmetric import rsa
    T = P(r'C:\tls'); T.mkdir(); now = datetime.datetime.now(datetime.timezone.utc); D = datetime.timedelta(days=1); nm = lambda c: x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, c)])
    ck, lk = (rsa.generate_private_key(65537, 2048) for _ in '12')
    base = lambda sub, key: x509.CertificateBuilder().subject_name(nm(sub)).issuer_name(nm('Probe CA')).public_key(key.public_key()).serial_number(x509.random_serial_number()).not_valid_before(now-D).not_valid_after(now+D)
    ca = base('Probe CA', ck).add_extension(x509.BasicConstraints(True, None), True).sign(ck, hashes.SHA256())
    leaf = base('github.com', lk).add_extension(x509.SubjectAlternativeName([x509.DNSName('github.com'), x509.DNSName('api.github.com')]), False).add_extension(x509.CRLDistributionPoints([x509.DistributionPoint([x509.UniformResourceIdentifier('http://127.0.0.1:8081/ca.crl')], None, None, None)]), False).sign(ck, hashes.SHA256())
    crl = x509.CertificateRevocationListBuilder().issuer_name(nm('Probe CA')).last_update(now-D).next_update(now+D).sign(ck, hashes.SHA256())
    (T/'ca.crl').write_bytes(crl.public_bytes(s.Encoding.DER)); (T/'ca.cer').write_bytes(ca.public_bytes(s.Encoding.DER))
    (T/'l.pem').write_bytes(leaf.public_bytes(s.Encoding.PEM)+lk.private_bytes(s.Encoding.PEM, s.PrivateFormat.PKCS8, s.NoEncryption()))
    subprocess.run(['certutil', '-addstore', 'Root', str(T/'ca.cer')], check=True, stdout=subprocess.DEVNULL)
    a = ThreadingHTTPServer(('127.0.0.1', 443), H); c = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); c.load_cert_chain(T/'l.pem'); a.socket = c.wrap_socket(a.socket, server_side=True)
    for x in (a, ThreadingHTTPServer(('127.0.0.1', 8081), H)): threading.Thread(target=x.serve_forever, daemon=True).start()
HOSTS = P(r'C:\Windows\System32\drivers\etc\hosts'); HOLD = HOSTS.read_bytes(); STATUS = P(os.environ['APPDATA'])/'Aegis'/'update.json'
def updater(inst, *args):
    STATUS.unlink(missing_ok=True); HOSTS.write_bytes(HOLD+b'\r\n127.0.0.1 github.com\r\n127.0.0.1 api.github.com\r\n'); subprocess.run(['ipconfig', '/flushdns'], stdout=subprocess.DEVNULL)
    try: subprocess.run([str(P(inst)/'aegis-updater.exe'), *args], timeout=200)
    finally: HOSTS.write_bytes(HOLD); subprocess.run(['ipconfig', '/flushdns'], stdout=subprocess.DEVNULL); subprocess.run(['taskkill', '/f', '/im', 'aegis.exe'], capture_output=True)
    r = json.loads(STATUS.read_text()) if STATUS.exists() else {}; print('   Status:', r); return r
def inst(v):
    d = P(r'C:\inst')/v; shutil.rmtree(d, ignore_errors=True); d.mkdir(parents=True)
    for f in ('aegis.exe', 'aegis-updater.exe'): shutil.copy(GH/('v'+v)/f, d)
    return d
def offers(v, want):
    r = updater(inst(v), '--check'); return r.get('status') == 'available' and r.get('version') == want
def installs(v, want):
    d = inst(v); updater(d, '--download'); updater(d, '--install', '--wait-pid', '4294967292')  # ab v0.4.7 lädt --install selbst nichts Großes
    return all((d/f).read_bytes() == (GH/('v'+want)/f).read_bytes() for f in ('aegis.exe', 'aegis-updater.exe')) and updater(d, '--check').get('status') == 'none'

# ---------- Aufbau
for d in (GH, P(r'C:\bin'), P(r'C:\stick')): d.mkdir()
(P(r'C:\bin')/'gh.rs').write_text(r'fn main(){let s=std::process::Command::new(r"%s").arg(r"%s").args(std::env::args().skip(1)).status().unwrap();std::process::exit(s.code().unwrap_or(1))}' % (sys.executable, ROOT/'e'/'e2e'/'notfall'/'gh.py'))
sh('rustc', 'gh.rs', '-o', 'gh.exe', cwd=r'C:\bin'); os.environ['PATH'] = r'C:\bin;'+os.environ['PATH']
sh('subst', 'S:', r'C:\stick'); sh('git', 'init', '-q', '--bare', 'C:/bare')
for k, v in (('user.name', 'probe'), ('user.email', 'probe@example.invalid')): sh('git', 'config', k, v)
sh('git', 'config', '--global', 'url.C:/bare.insteadOf', 'https://github.com/fabianh854-sketch/Aegis.git'); sh('git', 'switch', '-qc', 'probe')
# Keine echten Tags: release.ps1 soll nur die nachgebauten Releases sehen.
for t in subprocess.run(['git', 'tag'], cwd=SRC, capture_output=True, text=True).stdout.split(): sh('git', 'tag', '-d', t)
tls()


print('\n===== Schlüssel mit dem alten Werkzeug erzeugen (Stand v0.4.2)')
LOCK=lambda root: re.search(r'name = "minisign"\nversion = "([^"]+)"', (root/'Cargo.lock').read_text(encoding='utf-8')).group(1)
ok('altes Werkzeug nutzt minisign 0.10, neues 0.11', LOCK(ALT).startswith('0.10.') and LOCK(SRC).startswith('0.11.'), (LOCK(ALT), LOCK(SRC)))
REC = None
if PART == 'notfall':
    s, o = ps('recovery-key.ps1', ['-Drive', 'S:'], [('unsichtbar[^\n]*: ', WORDS), ('wiederholen: ', WORDS.lower())], root=ALT); REC = RW(o)[0]; ok('Notfallschlüssel mit altem Werkzeug auf dem Stick erzeugt', s == 0 and P(r'S:\aegis-notfall\notfall.key').exists())
s, o = ps('new-signing-key.ps1', [], [('Signierschlüssel: ', 'hauptpasswort-0'), ('wiederholen: ', 'hauptpasswort-0')], root=ALT); K0 = RW(o)[0]; ok('Hauptschlüssel mit altem Werkzeug erzeugt', s == 0)
def eintragen(root):
    global OLD
    k = root/'crates/aegis-update/src/keys.rs'; t = k.read_text(encoding='utf-8'); OLD = RW(t[t.index('TRUSTED_KEYS'):])[0]; t = t.replace(OLD, K0).replace(kid(OLD), kid(K0))
    if REC: r = RW(t[t.index('RECOVERY_KEYS'):])[0]; t = t.replace(r, REC).replace(kid(r), kid(REC))
    k.write_text(t, encoding='utf-8', newline='\n')
kf = SRC/'crates/aegis-update/src/keys.rs'; eintragen(ALT); eintragen(SRC)
# Ein altes installiertes Aegis: Updater v0.4.2 mit minisign-verify 0.3.0, der nur dem Wegwerfschlüssel vertraut.
subprocess.run(['cargo', 'build', '-q', '--release', '--locked', '-p', 'aegis-updater'], cwd=ALT, check=True); UALT = P(r'C:\ualt'); UALT.mkdir(); shutil.copy(ALT/'target/release/aegis-updater.exe', UALT); (UALT/'aegis.exe').write_bytes(b'alt')
def altes_aegis(want):
    r = updater(UALT, '--check'); return r.get('status') == 'available' and r.get('version') == want
print('\n===== release.ps1 wie bei Fabian, mit Wegwerfschlüssel')
rd = SRC/'README.md'; rd.write_text(rd.read_text(encoding='utf-8').replace(OLD, K0).replace(kid(OLD), kid(K0)), encoding='utf-8', newline='\n')
# Vorgänger v0.4.5: erst gar keiner, dann ohne Manifest, dann nur ohne Signatur, zuletzt vollständig.
version('0.4.5'); tag('0.4.5'); sh('cargo', 'build', '-q', '-p', 'aegis-sign')
SEED = P(r'C:\seed'); SEED.mkdir(); [(SEED/f).write_bytes(b'Platzhalter '+f.encode()) for f in ('aegis.exe', 'aegis-updater.exe')]
for _ in range(2):  # zweimal: das zweite Signieren ersetzt ein vorhandenes Paar
    s, o = run('aegis-sign manifest', [str(SRC/'target/debug/aegis-sign.exe'), 'manifest', '--version', '0.4.5', '--key', str(SIG/'aegis.key'), '--app', str(SEED/'aegis.exe'), '--updater', str(SEED/'aegis-updater.exe'), '--out', str(SEED)], [(PW, 'hauptpasswort-0')], 120)
    ok('aegis-sign schreibt genau Manifest und Signatur', s == 0 and sorted(f.name for f in SEED.iterdir()) == ['aegis-manifest.json', 'aegis-manifest.json.minisig', 'aegis-updater.exe', 'aegis.exe'], [f.name for f in SEED.iterdir()])
ok('Signatur gehört zum Manifest', mini(SEED/'aegis-manifest.json', readme_key())[0] == 0)
version('0.4.6'); tag('0.4.6')
def bricht_ab(name, text): s, o = ps('release.ps1', ['-Version', '0.4.6'], [], 300); ok(name, s not in (0, 99) and text in re.sub(r'\s+', ' ', o) and not (GH/'v0.4.6').exists())
bricht_ab('ohne Vorgänger bricht release.ps1 ab', 'kein vorheriges Release')
V0 = GH/'v0.4.5'; V0.mkdir(); [shutil.copy(SEED/f, V0) for f in ('aegis.exe', 'aegis-updater.exe')]
bricht_ab('Vorgänger ohne Manifest: Abbruch', 'aegis-manifest.json, aegis-manifest.json.minisig')
shutil.copy(SEED/'aegis-manifest.json', V0); bricht_ab('Vorgänger ohne Signatur: Abbruch', 'fehlt: aegis-manifest.json.minisig')
shutil.copy(SEED/'aegis-manifest.json.minisig', V0)
s, o = release('0.4.6', 'hauptpasswort-0', False); ok('release.ps1 läuft durch', s == 0 and (GH/'v0.4.6').exists())
for x in ('aegis-app', 'aegis-updater', 'aegis-setup'): ok(f'release.ps1 hat {x}.exe geprüft', f'{x}.exe: Schutzfunktionen an' in o)
print('   Dateien:', sorted(f.name for f in (GH/'v0.4.6').iterdir()))
import zipfile
Z = zipfile.ZipFile(next((GH/'v0.4.6').glob('*.zip'))); L = {re.split(r'[\\/]', x)[-1]: Z.read(x) for x in Z.namelist()}; print('   Zip:', Z.namelist())
ok('Zip enthält NOTICE mit HVX', 'HVX' in L.get('NOTICE', b'').decode('utf-8'))
W = [f for d in ('crates/aegis-licenses/texts', 'crates/aegis-app/assets/fonts') for f in (SRC/d).glob('*.txt')]; ok('Zip enthält alle Lizenztexte unverändert', len(W) >= 8 and all(L.get(f.name) == f.read_bytes() for f in W), [f.name for f in W if L.get(f.name) != f.read_bytes()])
h = lambda p: hashlib.sha256(P(p).read_bytes()).hexdigest()
ok('Installer ist echt (minisign, Schlüssel aus dem README)', signed('0.4.6')); ok('.sha256 passt', h(setup_of('0.4.6')) in P(str(setup_of('0.4.6'))+'.sha256').read_text())
ok('v0.4.6 meldet „aktuell“', updater(inst('0.4.6'), '--check').get('status') == 'none')
if PART == 'notfall':
    s, o = ps('recovery-key.ps1', ['-Drive', 'S:', '-Check'], [('unsichtbar[^\n]*: ', WORDS.upper())]); ok('neues Werkzeug öffnet den alten Notfallschlüssel', s == 0 and 'bestanden' in o)
    print('\n===== Hauptschlüssel verloren'); shutil.rmtree(SIG); K_OLD = readme_key()
    s, o = ps('change-main-key.ps1', ['-Drive', 'S:'], [('eingeben', 'wechseln'), ('unsichtbar[^\n]*: ', 'falsche geheime wörter eins zwei drei')]); ok('falsche Wörter: nichts geändert', s == 1 and not SIG.exists())
    s, o = ps('change-main-key.ps1', ['-Drive', 'S:'], [('eingeben', 'wechseln'), ('unsichtbar[^\n]*: ', WORDS), ('neuen Hauptschlüssel: ', 'hauptpasswort-1'), ('wiederholen: ', 'hauptpasswort-1')])
    ok('neuer Hauptschlüssel erzeugt und eingetragen', s == 0 and (SIG/'aegis.key').exists() and 'MAIN_KEY_SERIAL: u32 = 1;' in kf.read_text(encoding='utf-8')); ok('neuer Schlüssel ist Ed25519', readme_key() != K_OLD and base64.b64decode(readme_key())[:2] == b'Ed')
    version('0.4.7'); tag('0.4.7'); s, o = release('0.4.7', 'hauptpasswort-1', True); ok('Notfall-Update 0.4.7 veröffentlicht, mit aegis-key.json', s == 0 and (GH/'v0.4.7'/'aegis-key.json.minisig').exists())
    ok('Installer 0.4.7 gilt mit dem neuen Schlüssel', signed('0.4.7')); ok('und nicht mit dem alten', not signed('0.4.7', K_OLD)); ok('v0.4.6 bietet 0.4.7 an', offers('0.4.6', '0.4.7')); ok('v0.4.6 installiert 0.4.7, danach „aktuell“', installs('0.4.6', '0.4.7'))
    ok('altes Aegis v0.4.2 (minisign-verify 0.3.0) nimmt den Wechsel und 0.4.7 an', altes_aegis('0.4.7')); print(f'\nERGEBNIS: {n[0]} bestanden, {n[1]} fehlgeschlagen'); sys.exit(bool(n[1]))
version('0.4.7'); tag('0.4.7')
s, o = release('0.4.7', 'hauptpasswort-0', False); ok('release.ps1 läuft auch für 0.4.7 durch', s == 0 and (GH/'v0.4.7').exists())
ok('Vorgänger ist v0.4.6, min_secure bleibt', 'v0.4.6' in o and json.loads((GH/'v0.4.7'/'aegis-manifest.json').read_text())['min_secure'] == json.loads((GH/'v0.4.6'/'aegis-manifest.json').read_text())['min_secure'])
ok('Installer 0.4.7 ist echt', signed('0.4.7')); ok('v0.4.6 bekommt 0.4.7 angeboten', offers('0.4.6', '0.4.7')); ok('v0.4.6 aktualisiert sich auf 0.4.7', installs('0.4.6', '0.4.7')); ok('v0.4.7 meldet „aktuell“', updater(inst('0.4.7'), '--check').get('status') == 'none')
before = (GH/'v0.4.7'/'aegis-manifest.json').read_bytes()
s, o = ps('refresh-manifest.ps1', [], [('Password: |Passwor[dt][^\n]*: ', 'hauptpasswort-0')]); ok('refresh-manifest.ps1 läuft durch', s == 0 and (GH/'v0.4.7'/'aegis-manifest.json').read_bytes() != before)
ok('altes Aegis v0.4.2 (minisign-verify 0.3.0) nimmt die Signatur von v0.4.7 an', altes_aegis('0.4.7'))
print(f'\nERGEBNIS: {n[0]} bestanden, {n[1]} fehlgeschlagen'); sys.exit(bool(n[1]))
