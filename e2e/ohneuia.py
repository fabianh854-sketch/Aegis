# Misst ohne jede UI Automation, ob das angezeigte Passwort nach dem Sperren im minimierten Zustand im Speicher bleibt.
# Eigener Prozess ohne pywinauto: Bedient wird nur über Maus und Tasten an festen Stellen. Vorher richtet full.py ohne bzw. ohne043 den Tresor ein.
import base64, ctypes, io, os, sys, time
from ctypes import wintypes as W
from pathlib import Path
import psutil, win32gui
from PIL import ImageGrab
u32=ctypes.windll.user32; VERS="alt" if sys.argv[1].endswith("043") else "neu"; R=[]; NR=0
MASTER="Probe-Tresor-2026!"; PIN="739164"; SECRET="Geheim-Wort-77x"; N={"utf8":SECRET.encode(),"utf16":SECRET.encode("utf-16le")}
def procs(name): return [p for p in psutil.process_iter(["name"]) if (p.info["name"] or "").lower()==name]
def ok(n,c,i=""): R.append((bool(c),n)); print(("PASS " if c else "FAIL ")+n+(f"  [{i}]" if i!="" else ""))
def wait(f,t):
    e=time.time()+t
    while time.time()<e:
        if f(): return True
        time.sleep(.3)
    return False
class MBI(ctypes.Structure): _fields_=[("Base",ctypes.c_void_p),("AllocBase",ctypes.c_void_p),("AllocProt",W.DWORD),("Part",W.WORD),("Size",ctypes.c_size_t),("State",W.DWORD),("Protect",W.DWORD),("Type",W.DWORD)]
def scan(needles):
    k=ctypes.WinDLL("kernel32"); k.OpenProcess.restype=ctypes.c_void_p; k.VirtualQueryEx.restype=ctypes.c_size_t
    h=ctypes.c_void_p(k.OpenProcess(0x410,False,procs("aegis.exe")[0].pid)); a=0; m=MBI(); hits={}; tot=0; lost=0
    while k.VirtualQueryEx(h,ctypes.c_void_p(a),ctypes.byref(m),ctypes.sizeof(m)):
        if m.State==0x1000 and not m.Protect&0x101:
            b=ctypes.create_string_buffer(m.Size); got=ctypes.c_size_t()
            if k.ReadProcessMemory(h,ctypes.c_void_p(a),b,ctypes.c_size_t(m.Size),ctypes.byref(got)):
                d=b.raw; tot+=len(d)
                for n,v in needles.items():
                    p=d.find(v)
                    if p>=0: hits.setdefault(n,[]).append((hex(a+p),hex(m.AllocBase or 0),hex(m.Type),hex(m.Protect),d[max(0,p-32):p+32].hex(" ",8)))
            else: lost+=m.Size
        a=(m.Base or 0)+m.Size
        if a>=0x7fffffff0000: break
    k.CloseHandle(h); return hits,f"{tot>>20} MiB gelesen, {lost>>10} KiB nicht lesbar"
def shot(h,name):
    global NR; NR+=1; im=ImageGrab.grab(win32gui.GetWindowRect(h)).convert("RGB"); o=io.BytesIO(); im.save(o,"JPEG",quality=80); x=base64.b64encode(o.getvalue()).decode()
    print(f"@@IMG 7{NR:02d}-{name}"); [print("@@B "+x[i:i+3000]) for i in range(0,len(x),3000)]; print("@@END")
def klick(h,x,y):
    l,t,_,_=win32gui.GetWindowRect(h); u32.SetCursorPos(l+x,t+y); time.sleep(.3); u32.mouse_event(2,0,0,0,0); time.sleep(.08); u32.mouse_event(4,0,0,0,0); time.sleep(.4)
class KI(ctypes.Structure): _fields_=[("vk",W.WORD),("sc",W.WORD),("fl",W.DWORD),("t",W.DWORD),("x",ctypes.c_size_t)]
class IN(ctypes.Structure):
    class U(ctypes.Union): _fields_=[("k",KI),("p",ctypes.c_byte*32)]
    _fields_=[("type",W.DWORD),("u",U)]
def tippe(t):
    for c in t+"\r":
        for f in(0,2):
            i=IN(); i.type=1; i.u.k=KI(13,28,f,0,0) if c=="\r" else KI(0,ord(c),4|f,0,0); u32.SendInput(1,ctypes.byref(i),ctypes.sizeof(IN)); time.sleep(.01)
lnk=Path(os.environ["APPDATA"])/r"Microsoft\Windows\Start Menu\Programs\Aegis.lnk"
ok("vorher läuft kein Aegis", not procs("aegis.exe")); os.startfile(str(lnk)); wait(lambda: win32gui.FindWindow(None,"Aegis"),40); time.sleep(15)
h=win32gui.FindWindow(None,"Aegis"); win32gui.SetWindowPos(h,-1,20,20,0,0,1); time.sleep(.5); shot(h,"start"); klick(h,440,256); tippe(MASTER); time.sleep(6); shot(h,"liste")
for runde in range(1,5):
    klick(h,816,157); time.sleep(1.2); klick(h,773,264); u32.SetCursorPos(1000,740); time.sleep(1); shot(h,"eintrag"); a,_=scan(N); print("OHNE",VERS,runde,"offen",{k:len(v) for k,v in a.items()}); ok(f"{runde}: Gegenprobe, Passwort ist im offenen Tresor", "utf8" in a)
    t0=time.time(); u32.ShowWindow(h,6); ok(f"{runde}: gesperrt nach 1 Minute", wait(lambda: "utf8" not in scan(N)[0],90), f"{time.time()-t0:.0f} s"); time.sleep(1); b,j=scan(N); print("OHNE",VERS,runde,"gesperrt",b,j)
    if VERS=="neu": ok(f"{runde}: nach dem Sperren kein Passwort im Speicher", not b, (list(b),j))
    u32.ShowWindow(h,9); time.sleep(1.5); shot(h,"gesperrt"); klick(h,440,256); tippe(PIN); time.sleep(4)
print(f"SUMMARY {sum(o for o,_ in R)}/{len(R)} bestanden"); sys.exit(any(not o for o,_ in R))
