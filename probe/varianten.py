import subprocess, sys, threading, time, ctypes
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
print("Schirm",schirm(),"Leiste",leiste()); bild(grab(schirm()),"schirm")
for v in sys.argv[1:]:
    print("=====",v,flush=True); andere=neu("Andere",v,60,60,300,200); p=neu("Aegisprobe",v,*w0); time.sleep(1.2)
    try:
        u32.SetForegroundWindow(W.HWND(p.h)); time.sleep(.4); print("offen rot/grün",anteil(grab(INNEN))); u32.ShowWindow(W.HWND(p.h),6); time.sleep(.8); u32.SetForegroundWindow(W.HWND(andere.h)); time.sleep(.5)
        print("Vorschau vorher rot/grün",anteil(vorschau(p.h))); u32.SetForegroundWindow(W.HWND(andere.h)); time.sleep(.4)
        vorn=u32.GetForegroundWindow(); L=leiste(); vor=grab(schirm()); F=film(lambda:(p.stdin.write("sperren\n"),p.stdin.flush()),1.2); p.fertig.wait(5)
        print("Sperren: Bilder",len(F),"rot/grün höchstens",[max(z) for z in zip(*[anteil(im) for _,im in ausschnitt(F,INNEN)])],"Vordergrund gleich",vorn==u32.GetForegroundWindow(),"minimiert",bool(u32.IsIconic(W.HWND(p.h))))
        basis=np.asarray(vor.crop(L)).astype(int); D=[(ms,round(float((abs(np.asarray(im)-basis).max(-1)>24).mean()*100),2)) for ms,im in ausschnitt(F,L)]; anders=[x for x in D if x[1]>.05]
        print("Taskleiste anders als vorher:",anders[:6],"…",anders[-2:],"am Ende",D[-1])
        if anders: m=max(D,key=lambda z:z[1])[0]; bild(vor.crop(L),v+"-leiste-vorher"); bild(next(im for ms,im in F if ms==m).crop(L),v+f"-leiste-{m}ms")
        im=vorschau(p.h); print("VORSCHAU NACHHER rot/grün",anteil(im)); bild(im,v+"-vorschau")
        u32.SetForegroundWindow(W.HWND(andere.h)); time.sleep(.3)
        for n,im in ansichten("Aegisprobe").items(): print(n,"rot/grün",anteil(im)); bild(im,v+"-"+n)
        u32.SetForegroundWindow(W.HWND(andere.h)); time.sleep(.3)
        F=film(lambda:u32.ShowWindowAsync(W.HWND(p.h),9),1.2); A=[(ms,*anteil(im)) for ms,im in ausschnitt(F,INNEN)]
        print("WIEDERHERSTELLEN Bilder",len(F),"rot bei",[z for z in A if z[1]>1][:6],"grün ab",next((z for z in A if z[2]>1),None),"Ende",A[-1])
        rot=[z[0] for z in A if z[1]>1]; rot and bild(next(im for ms,im in F if ms==rot[0]),v+f"-wieder-{rot[0]}ms"); print("vorn nach dem Wiederherstellen",u32.GetForegroundWindow()==p.h)
        # Win+D: Bringt ein zweites Win+D danach alles wieder zurück?
        win_d=lambda:(taste(0x5B),taste(0x44),taste(0x44,True),taste(0x5B,True),time.sleep(1.2)); q=neu("Aegisprobe",v,*w0); p.kill(); p=q; time.sleep(1); u32.SetForegroundWindow(W.HWND(andere.h)); time.sleep(.3)
        z=lambda:{n:(bool(u32.IsIconic(W.HWND(x.h))),win32gui.WindowFromPoint(m)==x.h) for n,x,m in(("aegis",p,(900,500)),("andere",andere,(100,240)))}
        a0=z(); win_d(); a1=z(); p.stdin.write("sperren\n"); p.stdin.flush(); p.fertig.wait(5); time.sleep(.5); a2=z(); win_d(); print("WIN+D (minimiert, zu sehen)",a0,a1,a2,z())
    except Exception as e: import traceback; traceback.print_exc()
    finally:
        for q in (p,andere): q.kill()
    time.sleep(.5)
