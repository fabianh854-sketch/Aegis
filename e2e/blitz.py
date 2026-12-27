# Zwei Teile, je mit 0.4.6 und mit dem letzten Release (Name endet auf 043) als Vergleich:
# blitz: Ist nach dem automatischen Sperren beim Wiederherstellen, Aufdecken oder in der Taskleistenvorschau kurz das alte Bild zu sehen?
# einfuegen: Bleibt nach dem Einfügen eines Passworts aus einem anderen Programm eine Kopie im Speicher von Aegis?
import os, base64, ctypes, io, json, subprocess, sys, threading, time
from ctypes import wintypes
import psutil, win32clipboard, win32con, win32gui, win32ui
from PIL import Image, ImageChops, ImageStat
from drv import *
import shell
u32=ctypes.windll.user32; NR=0
# Bis v0.4.5 behält Windows das letzte Bild eines minimierten Fensters, auch nach dem Sperren. Sobald das behoben ist, auf True stellen.
VORSCHAU_BEHOBEN=True
DECKEL="import tkinter as t; r=t.Tk(); r.title('Deckel'); r.configure(bg='white'); r.attributes('-fullscreen',True,'-topmost',True); r.mainloop()"
def bild(im,name):
    global NR; NR+=1; o=io.BytesIO(); im.save(o,"JPEG",quality=85); x=base64.b64encode(o.getvalue()).decode()
    print(f"@@IMG 8{NR:02d}-{name}"); [print("@@B "+x[i:i+3000]) for i in range(0,len(x),3000)]; print("@@END")
def grab(box):
    l,t,r,b=box; w,h=r-l,b-t; d=win32gui.GetDC(0); q=win32ui.CreateDCFromHandle(d); m=q.CreateCompatibleDC(); bm=win32ui.CreateBitmap(); bm.CreateCompatibleBitmap(q,w,h); m.SelectObject(bm); m.BitBlt((0,0),(w,h),q,(l,t),win32con.SRCCOPY)
    raw=bm.GetBitmapBits(True); win32gui.DeleteObject(bm.GetHandle()); m.DeleteDC(); q.DeleteDC(); win32gui.ReleaseDC(0,d); return Image.frombuffer("RGB",(w,h),raw,"raw","BGRX",0,1)
def abstand(a,b):
    """Mittlerer Unterschied im Inhalt des Fensters, ohne Rand und Titelleiste."""
    w,h=a.size; c=(20,45,w-20,h-20); return sum(ImageStat.Stat(ImageChops.difference(a.crop(c),b.crop(c))).mean)/3
def film(box,los,sek=1.5):
    F=[]; t=time.perf_counter(); los()
    while time.perf_counter()-t<sek: F.append((round((time.perf_counter()-t)*1000),grab(box))); time.sleep(.004)
    return F
def werten(art,F,alt,vor):
    """alt: Bild mit offenem Eintrag, vor: was vorher an der Stelle zu sehen war."""
    A=[(ms,abstand(im,alt)) for ms,im in F]; treffer=[(ms,im) for (ms,im),(_,d) in zip(F,A) if d<2]; ende=F[-1][1]
    fremd=[(ms,im) for (ms,im),(_,d) in zip(F,A) if d>=2 and abstand(im,vor)>=2 and abstand(im,ende)>=2]
    print("BLITZ",VERS,art,"Bilder",len(F),"altes Bild bei ms",[ms for ms,_ in treffer][:20],"Übergang bei ms",[ms for ms,_ in fremd][:20],"Abstand altes/letztes Bild",round(abstand(ende,alt),1))
    for ms,im in treffer[:2]: bild(im,f"{art}-altes-bild-{ms}ms")
    for ms,im in fremd[:3]: bild(im,f"{art}-uebergang-{ms}ms")
    bild(ende,f"{art}-ende"); ok(f"{art}: Gegenprobe, das Endbild ist ein anderes", abstand(ende,alt)>=2)
    if VERS=="neu" and (VORSCHAU_BEHOBEN or art=="verdeckt"): ok(f"{art}: altes Bild mit dem Passwort blitzt nicht auf", not treffer, [ms for ms,_ in treffer][:20])
def vorschau(h,groesse,name):
    """So holt sich auch die Taskleiste ihr Vorschaubild. In Originalgröße, damit es sich vergleichen lässt."""
    import tkinter as tk
    class P(ctypes.Structure): _fields_=[("f",wintypes.DWORD),("dst",wintypes.RECT),("src",wintypes.RECT),("op",ctypes.c_ubyte),("vis",wintypes.BOOL),("client",wintypes.BOOL)]
    w,hh=groesse; r=tk.Tk(); r.overrideredirect(True); r.configure(bg="white"); r.geometry(f"{w}x{hh}+20+20"); r.attributes("-topmost",True); r.update(); time.sleep(.3); r.update()
    th=ctypes.c_void_p(); dwm=ctypes.windll.dwmapi; e=dwm.DwmRegisterThumbnail(wintypes.HWND(int(r.wm_frame(),16)),wintypes.HWND(h),ctypes.byref(th)); p=P(0x1|0x4|0x8,wintypes.RECT(0,0,w,hh),wintypes.RECT(),255,True,False); e2=dwm.DwmUpdateThumbnailProperties(th,ctypes.byref(p)) if not e else None
    for _ in range(10): r.update(); time.sleep(.1)
    im=grab((20,20,20+w,20+hh)); dwm.DwmUnregisterThumbnail(th); r.destroy(); print("VORSCHAU",VERS,name,"Fehler",e,e2); bild(im,"vorschau-"+name); return im
def beobachten(box):
    """Filmt nebenher: Ist beim Sperren etwas vom Fenster zu sehen, zuckt die Taskleiste, wechselt der Fokus?"""
    L=shell.leiste(); halt=[False]; f=[]; l=[]; vo=[u32.GetForegroundWindow()]; vor=grab(box); lv=grab(L); dicht=lambda a,b: sum(ImageStat.Stat(ImageChops.difference(a,b)).mean)/3; t=time.time()
    def lauf():
        nonlocal lv
        while not halt[0]:
            d=dicht(grab(box),vor); g=grab(L); d2=dicht(g,lv); v=u32.GetForegroundWindow()
            if d>=1: f.append((round(time.time()-t,2),round(d,1)))
            if d2>=.02: l.append((round(time.time()-t,2),round(d2,2))); lv=g; len(l)<4 and bild(g,f"leiste-{len(l)}")
            if v!=vo[-1]: vo.append(v)
            time.sleep(.004)
    th=threading.Thread(target=lauf); th.start()
    def ende(): halt[0]=True; th.join(); return f[:10],l[:12],vo
    return ende
def eine_minute():
    st=DATA/"settings.json"; schliessen(); d=json.loads(st.read_text("utf-8")) if st.is_file() else {}; d["auto_lock_minutes"]=1; st.write_text(json.dumps(d),"utf-8"); start_app(); master_unlock(MASTER); has(A,"Testkonto",20)
def b1_blitz():
    eine_minute()
    for art in("minimiert","verdeckt"):
        nav("list"); click(A,"Details",ctype="Button"); click(A,"Anzeigen",exact=True,ctype="Button"); mouse.move(coords=(5,5)); time.sleep(1.5); clear_front(); time.sleep(.5)
        h=win(A).handle; box=win32gui.GetWindowRect(h); alt=grab(box); bild(alt,art+"-eintrag-offen"); g=alt.size; t0=time.time()
        if art=="minimiert":
            u32.ShowWindow(h,6); time.sleep(1.5); v=vorschau(h,g,"vor-dem-sperren"); a=abstand(v,alt); print("Vorschau vor dem Sperren, Abstand zum offenen Eintrag",round(a,1)); ok("Vorschau zeigt den offenen Eintrag schon vor dem Sperren nicht" if VERS=="neu" else "Gegenprobe: Vorschau zeigt den offenen Eintrag", (a>=2)==(VERS=="neu"), round(a,1))
        else: deckel=subprocess.Popen([sys.executable,"-c",DECKEL]); time.sleep(4)
        B=beobachten(box) if art=="minimiert" else None
        ok(f"{art}: sperrt nach 1 Minute", wait(lambda: not offen(),90), f"{time.time()-t0:.0f} s"); time.sleep(2)
        if art=="minimiert":
            f,l,vo=B(); print("BEIM SPERREN",VERS,"Bilder mit Änderung am Platz des Fensters",f,"Taskleiste",l,"Vordergrund",vo,"Aegis",h)
            if VERS=="neu": ok("minimiert: beim Sperren ist kein Fenster zu sehen", not f, f); ok("minimiert: beim Sperren behält das andere Programm den Fokus", len(set(vo))==1, vo); ok("minimiert: bleibt minimiert", bool(u32.IsIconic(h)))
            for n,im in shell.ansichten(A).items(): bild(im,"danach-"+n)
            v=vorschau(h,g,"nach-dem-sperren"); a=abstand(v,alt); print("Vorschau nach dem Sperren, Abstand zum offenen Eintrag",round(a,1))
            if VERS=="neu" and VORSCHAU_BEHOBEN: ok("Vorschaubild nach dem Sperren zeigt nicht mehr den offenen Eintrag", a>=2, round(a,1))
        vor=grab(box); F=film(box,(lambda: u32.ShowWindowAsync(h,9)) if art=="minimiert" else deckel.kill); werten(art,F,alt,vor); ok(f"{art}: danach gesperrt", has(A,"Gib deine PIN ein",5)); pin(PIN); has(A,"Testkonto",20)
def anzeige():
    """Meldet laufend, ob Windows den Bildschirm für ausgeschaltet hält: 0 aus, 1 an, 2 gedimmt."""
    class G(ctypes.Structure): _fields_=[("a",wintypes.DWORD),("b",wintypes.WORD),("c",wintypes.WORD),("d",ctypes.c_ubyte*8)]
    CB=ctypes.WINFUNCTYPE(wintypes.ULONG,ctypes.c_void_p,wintypes.ULONG,ctypes.c_void_p)
    class P(ctypes.Structure): _fields_=[("cb",CB),("ctx",ctypes.c_void_p)]
    v=[]; f=CB(lambda c,t,x: (v.append(ctypes.c_uint32.from_address(x+20).value) if x else None,0)[1]); par=P(f,None); h=ctypes.c_void_p()
    g=G(0x6fe69556,0x704a,0x47a0,(ctypes.c_ubyte*8)(0x8f,0x24,0xc2,0x8d,0x93,0x6f,0xda,0x47)); e=ctypes.windll.powrprof.PowerSettingRegisterNotification(ctypes.byref(g),2,ctypes.byref(par),ctypes.byref(h)); time.sleep(.5); print("ANZEIGE Anmeldung",e,v); v.append(-1) if not v else None
    anzeige.halten=(f,par,h); return v
def gesperrt_windows():
    """Ist die Windows-Sitzung gesperrt? (WTSSessionInfoEx, 0 heißt gesperrt)"""
    b=ctypes.c_void_p(); n=wintypes.DWORD()
    if not ctypes.windll.wtsapi32.WTSQuerySessionInformationW(None,wintypes.DWORD(0xFFFFFFFF),25,ctypes.byref(b),ctypes.byref(n)): return None
    x=ctypes.c_int32.from_address(b.value+16).value; ctypes.windll.wtsapi32.WTSFreeMemory(b); return x==0
def als_system(befehl):
    """Nur auf dem Wegwerf-Rechner der Prüfung: ein Befehl mit Systemrechten, um die eigene Sitzung wieder zu öffnen."""
    for a in(["schtasks","/create","/f","/tn","probe","/ru","SYSTEM","/sc","once","/st","00:00","/tr",befehl],["schtasks","/run","/tn","probe"]): r=subprocess.run(a,capture_output=True,text=True,errors="replace"); print("SYSTEM",befehl,r.returncode,(r.stdout+r.stderr).strip()[:200])
def entsperre_windows():
    sid=wintypes.DWORD(); ctypes.windll.kernel32.ProcessIdToSessionId(ctypes.windll.kernel32.GetCurrentProcessId(),ctypes.byref(sid))
    als_system(f"tscon {sid.value} /dest:console")
    if wait(lambda: gesperrt_windows() is False,8): return True
    print("tsdiscon",subprocess.run(["tsdiscon",str(sid.value)],capture_output=True,text=True,errors="replace")); time.sleep(3); als_system(f"tscon {sid.value} /dest:console"); return wait(lambda: gesperrt_windows() is False,15)
def b2_ohne_anzeige():
    """Sperren, während der Bildschirm aus oder Windows gesperrt ist: Dort zeichnet Windows womöglich nichts, das alte Bild dürfte trotzdem nicht bleiben."""
    eine_minute(); V=anzeige()
    for art in("bildschirm-aus","windows-gesperrt"):
        nav("list"); click(A,"Details",ctype="Button"); click(A,"Anzeigen",exact=True,ctype="Button"); mouse.move(coords=(5,5)); time.sleep(1.5); clear_front(); time.sleep(.5)
        h=win(A).handle; box=win32gui.GetWindowRect(h); alt=grab(box); bild(alt,art+"-eintrag-offen"); g=alt.size; a=abstand(vorschau(h,g,art+"-offen"),alt); ok(f"{art}: Gegenprobe, die Vorschau des offenen Fensters zeigt den Eintrag", a<2, round(a,1)); clear_front(); u32.ShowWindow(h,6); time.sleep(1.5); v=vorschau(h,g,art+"-vorher"); a=abstand(v,alt); gross=True; t0=time.time(); ok(f"{art}: minimiert und noch entsperrt zeigt die Vorschau den Eintrag nicht", a>=2, round(a,1))
        if art=="bildschirm-aus": u32.PostMessageW(0xFFFF,0x112,0xF170,2); aus=lambda: V[-1]==0
        else: print("LockWorkStation",u32.LockWorkStation()); aus=lambda: gesperrt_windows()
        ok(f"{art}: Zustand ist erreicht", wait(aus,15), (V,gesperrt_windows())); ok(f"{art}: Aegis ist da noch offen", offen()); print("ZUSTAND",art,"nach",round(time.time()-t0),"s",V,gesperrt_windows())
        ok(f"{art}: sperrt nach 1 Minute", wait(lambda: not offen(),100), f"{time.time()-t0:.0f} s"); time.sleep(3); ok(f"{art}: Zustand hielt bis nach dem Sperren", aus(), (V,gesperrt_windows()))
        if art=="bildschirm-aus": u32.mouse_event(1,5,5,0,0); u32.PostMessageW(0xFFFF,0x112,0xF170,-1); ok("Bildschirm wieder an", wait(lambda: V[-1]!=0,15), V)
        elif not entsperre_windows(): ok("Windows wieder entsperrt", False); return
        time.sleep(2); ok(f"{art}: Aegis bleibt minimiert", bool(u32.IsIconic(h))); v=vorschau(h,g,art+"-nachher"); a=abstand(v,alt); ok(f"{art}: Vorschaubild zeigt nicht mehr den offenen Eintrag", a>=2, round(a,1))
        for n,im in shell.ansichten(A).items():
            bild(im,f"{art}-{n}")
            if n=="grosse-vorschau" and not gross: print("Große Vorschau ist hier nicht messbar: Windows zeigt sie schon vor dem Sperren nicht")
            elif n=="grosse-vorschau": ok(f"{art}: auch die große Vorschau zeigt nicht den offenen Eintrag", abstand(im.crop(box),alt)>=2, round(abstand(im.crop(box),alt),1))
        vor=grab(box); F=film(box,lambda: u32.ShowWindowAsync(h,9)); werten(art,F,alt,vor); ok(f"{art}: danach gesperrt", has(A,"Gib deine PIN ein",5)); pin(PIN); has(A,"Testkonto",20)
        time.sleep(1); clear_front(); auf=grab(box); a=abstand(vorschau(h,g,art+"-wieder-offen"),auf); ok(f"{art}: danach zeigt die Vorschau wieder das Fenster", a<2, round(a,1)); time.sleep(.5)
def p1_plus():
    """Geht ein Klick auf „Neuer Eintrag“ manchmal verloren? Jedes Mal mit gemessener Druckdauer."""
    import random
    frisch(); weg=[]; N=70; r=win(A).rectangle()
    for i in range(N):
        nav("list"); e=find(A,"Neuer Eintrag",10,ctype="Button"); q=e.rectangle(); x,y=(q.left+q.right)//2,(q.top+q.bottom)//2; clear_front(); time.sleep(.3)
        mouse.move(coords=(x,y)); time.sleep(.25); v=u32.GetForegroundWindow(); t0=time.perf_counter(); mouse.press(coords=(x,y)); time.sleep(.12); t1=time.perf_counter(); mouse.release(coords=(x,y)); t2=time.perf_counter()
        if not wait(lambda: edits(A),4):
            weg.append(i); print("VERLOREN",VERS,i,"Druck",round((t1-t0)*1000),"bis",round((t2-t0)*1000),"ms, Vordergrund war Aegis",v==win(A).handle,"jetzt",u32.GetForegroundWindow()==win(A).handle,(x,y),win32gui.GetCursorPos()); press(x,y); print("zweiter Klick",bool(wait(lambda: edits(A),4)))
        click(A,"Zurück",ctype="Button"); wait(lambda: not edits(A),5)
    print("PLUS",VERS,"verloren",len(weg),"von",N,weg)
    if VERS=="neu": ok("kein Klick auf „Neuer Eintrag“ geht verloren", not weg, weg)
def p2_plus_nach_einfuegen():
    """Wie p1, aber jedes Mal nach Einfügen, Speichern und Speichersuche: Dort ging in Lauf 51650658340 einmal ein Klick verloren."""
    frisch(); weg=[]; N=18
    for i in range(N):
        nav("list"); time.sleep(.1); e=find(A,"Neuer Eintrag",10,ctype="Button"); q=e.rectangle(); x,y=(q.left+q.right)//2,(q.top+q.bottom)//2; clear_front(); time.sleep(.3)
        mouse.move(coords=(x,y)); time.sleep(.25); v=u32.GetForegroundWindow(); t0=time.perf_counter(); mouse.press(coords=(x,y)); time.sleep(.12); mouse.release(coords=(x,y)); t2=time.perf_counter()
        if not wait(lambda: edits(A),4):
            weg.append(i); w=u32.GetForegroundWindow(); print("VERLOREN",VERS,i,"Druck bis",round((t2-t0)*1000),"ms, Vordergrund vorher/jetzt/Aegis",v,w,win(A).handle,win32gui.GetWindowText(w or 0)); shot("verloren"); press(x,y); print("zweiter Klick",bool(wait(lambda: edits(A),4)))
        put(A,0,f"Eintrag{i:02d}"); lege(f"Wort-{i}-Abc"); click_el(edits(A)[2]); keyboard.send_keys("^v"); time.sleep(.8); click(A,"Speichern",ctype="Button"); wait(lambda: not edits(A),10); scan({"x":b"Wort-%d-Abc"%i})
    print("PLUS2",VERS,"verloren",len(weg),"von",N,weg)
    if VERS=="neu": ok("kein Klick geht nach dem Einfügen verloren", not weg, weg)
def lege(t):
    c=win32clipboard; c.OpenClipboard(); c.EmptyClipboard(); c.SetClipboardText(t,13); c.CloseClipboard()
def e1_einfuegen():
    E={"^v":"Einfueg-Aa71x","+{INSERT}":"Einfueg-Bb82y"}; N={f"{p}/{k}":p.encode(k) for p in E.values() for k in("utf-8","utf-16le")}; frisch()
    for i,(tasten,p) in enumerate(E.items()):
        nav("list"); click(A,"Neuer Eintrag",30,ctype="Button")
        if not wait(lambda: edits(A),4): print("KLICK VERLOREN, bekannt, auch in v0.4.5 (siehe p2_plus_nach_einfuegen)",VERS,i); click(A,"Neuer Eintrag",30,ctype="Button")
        put(A,0,f"Eingefuegt{i}"); lege(p); click_el(edits(A)[2]); keyboard.send_keys(tasten); time.sleep(.8); click(A,"Speichern",ctype="Button"); ok(f"{tasten}: Eintrag gespeichert", has(A,f"Eingefuegt{i}",10)); h,j=scan(N); print("EINFUEGEN",VERS,tasten,"offen",{k:len(v) for k,v in h.items()},j); ok(f"{tasten}: Gegenprobe, eingefügtes Passwort ist im offenen Tresor", f"{p}/utf-8" in h, list(h))
    ok("fremder Text bleibt nach dem Einfügen in der Zwischenablage", clip()==p); sperre(); h,j=scan(N); print("EINFUEGEN",VERS,"gesperrt",{k:len(v) for k,v in h.items()},j)
    if VERS=="neu": ok("gesperrt: kein eingefügtes Passwort im Speicher", not h, (list(h),j))
    pin(PIN); has(A,"Testkonto",20)
def e2_tasten():
    nav("list"); click(A,"Neuer Eintrag",30,ctype="Button"); wert=lambda: edits(A)[0].iface_value.CurrentValue or ""
    for tasten,weg in(("^c",0),("^{INSERT}",0),("^x",1),("+{DELETE}",1)):
        T="Kopie "+tasten.strip("^+{}")+"7"; put(A,0,T); lege("vorher"); keyboard.send_keys("^a"); keyboard.send_keys(tasten); ok(f"{tasten}: Text ist in der Zwischenablage", wait(lambda: clip()==T,5), clip()); f=str(formate()); ok(f"{tasten}: nicht im Verlauf von Win+V", "ExcludeClipboardContentFromMonitorProcessing" in f or "CanIncludeInClipboardHistory" in f, f); time.sleep(.4); ok(f"{tasten}: Feld danach richtig", wert()==("" if weg else T), wert())
    lege("ab "); put(A,0,"x"); keyboard.send_keys("^a{DELETE}"); auf=lambda v,f: u32.keybd_event(v,u32.MapVirtualKeyW(v,0),f,0); n=0; t=time.time(); auf(0x11,0)
    while time.time()-t<2: auf(0x56,0); n+=1; time.sleep(.033)
    auf(0x56,2); auf(0x11,2); t=time.time(); l=-1
    while len(wert())!=l: l=len(wert()); time.sleep(.25)
    dt=time.time()-t; print("HALTEN",VERS,"Drücke",n,"eingefügt",l//3,f"ruhig nach {dt:.1f} s"); ok("Strg+V 2 s gehalten: Text kommt an, Aegis ist danach gleich wieder bereit", l>=9 and dt<3, (n,l,round(dt,1)))
def e3_nur_im_feld():
    def lauschen(f):
        eigen={p.pid for p in procs("aegis.exe")}; cmd=set(); halt=[False]
        def lauf():
            alt=set(psutil.pids())
            while not halt[0]:
                jetzt=set(psutil.pids())
                for x in jetzt-alt:
                    try:
                        q=psutil.Process(x)
                        if q.name().lower()=="aegis.exe": cmd.add(" ".join(q.cmdline()[1:]))
                    except Exception: pass
                alt=jetzt
        th=threading.Thread(target=lauf); th.start(); time.sleep(.5); f(); time.sleep(1); halt[0]=True; th.join(); return cmd
    def zehnmal():
        for _ in range(10): keyboard.send_keys("^v"); time.sleep(.2)
    click_el(edits(A)[0]); a=lauschen(zehnmal); schliessen(); start_app(); master_unlock(MASTER); has(A,"Testkonto",20); nav("list"); time.sleep(1); b=lauschen(zehnmal); print("PROZESSE",VERS,"im Feld",a,"ohne Feld",b)
    if VERS=="neu": ok("Gegenprobe: im Feld liest der Hilfsprozess", "--clipboard-get" in a, a); ok("ohne Feld wird die Zwischenablage nicht gelesen", not b, b)

HELFER="import tkinter as t,ctypes,sys; r=t.Tk(); r.title('Helfer'); r.geometry('300x200+50+50'); r.update(); u=ctypes.windll.user32; h=int(r.wm_frame(),16); r.after(1500,lambda: u.SetForegroundWindow(h)); r.after(2500,lambda: u.ShowWindow(h,7)); r.mainloop()"
def f1_ohne_fokus():
    """Hat beim automatischen Sperren kein anderes Programm den Fokus: Bleibt Aegis minimiert?"""
    eine_minute(); u32.GetForegroundWindow.restype=ctypes.c_void_p; eig=os.getpid()
    def alle_weg(ausser):
        L=[]; win32gui.EnumWindows(lambda w,_: L.append(w) if w!=ausser and win32gui.IsWindowVisible(w) and not win32gui.IsIconic(w) and win32gui.GetWindowText(w) and win32gui.GetClassName(w) not in("Progman","WorkerW","Shell_TrayWnd") else None,None)
        print("minimiere",[(w,win32gui.GetClassName(w),win32gui.GetWindowText(w)) for w in L]); [u32.ShowWindow(ctypes.c_void_p(w),6) for w in L]
    name=lambda x,h: "AEGIS" if x==h else ("keins" if not x else f"{win32gui.GetClassName(x)}:{win32gui.GetWindowText(x)}" if win32gui.IsWindow(x) else str(x))
    for art in("knopf","helfer","knopf","helfer"):
        h=win(A).handle; nav("list"); alle_weg(h); time.sleep(1); nav("list"); print("OHNE",art,"vor dem Minimieren vorn:",name(u32.GetForegroundWindow(),h)); q=None
        u32.PostMessageW(ctypes.c_void_p(h),0x112,0xF020,0); time.sleep(1.5); print("OHNE",art,"nach dem Minimieren vorn:",name(u32.GetForegroundWindow(),h))
        if art=="helfer": q=subprocess.Popen([sys.executable,"-c",HELFER],creationflags=0x08000000); time.sleep(6)
        wer=[(0,name(u32.GetForegroundWindow(),h),bool(u32.IsIconic(h)))]; print("OHNE",art,"wartet, vorn:",wer[0]); t=time.time(); zu=None
        while time.time()-t<100 and (zu is None or time.time()-zu<4):
            x=(name(u32.GetForegroundWindow(),h),bool(u32.IsIconic(h)))
            if x!=wer[-1][1:]: wer.append((round(time.time()-t,2),)+x)
            if zu is None and int((time.time()-t)*2)%4==0 and time.time()-t>45 and not offen(): zu=time.time()
            time.sleep(.004)
        print("OHNE",art,"Verlauf (Sekunde, vorn, minimiert):",wer); ok(f"{art}: gesperrt", not offen()); ok(f"{art}: Aegis bleibt nach dem Sperren minimiert", bool(u32.IsIconic(h)), wer); shot("ohne-fokus-"+art,True)
        if q: q.kill()
        u32.ShowWindow(h,9); time.sleep(1); u32.SetForegroundWindow(h); ok(f"{art}: danach gesperrt", has(A,"Gib deine PIN ein",5)); pin(PIN); has(A,"Testkonto",20)

def vorschau_film(h,groesse,los,sek=2.5):
    """Vorschau schon vor `los` anmelden und dann filmen: Wie lange ist das alte Bild dort noch zu sehen?"""
    import tkinter as tk
    class P(ctypes.Structure): _fields_=[("f",wintypes.DWORD),("dst",wintypes.RECT),("src",wintypes.RECT),("op",ctypes.c_ubyte),("vis",wintypes.BOOL),("client",wintypes.BOOL)]
    w,hh=groesse; r=tk.Tk(); r.overrideredirect(True); r.configure(bg="white"); r.geometry(f"{w}x{hh}+20+20"); r.attributes("-topmost",True); r.update(); time.sleep(.3); r.update()
    th=ctypes.c_void_p(); dwm=ctypes.windll.dwmapi; dwm.DwmRegisterThumbnail(wintypes.HWND(int(r.wm_frame(),16)),wintypes.HWND(h),ctypes.byref(th)); p=P(0x1|0x4|0x8,wintypes.RECT(0,0,w,hh),wintypes.RECT(),255,True,False); dwm.DwmUpdateThumbnailProperties(th,ctypes.byref(p)); r.update(); time.sleep(.3)
    F=film((20,20,20+w,20+hh),los,sek); dwm.DwmUnregisterThumbnail(th); r.destroy(); return F
def v1_minimiert_offen():
    """Minimiert, aber noch entsperrt: Steht der offene Eintrag mit Passwort in Taskleiste, Alt+Tab, Win+Tab? Mit letztem Release als Gegenprobe (minim043)."""
    neu=VERS=="neu"; soll=lambda a: (a>=2)==neu; wort="zeigt den Eintrag nicht" if neu else "Gegenprobe, zeigt den Eintrag"
    def win_d(): [u32.keybd_event(v,0,f,0) for v,f in((0x5B,0),(0x44,0),(0x44,2),(0x5B,2))]
    wege={"knopf":(lambda h: click(A,"Minimieren",ctype="Button"),lambda h: u32.ShowWindowAsync(h,9)),"windows":(lambda h: u32.PostMessageW(ctypes.c_void_p(h),0x112,0xF020,0),lambda h: u32.ShowWindowAsync(h,9)),"win-d":(lambda h: win_d(),lambda h: win_d())}
    nav("list"); click(A,"Details",ctype="Button"); click(A,"Anzeigen",exact=True,ctype="Button"); mouse.move(coords=(5,5)); time.sleep(1.5)
    for weg,(zu,auf) in wege.items():
        clear_front(); time.sleep(.5); h=win(A).handle; u32.SetForegroundWindow(ctypes.c_void_p(h)); mouse.move(coords=(5,5)); time.sleep(.8); box=win32gui.GetWindowRect(h); alt=grab(box); bild(alt,weg+"-offen"); g=alt.size
        a=abstand(vorschau(h,g,weg+"-offen"),alt); ok(f"{weg}: offen zeigt die Vorschau das Fenster", a<2, round(a,1)); u32.SetForegroundWindow(ctypes.c_void_p(h)); time.sleep(.3)
        zu(h); ok(f"{weg}: minimiert", wait(lambda: bool(u32.IsIconic(h)),5)); time.sleep(1.5); a=abstand(vorschau(h,g,weg+"-minimiert"),alt); ok(f"{weg}: Vorschau {wort}", soll(a), round(a,1)); ok(f"{weg}: Aegis ist noch entsperrt", offen())
        if weg=="windows":
            for n,im in shell.ansichten(A).items():
                bild(im,weg+"-"+n)
                if n=="grosse-vorschau": a=abstand(im.crop(box),alt); ok(f"{weg}: große Vorschau {wort}", (a>=20)==neu, round(a,1))
        F=film(box,lambda: auf(h),2); D=[(ms,round(abstand(im,alt),1)) for ms,im in F]; print("WIEDER AUF",VERS,weg,"Eintrag wieder da ab ms",next((ms for ms,d in D if d<2),None),"Ende",D[-1]); bild(F[-1][1],weg+"-wieder-offen")
        ok(f"{weg}: danach wieder offen und entsperrt", not u32.IsIconic(h) and offen()); time.sleep(.5)
    clear_front(); h=win(A).handle; box=win32gui.GetWindowRect(h); u32.SetForegroundWindow(ctypes.c_void_p(h)); time.sleep(.8); alt=grab(box)
    F=vorschau_film(h,alt.size,lambda: u32.ShowWindowAsync(h,6)); D=[(ms,round(abstand(im,alt),1)) for ms,im in F]; print("ÜBERGANG",VERS,"Bilder",len(D),"Eintrag in der Vorschau zuletzt bei ms",max([ms for ms,d in D if d<2],default=None),"Ende",D[-1]); ok(f"laufende Vorschau beim Minimieren {wort}", soll(D[-1][1]), D[-1]); bild(F[-1][1],"uebergang-ende"); u32.ShowWindowAsync(h,9); time.sleep(1)
    ok("Gegenprobe: am Ende ist der Eintrag noch offen", has(A,"Verbergen",5))

def v2_ohne_fokus():
    """Minimieren, während ein anderes Programm vorn ist, und mit Win+M: Auch dann zeigt die Vorschau den Eintrag nicht."""
    def win_m(): [u32.keybd_event(v,0,f,0) for v,f in((0x5B,0),(0x4D,0),(0x4D,2),(0x5B,2))]
    u32.GetForegroundWindow.restype=ctypes.c_void_p; neu=VERS=="neu"; wort="zeigt den Eintrag nicht" if neu else "Gegenprobe, zeigt den Eintrag"
    nav("list"); click(A,"Details",ctype="Button"); click(A,"Anzeigen",exact=True,ctype="Button"); mouse.move(coords=(5,5)); time.sleep(1.5)
    for weg in("ohne-fokus","ohne-fokus-2","win-m","win-m-ohne-fokus"):
        clear_front(); h=win(A).handle; u32.SetForegroundWindow(ctypes.c_void_p(h)); time.sleep(.8); box=win32gui.GetWindowRect(h); alt=grab(box); q=None; a=abstand(vorschau(h,alt.size,weg+"-offen"),alt); ok(f"{weg}: offen zeigt die Vorschau das Fenster", a<2, round(a,1))
        if "ohne" in weg: q=subprocess.Popen([sys.executable,"-c",HELFER.replace("r.after(2500,lambda: u.ShowWindow(h,7)); ","")],creationflags=0x08000000); wait(lambda: win32gui.GetWindowText(u32.GetForegroundWindow() or 0)=="Helfer",10); time.sleep(1); ok(f"{weg}: Gegenprobe, anderes Programm ist vorn", win32gui.GetWindowText(u32.GetForegroundWindow() or 0)=="Helfer")
        if weg.startswith("win-m"): win_m()
        else: u32.ShowWindow(ctypes.c_void_p(h),7)
        ok(f"{weg}: minimiert", wait(lambda: bool(u32.IsIconic(h)),5)); time.sleep(1.5); im=vorschau(h,alt.size,weg+"-minimiert"); a=abstand(im,alt); ok(f"{weg}: Vorschau {wort}", (a>=2)==neu, round(a,1)); ok(f"{weg}: Aegis ist noch entsperrt", offen())
        q and q.kill(); u32.ShowWindowAsync(ctypes.c_void_p(h),9); time.sleep(1.2); u32.SetForegroundWindow(ctypes.c_void_p(h)); time.sleep(.8)
        a=abstand(vorschau(h,alt.size,weg+"-wieder-offen"),grab(box)); ok(f"{weg}: danach zeigt die Vorschau wieder das Fenster", a<2, round(a,1))
    ok("Gegenprobe: am Ende ist der Eintrag noch offen", has(A,"Verbergen",5))
