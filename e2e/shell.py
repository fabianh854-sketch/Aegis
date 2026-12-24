# Zeigt, was Windows selbst von einem minimierten Fenster zeigt: Taskleiste, Alt+Tab, Win+Tab.
import base64, ctypes, io, time
from ctypes import wintypes as W
import win32con, win32gui, win32ui
from PIL import Image
u32=ctypes.windll.user32; u32.GetForegroundWindow.restype=ctypes.c_void_p; NR=0
def bild(im,name):
    global NR; NR+=1; o=io.BytesIO(); im.save(o,"JPEG",quality=80); x=base64.b64encode(o.getvalue()).decode()
    print(f"@@IMG {NR:03d}-{name}"); [print("@@B "+x[i:i+3000]) for i in range(0,len(x),3000)]; print("@@END",flush=True)
def grab(box):
    l,t,r,b=box; w,h=r-l,b-t; d=win32gui.GetDC(0); q=win32ui.CreateDCFromHandle(d); m=q.CreateCompatibleDC(); bm=win32ui.CreateBitmap(); bm.CreateCompatibleBitmap(q,w,h); m.SelectObject(bm); m.BitBlt((0,0),(w,h),q,(l,t),win32con.SRCCOPY)
    raw=bm.GetBitmapBits(True); win32gui.DeleteObject(bm.GetHandle()); m.DeleteDC(); q.DeleteDC(); win32gui.ReleaseDC(0,d); return Image.frombuffer("RGB",(w,h),raw,"raw","BGRX",0,1)
def schirm(): return (0,0,u32.GetSystemMetrics(0),u32.GetSystemMetrics(1))
def leiste(): h=u32.FindWindowW("Shell_TrayWnd",None); return win32gui.GetWindowRect(h) if h else None
def taste(v,hoch=False): u32.keybd_event(v,0,2 if hoch else 0,0)
def knopf(titel):
    """Mitte des Knopfs in der Taskleiste."""
    from pywinauto import Desktop
    h=u32.FindWindowW("Shell_TrayWnd",None); namen=[]
    for e in Desktop(backend="uia").window(handle=h).descendants(control_type="Button"):
        n=e.element_info.name or ""; namen.append(n)
        if n.startswith(titel): r=e.rectangle(); return ((r.left+r.right)//2,(r.top+r.bottom)//2)
    print("Knopf fehlt:",titel,namen); return None
def schliessen_vorschau():
    # Sie bleibt sonst stehen und liegt über den nächsten Bildern: auf eine leere Stelle des Desktops klicken.
    u32.SetCursorPos(schirm()[2]-40,40); time.sleep(.2); u32.mouse_event(2,0,0,0,0); time.sleep(.05); u32.mouse_event(4,0,0,0,0); time.sleep(1); u32.SetCursorPos(5,5); time.sleep(.3)
def ansichten(titel):
    """{Name: Bild} von Alt+Tab, Win+Tab und Taskleiste, wie sie der Nutzer sieht."""
    out={}
    taste(0x12); time.sleep(.05); taste(9); taste(9,True); time.sleep(1.2); out["alt-tab"]=grab(schirm()); taste(0x1B); taste(0x1B,True); taste(0x12,True); time.sleep(.6)
    taste(0x5B); taste(9); taste(9,True); taste(0x5B,True); time.sleep(2); out["win-tab"]=grab(schirm()); taste(0x1B); taste(0x1B,True); time.sleep(1)
    k=knopf(titel)
    if k: u32.SetCursorPos(k[0]-6,k[1]); time.sleep(.1); u32.mouse_event(1,3,0,0,0); time.sleep(.1); u32.mouse_event(1,3,0,0,0); time.sleep(1.6); out["taskleiste"]=grab(schirm())
    if k:  # auf dem Vorschaubild stehen bleiben: Windows zeigt dann das ganze Fenster an seinem Platz
        u32.SetCursorPos(k[0],leiste()[1]-80)
        for _ in range(3): u32.mouse_event(1,2,0,0,0); time.sleep(.1)
        time.sleep(2); out["grosse-vorschau"]=grab(schirm()); schliessen_vorschau()
    return out
