import subprocess, sys, threading, time, ctypes
from ctypes import wintypes
from ctypes import wintypes as W
ctypes.windll.shcore.SetProcessDpiAwareness(2)
from shell import *
import numpy as np
BOX=(200,120,1000,560); w0=(BOX[0],BOX[1],BOX[2]-BOX[0],BOX[3]-BOX[1]); INNEN=(230,190,970,540)
class AI(ctypes.Structure): _fields_=[("s",W.UINT),("m",ctypes.c_int)]
a=AI(8,1); u32.SystemParametersInfoW(0x49,8,ctypes.byref(a),0)  # Animationen beim Minimieren an
def anteil(im):
    x=np.asarray(im).astype(int); r,g,b=x[...,0],x[...,1],x[...,2]; return round(float(((r>150)&(g<110)&(b<110)).mean()*100),2),round(float(((g>110)&(r<100)&(b<100)).mean()*100),2)
def neu(titel,v,x,y,w,h):
    p=subprocess.Popen([sys.executable,"fenster.py",titel,v,*map(str,(x,y,w,h))],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,encoding="utf-8")
    z=p.stdout.readline(); p.h=int(z.split()[1]); p.fertig=threading.Event()
    def f():
        for l in p.stdout: (p.fertig.set() if l.startswith("FERTIG") else None); print(l.rstrip(),flush=True)
    threading.Thread(target=f,daemon=True).start(); return p
def vorschau(h):
    import tkinter as tk
    class P(ctypes.Structure): _fields_=[("f",W.DWORD),("dst",W.RECT),("src",W.RECT),("op",ctypes.c_ubyte),("vis",W.BOOL),("client",W.BOOL)]
    w,hh=w0[2:]; r=tk.Tk(); r.overrideredirect(True); r.configure(bg="white"); r.geometry(f"{w}x{hh}+20+20"); r.attributes("-topmost",True); r.update(); time.sleep(.2); r.update()
    th=ctypes.c_void_p(); d=ctypes.windll.dwmapi; e=d.DwmRegisterThumbnail(W.HWND(int(r.wm_frame(),16)),W.HWND(h),ctypes.byref(th)); p=P(13,W.RECT(0,0,w,hh),W.RECT(),255,True,False); e or d.DwmUpdateThumbnailProperties(th,ctypes.byref(p))
    for _ in range(8): r.update(); time.sleep(.1)
    im=grab((20,20,20+w,20+hh)); d.DwmUnregisterThumbnail(th); r.destroy(); return im
def film(los,sek):
    F=[]; t=time.perf_counter(); los()
    while time.perf_counter()-t<sek: F.append((round((time.perf_counter()-t)*1000),grab(schirm()))); time.sleep(.002)
    return F
def ausschnitt(F,box): return [(ms,im.crop(box)) for ms,im in F]
def anzeige():
    """Meldet laufend, ob Windows den Bildschirm für ausgeschaltet hält: 0 aus, 1 an, 2 gedimmt."""
    class G(ctypes.Structure): _fields_=[("a",wintypes.DWORD),("b",wintypes.WORD),("c",wintypes.WORD),("d",ctypes.c_ubyte*8)]
    CB=ctypes.WINFUNCTYPE(wintypes.ULONG,ctypes.c_void_p,wintypes.ULONG,ctypes.c_void_p)
    class P(ctypes.Structure): _fields_=[("cb",CB),("ctx",ctypes.c_void_p)]
    v=[]; f=CB(lambda c,t,x: (v.append(ctypes.c_uint32.from_address(x+20).value) if x else None,0)[1]); par=P(f,None); h=ctypes.c_void_p()
    g=G(0x6fe69556,0x704a,0x47a0,(ctypes.c_ubyte*8)(0x8f,0x24,0xc2,0x8d,0x93,0x6f,0xda,0x47)); e=ctypes.windll.powrprof.PowerSettingRegisterNotification(ctypes.byref(g),2,ctypes.byref(par),ctypes.byref(h)); time.sleep(.5); print("ANZEIGE Anmeldung",e,v); v.append(-1) if not v else None
    anzeige.halten=(f,par,h); return v
def warte(f,t=15):
    e=time.time()+t
    while time.time()<e:
        if f(): return True
        time.sleep(.1)
    return False
V=anzeige(); vorn=lambda x:(u32.SetForegroundWindow(W.HWND(x.h)),time.sleep(.4))
for v in sys.argv[1:]:
    for aus in(True,False):
        print("=====",v,"Bildschirm aus" if aus else "Bildschirm an",flush=True); n=v+("-aus" if aus else "-an"); andere=neu("Andere",v,60,60,300,200); p=neu("Aegisprobe",v,*w0); time.sleep(1.2)
        try:
            vorn(p); u32.ShowWindow(W.HWND(p.h),6); time.sleep(1.2); vorn(andere); print("Vorschau vorher rot/grün",anteil(vorschau(p.h))); vorn(andere)
            if aus: u32.PostMessageW(0xFFFF,0x112,0xF170,2); print("aus:",warte(lambda: V[-1]==0)); time.sleep(3)
            p.stdin.write("sperren\n"); p.stdin.flush(); p.fertig.wait(8); time.sleep(2)
            if aus: print("noch aus:",V[-1]==0); u32.mouse_event(1,5,5,0,0); u32.PostMessageW(0xFFFF,0x112,0xF170,-1); print("wieder an:",warte(lambda: V[-1]!=0)); time.sleep(1.5)
            im=vorschau(p.h); print("VORSCHAU NACHHER rot/grün",anteil(im)); bild(im,n+"-vorschau"); vorn(andere)
            for k,im in ansichten("Aegis").items(): print(k,"rot/grün",anteil(im)); bild(im,n+"-"+k)
            vorn(andere); F=film(lambda:u32.ShowWindowAsync(W.HWND(p.h),9),1.2); A=[(ms,*anteil(im)) for ms,im in ausschnitt(F,INNEN)]; print("WIEDERHERSTELLEN Bilder",len(F),"rot bei",[z for z in A if z[1]>1][:6],"Ende",A[-1])
            u32.ShowWindow(W.HWND(p.h),6); time.sleep(1.2); im=vorschau(p.h); print("NOCH EINMAL MINIMIERT rot/grün",anteil(im)); bild(im,n+"-danach")
        except Exception: import traceback; traceback.print_exc()
        finally:
            for q in(p,andere): q.kill()
        time.sleep(.5)
