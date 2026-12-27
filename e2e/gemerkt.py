# Teil „gemerkt“: Aegis startet in der zuletzt gezogenen Größe (window.json). Braucht groesse.py.
import ctypes, json, struct, time
from drv import DATA
import win32api, win32con, win32gui
WJ=DATA/"window.json"; u32=ctypes.windll.user32
def datei():
    try: d=json.loads(WJ.read_text("utf-8")); return round(d["width"]),round(d["height"])
    except FileNotFoundError: return None
def zu():
    win32gui.PostMessage(h(),win32con.WM_CLOSE,0,0); ok("Aegis beendet",wait(lambda: not procs("aegis.exe"),15)); wait(lambda: not procs("aegis-updater.exe"),30)
def auf(warte=4): start_app(); time.sleep(warte); clear_front(); return groesse()
def schirm(w,hh):
    m=win32api.EnumDisplaySettings(None,win32con.ENUM_CURRENT_SETTINGS); m.PelsWidth,m.PelsHeight=w,hh; m.Fields=win32con.DM_PELSWIDTH|win32con.DM_PELSHEIGHT
    r=win32api.ChangeDisplaySettings(m,0); time.sleep(3); print("Bildschirm",w,hh,"Ergebnis",r,"jetzt",win32api.GetSystemMetrics(0),win32api.GetSystemMetrics(1)); return (win32api.GetSystemMetrics(0),win32api.GetSystemMetrics(1))==(w,hh)
def flaeche(): return win32api.GetMonitorInfo(win32api.MonitorFromPoint((10,10),2))["Work"]
def drin(): l,t,r,b=rect(); a,o,c,d=flaeche(); return a<=l and o<=t and r<=c and b<=d
def h1_sofort_schliessen():
    ok("Bildschirm 1920 x 1080",schirm(1920,1080)); win32gui.SetWindowPos(h(),0,300,120,0,0,0x5); time.sleep(.5)
    ok("erster Start in der kleinsten Größe, ohne Datei",groesse()==KLEIN and datei() is None,(groesse(),datei()))
    g=ecke(1,1,220,140); zu(); ok("sofort nach dem Ziehen geschlossen: Größe steht in der Datei",datei()==g and g!=KLEIN,(datei(),g))
    n=auf(); shot("gemerkt"); ok("nächster Start in dieser Größe",n==g,(n,g)); ok("ganz auf dem Bildschirm",drin(),(rect(),flaeche()))
    m=WJ.stat().st_mtime_ns; zu(); ok("ohne Ziehen wird nichts geschrieben",WJ.stat().st_mtime_ns==m)
    ok("in der Datei stehen nur Breite und Höhe",sorted(json.loads(WJ.read_text("utf-8")))==["height","width"],WJ.read_text("utf-8"))
def h2_hart_beendet():
    auf(); win32gui.SetWindowPos(h(),0,200,80,0,0,0x5); time.sleep(.5); g=ecke(1,1,60,30); time.sleep(2.5); close_all(); ok("nach dem Ziehen hart beendet: trotzdem gemerkt",datei()==g,(datei(),g)); n=auf(); ok("Start danach in dieser Größe",n==g,(n,g))
    w=h(); m=WJ.read_bytes(); u32.ShowWindow(w,6); time.sleep(3); ok("Minimieren ändert die Datei nicht",WJ.read_bytes()==m); close_all(); ok("auch nicht nach dem Beenden",WJ.read_bytes()==m); n=auf(); ok("Größe nach dem Minimieren noch da",n==g,(n,g))
def h3_minimiert_gesperrt():
    skip_splash(); master_unlock(MASTER); has(A,"Einträge",20); m=WJ.read_bytes(); g=groesse(); click(A,"Sperren",exact=True,ctype="Button"); w=h(); u32.ShowWindow(w,6); time.sleep(3); u32.ShowWindow(w,9); time.sleep(2)
    ok("Sperren, minimieren und zurückholen: gleiche Größe und Datei",groesse()==g and WJ.read_bytes()==m,(groesse(),g,WJ.read_text())); zu()
def h4_kaputte_datei():
    for t,soll in [("{ kaputt",KLEIN),('{"width":5,"height":-1}',KLEIN),('{"width":99999,"height":99999}',GROSS)]:
        WJ.write_text(t,"utf-8"); n=auf(); ok(f"Datei {t}: Start mit {soll}",n==soll,n); ok("ganz auf dem Bildschirm",drin(),(rect(),flaeche())); zu()
def klein_mal(name,k=1):
    WJ.write_text('{"width":1280,"height":800}',"utf-8"); vor=WJ.read_bytes(); n=auf(6); shot(name); print(name,"Fenster",rect(),"Arbeitsfläche",flaeche(),"Skalierung",k)
    ok(f"{name}: Fenster ganz auf der Arbeitsfläche",drin(),(rect(),flaeche())); ok(f"{name}: verkleinert, nicht unter die kleinste Größe",n[0]>=KLEIN[0]*k-1 and n[1]>=KLEIN[1]*k-1 and n!=(GROSS[0]*k,GROSS[1]*k),n)
    ok(f"{name}: gemerkte Größe bleibt nach 6 Sekunden",WJ.read_bytes()==vor,WJ.read_text()); zu(); ok(f"{name}: und nach dem Schließen",WJ.read_bytes()==vor,WJ.read_text())
def h5_kleiner_bildschirm():
    ok("Bildschirm 1024 x 768",schirm(1024,768))
    for i in range(3): klein_mal(f"1024x768 ({i+1})")
    ok("Bildschirm wieder groß",schirm(1920,1080)); n=auf(); ok("auf dem großen Bildschirm wieder 1280 x 800",n==GROSS,n); zu()
def skaliere(stufe):
    """0=100, 1=125, 2=150 Prozent, sofort wirksam. None, wenn der Testrechner das nicht kann."""
    a,b=ctypes.c_uint32(),ctypes.c_uint32(); u32.GetDisplayConfigBufferSizes(2,ctypes.byref(a),ctypes.byref(b)); p=ctypes.create_string_buffer(72*a.value); m=ctypes.create_string_buffer(64*b.value)
    r=u32.QueryDisplayConfig(2,ctypes.byref(a),p,ctypes.byref(b),m,None)
    if r or not a.value: print("QueryDisplayConfig",r,a.value); return None
    quelle=p.raw[:12]; g=ctypes.create_string_buffer(struct.pack("<iI",-3,32)+quelle+bytes(12),32); r=u32.DisplayConfigGetDeviceInfo(g); kl,akt,gr=struct.unpack("<iii",g.raw[20:32]); print("Skalierung lesen",r,kl,akt,gr)
    if r or kl+stufe>gr: return None
    s=ctypes.create_string_buffer(struct.pack("<iI",-4,24)+quelle+struct.pack("<i",kl+stufe),24); r=u32.DisplayConfigSetDeviceInfo(s); time.sleep(4); u32.GetDpiForSystem(); print("Skalierung setzen",r); return r==0 or None
def h6_skalierung():
    if not skaliere(2): print("HINWEIS: 150 % geht auf dem Testrechner nicht, nicht geprüft"); return
    WJ.unlink(); n=auf(); d=u32.GetDpiForWindow(h()); print("DPI des Fensters",d,"Größe",n)
    if d!=144: print("HINWEIS: Fenster hat nicht 144 DPI, 150 % nicht geprüft"); zu(); skaliere(0); return
    ok("150 %: erster Start in der kleinsten Größe",n==(1320,840),n); win32gui.SetWindowPos(h(),0,100,40,0,0,0x5); time.sleep(.5); g=ecke(1,1,150,90); zu(); ok("150 %: gemerkt ohne Skalierung",datei()==(round(g[0]/1.5),round(g[1]/1.5)),(datei(),g))
    n=auf(); shot("150"); ok("150 %: nächster Start gleich groß",max(abs(n[0]-g[0]),abs(n[1]-g[1]))<=1,(n,g)); ok("150 %: auf der Arbeitsfläche",drin(),(rect(),flaeche())); f=WJ.read_bytes(); zu(); ok("150 %: ohne Ziehen wird nichts geschrieben",WJ.read_bytes()==f)
    klein_mal("150 Prozent, 1920x1080",1.5); skaliere(0)
TEILE=[h1_sofort_schliessen,h2_hart_beendet,h3_minimiert_gesperrt,h4_kaputte_datei,h5_kleiner_bildschirm,h6_skalierung]
