import time, win32con, win32file, win32gui, win32process
from drv import *
A="Aegis"; EXE=r"C:\out\neu\aegis.exe"; LOCK=LOCAL/"Aegis"/"running.lock"
def lock_text():
    # Die Datei ist mit DELETE_ON_CLOSE offen: Lesen geht nur, wenn man auch das Löschen teilt (Rust tut das, Pythons open nicht).
    f=win32file.CreateFile(str(LOCK),win32con.GENERIC_READ,7,None,win32con.OPEN_EXISTING,0,None)
    try: return win32file.ReadFile(f,99)[1].decode()
    finally: f.Close()
def fg():
    h=win32gui.GetForegroundWindow(); return win32process.GetWindowThreadProcessId(h)[1], win32gui.GetWindowText(h)
def top_first(a,b):
    o=[]; win32gui.EnumWindows(lambda w,_: o.append(w), None); return o.index(a)<o.index(b)
def main_windows():
    r=[]; win32gui.EnumWindows(lambda h,_: r.append(h) if win32gui.IsWindowVisible(h) and win32gui.GetWindowText(h)==A else None, None); return r
def run_dialog():
    # Wie ein Mensch über Win+R: Der Start kommt dann vom Explorer und mit echter Eingabe.
    keyboard.send_keys("{VK_LWIN down}r{VK_LWIN up}"); time.sleep(1.5); keyboard.send_keys(EXE+"{ENTER}"); time.sleep(3)
def cover():
    clear_front(); p=subprocess.Popen(["notepad.exe"]); time.sleep(3)
    h=[]; win32gui.EnumWindows(lambda w,_: h.append(w) if win32gui.IsWindowVisible(w) and "otepad" in win32gui.GetWindowText(w) else None, None)
    win32gui.MoveWindow(h[0],0,0,1000,740,True); r=win32gui.GetWindowRect(h[0]); press((r[0]+r[2])//2,(r[1]+r[3])//2); return h[0]
def one(name):
    ok(name+": ein Prozess, ein Fenster", len(procs("aegis.exe"))==1 and len(main_windows())==1, (len(procs("aegis.exe")),len(main_windows())))

for _ in range(3): subprocess.Popen([EXE])
win(A,40); time.sleep(12); one("drei Starts gleichzeitig")
pid=procs("aegis.exe")[0].pid; ok("Sperre nennt den Prozess", lock_text()==f"app {pid}", lock_text()); shot("start")
h=main_windows()[0]
win32gui.ShowWindow(h,6); time.sleep(1); run_dialog(); ok("aus der Taskleiste nach vorn", win32gui.GetForegroundWindow()==h and not win32gui.IsIconic(h), fg()); one("nach dem zweiten Start")
n=cover(); print("davor vorn:", fg()); ok("Editor verdeckt Aegis", fg()[0]!=pid); run_dialog(); ok("verdecktes Fenster kommt nach vorn", win32gui.GetForegroundWindow()==h and top_first(h,n), fg()); shot("verdeckt")
win32gui.SetWindowPos(n,0,0,0,0,0,3)
print("INFO os.startfile ohne echte Eingabe:"); os.startfile(EXE); time.sleep(3); print("  vorn:", fg()); one("Start über startfile")
win32gui.PostMessage(n,win32con.WM_CLOSE,0,0)
win32gui.PostMessage(h,win32con.WM_CLOSE,0,0); subprocess.Popen([EXE]); time.sleep(8); one("sofort nach dem Schließen neu gestartet")
procs("aegis.exe")[0].kill(); time.sleep(1); ok("nach hartem Ende keine Sperrdatei", not LOCK.exists()); subprocess.Popen([EXE]); time.sleep(6); one("nach hartem Ende")
procs("aegis.exe")[0].kill(); time.sleep(1); LOCK.write_text("app 1234"); subprocess.Popen([EXE]); time.sleep(6); one("liegen gebliebene Datei")
procs("aegis.exe")[0].kill(); time.sleep(1)
f=win32file.CreateFile(str(LOCK),win32con.GENERIC_WRITE,win32con.FILE_SHARE_READ,None,win32con.CREATE_ALWAYS,0x04000000,None); win32file.WriteFile(f,b"update 4")
p=subprocess.Popen([EXE]); time.sleep(4); t=[(c,x) for c,x,_ in els(A) if x]; ok("Hinweis während des Updates", any("aktualisiert" in x for _,x in t), t); shot("hinweis-update")
keyboard.send_keys("{ENTER}"); ok("Hinweis geschlossen, nichts gestartet", wait(lambda: p.poll()==0,5)); f.Close()
subprocess.Popen([EXE]); time.sleep(6); one("nach dem Update"); procs("aegis.exe")[0].kill()
finish()
