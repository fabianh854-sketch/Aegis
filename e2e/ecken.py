# Ecken des Fensters auf schwarzem und weißem Hintergrund, vergrößert. Mit „043“ am Ende das letzte Release als Gegenprobe.
import base64, io, subprocess, sys, time
from PIL import Image, ImageGrab
from drv import *
HINTER="import tkinter as t,sys; r=t.Tk(); r.title('Hintergrund'); r.overrideredirect(True); r.geometry('%dx%d+0+0'%(r.winfo_screenwidth(),r.winfo_screenheight())); r.configure(bg=sys.argv[1]); r.mainloop()"
def bild(name, im):
    b=io.BytesIO(); im.convert("RGB").save(b,"JPEG",quality=92); s=base64.b64encode(b.getvalue()).decode(); print("@@IMG ecken-"+name); [print("@@B "+s[i:i+3000]) for i in range(0,len(s),3000)]; print("@@END")
def ecken(titel, name):
    u=ctypes.windll.user32
    for farbe in("black","white"):
        p=subprocess.Popen([sys.executable,"-c",HINTER,farbe],creationflags=0x08000000); time.sleep(2.5); h=win(titel).handle
        u.SetWindowPos(ctypes.c_void_p(h),ctypes.c_void_p(-1),0,0,0,0,0x43); mouse.move(coords=(3,3)); time.sleep(1); r=win(titel).rectangle(); im=ImageGrab.grab().convert("RGB"); N=20; o=Image.new("RGB",(4*N*16+48,N*16),(255,0,255)); hell=[]
        flaeche=im.getpixel((r.left+N,r.top+4)); hinter=im.getpixel((max(r.left-3,0),r.top+60))
        for i,(x,y) in enumerate(((r.left,r.top),(r.right-N,r.top),(r.left,r.bottom-N),(r.right-N,r.bottom-N))):
            c=im.crop((x,y,x+N,y+N)); o.paste(c.resize((N*16,N*16),Image.NEAREST),(i*(N*16+16),0)); hell.append(max(max(q) for q in c.crop((0 if i%2==0 else N-9,0 if i<2 else N-9,9 if i%2==0 else N,9 if i<2 else N)).getdata()))
        bild(f"{name}-{farbe}",o); print("ECKEN",VERS,name,farbe,"Fläche",flaeche,"Hintergrund",hinter,"hellstes je Ecke",hell)
        if farbe=="black":
            bogen=max(hell)>max(flaeche)+6
            if VERS=="neu": ok(f"{name}: kein heller Bogen an den Ecken", hinter==(0,0,0) and not bogen, (flaeche,hinter,hell))
            else: ok(f"Gegenprobe {name}: bisher heller Bogen", bogen, (flaeche,hinter,hell))
        u.SetWindowPos(ctypes.c_void_p(h),ctypes.c_void_p(-2),0,0,0,0,0x43); p.kill(); p.wait()
def c1_app():
    nav("list"); time.sleep(1); ecken(A,"App")
def c2_installer():
    schliessen(); subprocess.Popen([OLDSETUP if VERS=="alt" else NEU+r"\setup.exe"]); win(S,40); time.sleep(2); ecken(S,"Installer"); close_window(S)
