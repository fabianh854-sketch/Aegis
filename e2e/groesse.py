# Teil „groesse“: Fenster an Rand und Ecken ziehen, kleinste und größte Größe, Windows-Tasten, Sperren im großen Fenster.
# Noch nie auf Windows gelaufen. Einbau in full.py neben netz:
#   import groesse; groesse.__dict__.update({k:v for k,v in globals().items() if not k.startswith("__")}); PARTS["groesse"]=[m1_einrichten]+groesse.TEILE
# GROSS muss MAX_SIZE in crates/aegis-app/src/app/window_size.rs entsprechen.
import ctypes, time
import win32api, win32con, win32gui
from pywinauto import keyboard, mouse
KLEIN=(880,560); GROSS=(1280,800)
def bildschirm():
    # Der Testrechner startet mit 1024 × 768, da passt die größte Größe nicht hin.
    m=win32api.EnumDisplaySettings(None,win32con.ENUM_CURRENT_SETTINGS); m.PelsWidth,m.PelsHeight=1920,1080; m.Fields=win32con.DM_PELSWIDTH|win32con.DM_PELSHEIGHT
    print("Bildschirm umstellen:",win32api.ChangeDisplaySettings(m,0)); time.sleep(2); return win32api.GetSystemMetrics(0),win32api.GetSystemMetrics(1)
def h(): return win(A).handle
def rect(): return win32gui.GetWindowRect(h())
def groesse(): l,t,r,b=rect(); return r-l,b-t
def ziehe(x,y,dx,dy):
    mouse.move(coords=(x,y)); time.sleep(.3); mouse.press(coords=(x,y)); time.sleep(.3)
    for k in range(1,11): mouse.move(coords=(x+dx*k//10,y+dy*k//10)); time.sleep(.04)
    time.sleep(.2); mouse.release(coords=(x+dx,y+dy)); time.sleep(.6)
def ecke(o,u,dx,dy):
    """o: 0 links, 1 rechts, .5 Mitte; u: 0 oben, 1 unten, .5 Mitte."""
    l,t,r,b=rect(); p=lambda a,e,k: {0:a+2,1:e-3}.get(k,(a+e)//2); ziehe(p(l,r,o),p(t,b,u),dx,dy); return groesse()
def g1_ziehen():
    s=bildschirm(); ok("Bildschirm groß genug",s[0]>=1600 and s[1]>=1000,s); clear_front(); win32gui.SetWindowPos(h(),0,300,120,0,0,0x5); time.sleep(.5)
    ok("Start in der kleinsten Größe",groesse()==KLEIN,groesse())
    for n,a,erwartet in [("Ecke unten rechts",(1,1,100,60),(980,620)),("rechter Rand",(1,.5,50,0),(1030,620)),("unterer Rand",(.5,1,0,40),(1030,660)),("linker Rand",(0,.5,-50,0),(1080,660)),("oberer Rand",(.5,0,0,-40),(1080,700)),("Ecke oben links",(0,0,60,40),(1020,660)),("Ecke oben rechts",(1,0,-40,40),(980,620)),("Ecke unten links",(0,1,40,-30),(940,590))]:
        g=ecke(*a); ok(n,max(abs(g[0]-erwartet[0]),abs(g[1]-erwartet[1]))<=1,(g,erwartet))
    # Losgelassen wird dabei neben dem Fenster: Der nächste Zug muss trotzdem sofort gehen.
    ok("nicht größer als die größte Größe",ecke(1,1,700,350)==GROSS,groesse()); shot("groesste")
    g=ecke(1,1,-100,-50); ok("gleich danach wieder kleiner",abs(g[0]-GROSS[0]+100)<=1 and abs(g[1]-GROSS[1]+50)<=1,g)
    ok("nicht kleiner als die kleinste Größe",ecke(1,1,-900,-600)==KLEIN,groesse()); shot("kleinste")
def g2_windows_tasten():
    win32gui.SetForegroundWindow(h()); vor=groesse()
    for n,k in [("Win+Hoch","{VK_LWIN down}{UP}{VK_LWIN up}"),("Win+Links","{VK_LWIN down}{LEFT}{VK_LWIN up}")]:
        keyboard.send_keys(k); time.sleep(1.5); g=groesse(); shot(n); keyboard.send_keys("{ESC}"); print(n,vor,g)
        ok(n+": nie maximiert, nie außerhalb der Grenzen",win32gui.GetWindowPlacement(h())[1]!=win32con.SW_SHOWMAXIMIZED and all(a<=x<=b for a,x,b in zip(KLEIN,g,GROSS)),g)
    l,t,r,b=rect(); ziehe((l+r)//2,t+20,0,-(t+18)); shot("an-den-oberen-rand"); ok("an den oberen Bildschirmrand gezogen: nicht maximiert",win32gui.GetWindowPlacement(h())[1]!=win32con.SW_SHOWMAXIMIZED and groesse()[1]<=GROSS[1],groesse())
    win32gui.SetWindowPos(h(),0,300,120,0,0,0x5); time.sleep(.5)
def g3_sperren_gross():
    ecke(1,1,700,350); ok("groß",groesse()==GROSS,groesse()); nav("set"); time.sleep(1); shot("einstellungen-gross"); nav("list"); time.sleep(1); shot("eintraege-gross")
    click(A,"Details",ctype="Button"); time.sleep(1); shot("eintrag-gross"); click(A,"Zurück",ctype="Button"); time.sleep(1)
    w=h(); ctypes.windll.user32.ShowWindow(w,6); time.sleep(1.5); ctypes.windll.user32.ShowWindow(w,9); time.sleep(1.5); ok("nach dem Minimieren gleich groß",groesse()==GROSS,groesse())
    click(A,"Sperren",exact=True,ctype="Button"); ok("gesperrt",has(A,"Gib deine PIN ein",10)); shot("gesperrt-gross"); pin(PIN); ok("mit PIN wieder offen",has(A,"Einträge",20))
    r=win(A).rectangle(); press(r.right-23,r.top+20); ok("Schließen geht im großen Fenster",wait(lambda: not procs("aegis.exe"),15))
TEILE=[g1_ziehen,g2_windows_tasten,g3_sperren_gross]
