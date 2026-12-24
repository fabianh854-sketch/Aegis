# Ein kleines Fenster statt Aegis: rot mit Text = Geheimnis, grün = gesperrt. Befehle über stdin.
import ctypes, sys, threading, time
from ctypes import wintypes as W
u=ctypes.windll.user32; g=ctypes.windll.gdi32; d=ctypes.windll.dwmapi; k=ctypes.windll.kernel32
ctypes.windll.shcore.SetProcessDpiAwareness(2)
LR=ctypes.c_ssize_t; P=ctypes.WINFUNCTYPE(LR,W.HWND,W.UINT,W.WPARAM,W.LPARAM)
u.DefWindowProcW.argtypes=[W.HWND,W.UINT,W.WPARAM,W.LPARAM]; u.DefWindowProcW.restype=LR
u.CreateWindowExW.restype=W.HWND; u.CreateWindowExW.argtypes=[W.DWORD,W.LPCWSTR,W.LPCWSTR,W.DWORD]+[ctypes.c_int]*4+[W.HWND,W.HMENU,W.HINSTANCE,W.LPVOID]
u.BeginPaint.restype=W.HDC; u.BeginPaint.argtypes=[W.HWND,W.LPVOID]; u.EndPaint.argtypes=[W.HWND,W.LPVOID]; u.FillRect.argtypes=[W.HDC,W.LPVOID,W.HBRUSH]
g.CreateSolidBrush.restype=W.HBRUSH; g.DeleteObject.argtypes=[W.HGDIOBJ]; g.TextOutW.argtypes=[W.HDC,ctypes.c_int,ctypes.c_int,W.LPCWSTR,ctypes.c_int]
g.CreateDIBSection.restype=W.HBITMAP; g.CreateDIBSection.argtypes=[W.HDC,W.LPVOID,W.UINT,W.LPVOID,W.HANDLE,W.DWORD]
class WC(ctypes.Structure): _fields_=[("style",W.UINT),("proc",P),("a",ctypes.c_int),("b",ctypes.c_int),("inst",W.HINSTANCE),("icon",W.HICON),("cur",W.HANDLE),("bg",W.HBRUSH),("menu",W.LPCWSTR),("name",W.LPCWSTR)]
class BI(ctypes.Structure): _fields_=[("s",W.DWORD),("w",W.LONG),("h",W.LONG),("p",W.WORD),("bits",W.WORD),("c",W.DWORD),("i",W.DWORD),("x",W.LONG),("y",W.LONG),("u",W.DWORD),("m",W.DWORD),("pal",W.DWORD)]
titel,variante,x,y,w,h=sys.argv[1],sys.argv[2],*map(int,sys.argv[3:7]); geheim=titel!="Andere"; alt=False; log=lambda *a: print("  [fenster]",*a,flush=True)
def attr(n,v): v=ctypes.c_int(v); r=d.DwmSetWindowAttribute(W.HWND(hwnd),n,ctypes.byref(v),4); r and log("Attribut",n,"Fehler",hex(r&0xffffffff)); return r
def dib(bw,bh):
    b=BI(40,bw,-bh,1,32); p=ctypes.c_void_p(); m=g.CreateDIBSection(None,ctypes.byref(b),0,ctypes.byref(p),None,0); ctypes.memmove(p,bytes([40,160,40,255])*(bw*bh),bw*bh*4); return m
def proc(wnd,m,wp,lp):
    global alt
    if m==6 and wp&0xffff and variante.startswith('schirm') and variante!='schirm' and not geheim: attr(7,0); attr(10,0)
    if m==0x0F:
        ps=ctypes.create_string_buffer(96); dc=u.BeginPaint(wnd,ps); r=W.RECT(); u.GetClientRect(wnd,ctypes.byref(r))
        b=g.CreateSolidBrush(0xFFFFFF if titel=="Andere" else 0x2020E0 if geheim else 0x28A028); u.FillRect(dc,ctypes.byref(r),b); g.DeleteObject(b)
        t="Passwort: Geheim123" if geheim else "Gesperrt"; g.TextOutW(dc,60,60,t,len(t)); u.EndPaint(wnd,ps); return 0
    if m==0x13 and alt: log("WM_QUERYOPEN"); attr(13,1); u.SetTimer(W.HWND(wnd),7,60,None); alt=False; return 1
    if m==0x113 and wp==7: u.KillTimer(W.HWND(wnd),7); malen(); d.DwmFlush(); attr(13,0); attr(7,0); attr(10,0); return 0
    if m==0x323: log("Miniaturbild verlangt",lp>>16&0xffff,lp&0xffff)
    if m==0x326: log("Live-Vorschau verlangt")
    if variante=="iconicbild" and m==0x323:
        b=dib(min(lp>>16&0xffff,200),min(lp&0xffff,127)); log("gesetzt",hex(d.DwmSetIconicThumbnail(W.HWND(wnd),W.HBITMAP(b),0)&0xffffffff)); g.DeleteObject(b); return 0
    if variante=="iconicbild" and m==0x326:
        b=dib(w,h); log("gesetzt",hex(d.DwmSetIconicLivePreviewBitmap(W.HWND(wnd),W.HBITMAP(b),None,0)&0xffffffff)); g.DeleteObject(b); return 0
    if m==2: u.PostQuitMessage(0); return 0
    return u.DefWindowProcW(wnd,m,wp,lp)
def malen(): u.RedrawWindow(W.HWND(hwnd),None,None,0x105)
def sperren():
    global geheim,alt
    geheim=False; H=W.HWND(hwnd); log("minimiert:",bool(u.IsIconic(H)))
    if variante=="nichts": malen()
    elif variante=="verstecken": u.ShowWindow(H,0); u.ShowWindow(H,7)
    elif variante.startswith("iconic"): attr(7,1); attr(10,1); log("ungültig",d.DwmInvalidateIconicBitmaps(H)); alt=True
    elif variante.startswith("schirm"):  # wie "tarnen", davor die Vorschau verdecken
        q=lambda n: int.from_bytes(z[n:n+8],"little")
        if variante!="schirm": attr(7,1)
        if variante=="schirm-beide": attr(10,1)
        attr(3,1); attr(13,1); u.ShowWindow(H,4); malen()
        for i in range(3):
            z=ctypes.create_string_buffer(292); z[0:4]=(292).to_bytes(4,"little"); r=d.DwmGetCompositionTimingInfo(None,z); t=time.perf_counter(); f=d.DwmFlush(); log("Takt",hex(r&0xffffffff),"cRefresh",q(36),"qpcCompose",q(48),"cFrame",q(56),"DwmFlush",hex(f&0xffffffff),round((time.perf_counter()-t)*1000,1),"ms")
        u.ShowWindow(H,7); d.DwmFlush(); attr(13,0); attr(3,0)
    elif variante=="tarnen":
        attr(3,1); attr(13,1); u.ShowWindow(H,4); malen(); d.DwmFlush(); u.ShowWindow(H,7); d.DwmFlush(); attr(13,0); attr(3,0)
    elif variante=="tarnen50":  # wie in Aegis: dazwischen vergehen ein paar Bilder
        attr(3,1); attr(13,1); u.ShowWindow(H,4); malen(); time.sleep(.05); d.DwmFlush(); u.ShowWindow(H,7); d.DwmFlush(); attr(13,0); attr(3,0)
    elif variante=="durchsichtig":
        attr(3,1); s=u.GetWindowLongW(H,-20); u.SetWindowLongW(H,-20,s|0x80000); u.SetLayeredWindowAttributes(H,0,0,2); u.ShowWindow(H,4); malen(); d.DwmFlush(); u.ShowWindow(H,7); d.DwmFlush(); u.SetLayeredWindowAttributes(H,0,255,2); u.SetWindowLongW(H,-20,s); attr(3,0)
inst=k.GetModuleHandleW(None); c=WC(0,P(proc),0,0,None,None,None,None,None,"Probe"+titel); u.RegisterClassW(ctypes.byref(c))
hwnd=u.CreateWindowExW(0,"Probe"+titel,titel,0x00CF0000,x,y,w,h,None,None,None,None); u.ShowWindow(W.HWND(hwnd),1); print("HWND",hwnd,flush=True)
tid=k.GetCurrentThreadId()
def lesen():
    for z in sys.stdin: u.PostThreadMessageW(tid,0x8001 if z.strip()=="sperren" else 0x8002,0,0)
    u.PostThreadMessageW(tid,0x8002,0,0)
threading.Thread(target=lesen,daemon=True).start(); m=W.MSG()
while u.GetMessageW(ctypes.byref(m),None,0,0)>0:
    if not m.hWnd and m.message==0x8001: sperren(); print("FERTIG",flush=True)
    elif not m.hWnd and m.message==0x8002: break
    else: u.TranslateMessage(ctypes.byref(m)); u.DispatchMessageW(ctypes.byref(m))
