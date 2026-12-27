import base64, ctypes, hashlib, io, os, subprocess, sys, time, winreg
from pathlib import Path
from pywinauto import Desktop, mouse, keyboard
from PIL import ImageGrab
import psutil
sys.stdout.reconfigure(encoding="utf-8", line_buffering=True)
LOCAL = Path(os.environ["LOCALAPPDATA"]); ROAM = Path(os.environ["APPDATA"])
DIR = LOCAL/"Programs"/"Aegis"; DATA = ROAM/"Aegis"
UNKEY = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Aegis"
results = []
def ok(name, cond, info=""):
    results.append((bool(cond), name)); print(("PASS " if cond else "FAIL ") + name + (f"  [{info}]" if info != "" else ""))
    if not cond: shot("fail")
def sha(p): return hashlib.sha256(Path(p).read_bytes()).hexdigest()
def reg():
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNKEY) as k:
            r = {}; i = 0
            while True:
                try: n, v, _ = winreg.EnumValue(k, i); r[n] = v; i += 1
                except OSError: return r
    except FileNotFoundError: return None
n = 0
def shot(name, sofort=False):
    global n; n += 1
    try: sofort or (clear_front(), time.sleep(.3))
    except NameError: pass
    im = ImageGrab.grab().convert("RGB"); w = None
    for t in ("Aegis", "Aegis Setup", "Aegis deinstallieren"):
        h = ctypes.windll.user32.FindWindowW(None, t)
        if h:
            class R(ctypes.Structure): _fields_ = [(x, ctypes.c_long) for x in "ltrb"]
            r = R(); ctypes.windll.user32.GetWindowRect(h, ctypes.byref(r)); w = (r.l, r.t, r.r, r.b)
    if w and w[2] - w[0] > 200: im = im.crop(w)
    b = io.BytesIO(); im.save(b, "JPEG", quality=60)
    s = base64.b64encode(b.getvalue()).decode()
    print(f"@@IMG {n:02d}-{name}")
    for i in range(0, len(s), 3000): print("@@B " + s[i:i+3000])
    print("@@END")
def win(title, t=30):
    end = time.time() + t
    while time.time() < end:
        w = Desktop(backend="uia").windows(title=title, visible_only=False)
        if w: return w[0]
        time.sleep(.3)
    raise RuntimeError(f"Fenster {title!r} fehlt")
def els(title):
    try: return [(e.element_info.control_type, e.element_info.name or "", e) for e in win(title).descendants()]
    except RuntimeError: raise
    except Exception: return []
def texts(title): return [f"{c}:{n}" for c, n, _ in els(title) if n]
def dump(title): print("TREE", title, texts(title))
def find(title, name, t=20, exact=False, ctype=None):
    end = time.time() + t
    while time.time() < end:
        for c, nm, e in els(title):
            if (nm == name if exact else name in nm) and (ctype is None or c == ctype): return e
        time.sleep(.3)
    return None
def has(title, name, t=20): return find(title, name, t) is not None
def press(x, y):
    # Wie ein Mensch: erst hinfahren, dann drücken und loslassen (egui braucht dazwischen ein Bild).
    mouse.move(coords=(x, y)); time.sleep(.25); mouse.press(coords=(x, y)); time.sleep(.12); mouse.release(coords=(x, y)); time.sleep(.5)
def clear_front():
    # Das Konsolenfenster des Runners liegt sonst über Aegis.
    u = ctypes.windll.user32
    for t in ('System Properties', 'Performance Options'):  # Fenster des Runners zur Auslagerungsdatei, lagen schon über Aegis
        d = u.FindWindowW('#32770', t)
        if d: u.PostMessageW(ctypes.c_void_p(d), 0x10, 0, 0); time.sleep(.5)
    CB = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
    def f(h, _):
        c = ctypes.create_unicode_buffer(99); u.GetClassNameW(ctypes.c_void_p(h), c, 99)
        if u.IsWindowVisible(ctypes.c_void_p(h)) and not u.IsIconic(ctypes.c_void_p(h)) and c.value in ("ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS"): u.ShowWindow(ctypes.c_void_p(h), 6)
        return True
    u.EnumWindows(CB(f), None)
clear_front()
def frei(e, t=4):
    """Kopierknöpfe sind ab v0.4.7 nach dem Öffnen 1,5 s gesperrt."""
    def an():
        try: return bool(e.is_enabled())
        except Exception: return True
    ende=time.time()+t
    while not an() and time.time()<ende: time.sleep(.1)
def click_el(e):
    clear_front()
    time.sleep(.3); r = e.rectangle(); press((r.left + r.right)//2, (r.top + r.bottom)//2)
def click(title, name, t=20, exact=False, ctype=None):
    for versuch in range(3):  # Ein Element kann zwischen Finden und Klicken ungültig werden (COMError).
        e = find(title, name, t, exact, ctype)
        try:
            if e is not None: e.rectangle()
            break
        except Exception: time.sleep(.5)
    if e is None: dump(title); shot("missing"); raise RuntimeError(f"{name!r} fehlt in {title!r}")
    if name.endswith(" kopieren"): frei(e)
    click_el(e)
def edits(title): return [e for c, _, e in els(title) if c == "Edit"]
def put(title, i, text, t=15):
    end = time.time() + t
    while len(edits(title)) <= i:
        if time.time() > end: dump(title); shot("noedit"); raise RuntimeError("Feld fehlt")
        time.sleep(.3)
    click_el(edits(title)[i]); keyboard.send_keys("^a"); keyboard.send_keys(text.replace("+","{+}"), with_spaces=True, pause=.01); time.sleep(.3)
def procs(name): return [p for p in psutil.process_iter(["name"]) if (p.info["name"] or "").lower() == name]
def wait(f, t=30):
    end = time.time() + t
    while time.time() < end:
        try:
            if f(): return True
        except Exception: pass
        time.sleep(.3)
    return False
def finish():
    bad = [n for o, n in results if not o]
    print(f"SUMMARY {len(results)-len(bad)}/{len(results)} bestanden"); [print("  FAIL", b) for b in bad]
    sys.exit(1 if bad else 0)
def waehle(pfad):
    """Datei im Dialog von Windows wählen. Er verschluckt manchmal das erste Zeichen, deshalb erst nachsehen, dann öffnen."""
    u=ctypes.windll.user32; u.GetForegroundWindow.restype=ctypes.c_void_p; h=None
    def dialog():
        nonlocal h
        h=u.GetForegroundWindow(); c=ctypes.create_unicode_buffer(99); u.GetClassNameW(ctypes.c_void_p(h),c,99); return c.value=="#32770"
    if not wait(dialog,15): raise RuntimeError("Dateidialog fehlt")
    d=Desktop(backend="uia").window(handle=h); time.sleep(2)
    def feld(): return next(e for e in d.descendants(control_type="Edit") if e.element_info.automation_id=="1148")
    for _ in range(5):
        feld().set_focus(); keyboard.send_keys("^a"+pfad, pause=.02); time.sleep(.5)
        if feld().iface_value.CurrentValue==pfad: break
        print("Dateidialog, noch einmal:",feld().iface_value.CurrentValue)
    keyboard.send_keys("{ENTER}"); weg=wait(lambda: not u.IsWindow(ctypes.c_void_p(h)),10); time.sleep(1.5)
    if not weg: raise RuntimeError("Dateidialog bleibt offen")
