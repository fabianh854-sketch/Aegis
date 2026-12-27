# Updates mit langsamem und wackeligem Netz. Aegis bekommt per HTTPS_PROXY einen eigenen Zwischenrechner, der die
# verschlüsselten Bytes nur bremst, anhält oder abschneidet. ALT ist der geprüfte Stand, als 0.4.1 ausgegeben.
import json, os, shutil, socket, subprocess, threading, time
from drv import *
class Netz:
    def __init__(s):
        s.rate=0; s.halt=False; s.weg=False; s.schnitt=0; s.log=[]; s.offen=0
        s.srv=socket.create_server(("127.0.0.1",0)); s.port=s.srv.getsockname()[1]; threading.Thread(target=s.lauf,daemon=True).start()
    def lauf(s):
        while True: c,_=s.srv.accept(); threading.Thread(target=s.eine,args=(c,),daemon=True).start()
    def eine(s,c):
        if s.weg: c.close(); return
        z=None; s.offen+=1
        try:
            kopf=b""
            while b"\r\n\r\n" not in kopf: kopf+=c.recv(4096)
            host,port=kopf.split()[1].decode().split(":"); z=socket.create_connection((host,int(port)),20); c.sendall(b"HTTP/1.1 200 OK\r\n\r\n")
            e={"host":host,"n":0,"t":time.time()}; s.log.append(e); threading.Thread(target=s.hin,args=(c,z),daemon=True).start()
            while True:
                while s.halt: time.sleep(.05)
                d=z.recv(8192)
                if not d or s.weg: break
                c.sendall(d); e["n"]+=len(d)
                if s.rate: time.sleep(len(d)/s.rate)
                if s.schnitt and e["n"]>s.schnitt: e["ab"]=True; break
        except OSError: pass
        finally:
            s.offen-=1
            for x in (c,z):
                if x:
                    try: x.shutdown(2)  # sonst bleibt die Verbindung offen, solange hin() noch darauf wartet
                    except OSError: pass
                    x.close()
    def hin(s,c,z):
        try:
            while d:=c.recv(8192): z.sendall(d)
        except OSError: pass
        try: z.shutdown(1)
        except OSError: pass
    def gross(s): return [e for e in s.log if e["n"]>200_000 and e["host"]!="api.github.com"]  # die Release-Liste ist auch groß
    def neu(s): s.rate=0; s.halt=s.weg=False; s.schnitt=0; s.log=[]
N=Netz(); ENV={**os.environ,"HTTPS_PROXY":f"http://127.0.0.1:{N.port}"}; STAGE=LOCAL/"Aegis"/"update"; ECHT={n:rf"C:\oldrel\{n}" for n in("aegis.exe","aegis-updater.exe")}
def ist_neu(): return all(sha(DIR/n)==sha(p) for n,p in ECHT.items())
def lader(): return [(p.info["name"],p.pid) for p in psutil.process_iter(["name"]) if (p.info["name"] or "").lower() in("curl.exe","aegis-updater.exe")]
def curl_laedt():
    """curl lädt gerade eine große Datei."""
    return bool(procs("curl.exe")) and bool(N.gross()) and N.log[-1] is N.gross()[-1]
def start_netz(): subprocess.Popen([str(DIR/"aegis.exe")],env=ENV,cwd=str(DIR)); win(A,40)
def alter_stand():
    """Wieder die als 0.4.1 ausgegebene Fassung, ohne Reste."""
    wait(lambda: not lader(),30); [shutil.copy(ALT+"\\"+n,DIR/n) for n in ECHT]; (DATA/"update.json").unlink(missing_ok=True); shutil.rmtree(STAGE,ignore_errors=True)
def anfang(setup=None):
    wizard(setup or ALT+r"\setup.exe"); ok("Installation", has(S,"ist installiert",30)); wizard_end(); win(A,30); click(A,"Später",45,exact=True,ctype="Button"); find(A,"bestätigen",20)
    put(A,0,MASTER); put(A,1,MASTER); keyboard.send_keys("{ENTER}"); find(A,"PIN festlegen",60); put(A,0,PIN); put(A,1,PIN); keyboard.send_keys("{ENTER}"); has(A,"Neuer Eintrag",30); schliessen(); wait(lambda: not lader(),60)
def bereit(kbs):
    """Aegis hinter dem Zwischenrechner, entsperrt, Update angeboten. Ab hier gilt die Bremse."""
    N.neu(); start_netz(); click(A,"Später",45,exact=True,ctype="Button"); find(A,"Tresor entsperren",15); put(A,0,MASTER); keyboard.send_keys("{ENTER}"); ok("entsperrt", has(A,"Neuer Eintrag",30), alltext()[:300]); wait(lambda: not lader(),30); ok("Suche lief über den Zwischenrechner", len(N.log)>0, len(N.log)); N.log=[]; N.rate=kbs*1000
def karte(): click(A,"Updates: ",ctype="Button"); time.sleep(.8)
def x1_langsam():
    """10 MB mit 120 kB/s: Bis v0.4.6 endete das nach 60 Sekunden mit einem Fehler."""
    anfang(); bereit(120); pid=procs("aegis.exe")[0].pid; vor=sha(DIR/"aegis.exe"); karte(); click(A,"Jetzt aktualisieren",ctype="Button"); t=time.time()
    ok("Karte zeigt, dass geladen wird", has(A,"Update wird geladen",10) and has(A,"weiterarbeiten",5) and "Jetzt aktualisieren" not in alltext(), alltext()); shot("laedt-karte"); keyboard.send_keys("{ESC}"); time.sleep(.6)
    ok("Laden hat begonnen", wait(curl_laedt,60), N.log); click(A,"Neuer Eintrag",ctype="Button"); put(A,0,"Beim Laden"); put(A,2,SECRET); click(A,"Speichern",ctype="Button"); ok("Eintrag beim Laden angelegt", has(A,"Beim Laden",10)); shot("laedt-offen")
    ok("Symbol zeigt das Laden", find(A,"Updates: Update wird geladen…",5,exact=True,ctype="Button") is not None, alltext()); nav("lock"); time.sleep(1); ok("Sperren geht beim Laden", has(A,"Tresor entsperren",10), alltext()); put(A,0,PIN); keyboard.send_keys("{ENTER}"); ok("und wieder öffnen", has(A,"Beim Laden",20), alltext()[:300])
    ok("noch derselbe Prozess, nichts ersetzt", procs("aegis.exe")[0].pid==pid and sha(DIR/"aegis.exe")==vor and bool(lader()), lader())
    fertig=wait(lambda: "Updates: Update geladen" in alltext(),240); d=time.time()-t; ok("nach mehr als 60 Sekunden fertig geladen", fertig and d>65, f"{d:.0f} s, {N.log}"); shot("geladen")
    ok("je Datei nur eine Verbindung", len(N.gross())==2, N.log); time.sleep(6); ok("ohne offene Karte kein Neustart, nichts ersetzt", procs("aegis.exe")[0].pid==pid and sha(DIR/"aegis.exe")==vor)
    ok("geladene Dateien liegen geprüft bereit", {p.name:sha(p) for p in STAGE.iterdir()}=={n:sha(p) for n,p in ECHT.items()}); N.log=[]; karte(); shot("geladen-karte"); t=alltext(); ok("Karte bietet den Neustart an", "Jetzt neu starten" in t and "v@REL@" in t, t); click(A,"Jetzt neu starten",ctype="Button")
    ok("Dateien ersetzt", wait(ist_neu,60)); ok("App startet neu", wait(lambda: [p.pid for p in procs("aegis.exe")] not in([],[pid]),30)); ok("beim Neustart nichts Großes mehr geladen", not N.gross(), N.log); ok("Ordner aufgeräumt", not STAGE.exists()); ok("Apps-Eintrag @REL@", wait(lambda: reg()["DisplayVersion"]=="@REL@",20))
    N.rate=0; master_unlock(); ok("Tresor öffnet, Eintrag ist da", has(A,"Beim Laden",30), alltext()[:300])
def x2_schliessen_beim_laden():
    """Nach dem Schließen darf nichts weiterladen, sonst können Setup und Deinstallation den Updater nicht ersetzen."""
    alter_stand(); bereit(80); karte(); click(A,"Jetzt aktualisieren",ctype="Button"); ok("lädt", wait(curl_laedt,60), N.log); close_window(A); t=time.time()
    ok("Aegis zu, Updater und curl enden mit", wait(lambda: not procs("aegis.exe") and not lader(),8), lader()); print(f"nach {time.time()-t:.1f} s"); n=len(N.log); time.sleep(5); ok("danach lädt nichts mehr", len(N.log)==n and N.offen==0, (n,len(N.log),N.offen))
    ok("nur Geprüftes liegt bereit", not STAGE.exists() or all(sha(p)==sha(ECHT[p.name]) for p in STAGE.iterdir()), [p.name for p in STAGE.iterdir()] if STAGE.exists() else "kein Ordner"); ok("kein Fehler gemeldet", not json.loads((DATA/"update.json").read_text("utf-8")).get("during_install"), (DATA/"update.json").read_text("utf-8"))
    bereit(80); karte(); click(A,"Jetzt aktualisieren",ctype="Button"); wait(curl_laedt,60); close_window(A); wizard(NEU+r"\setup.exe",upd=True); ok("Setup direkt nach dem Schließen", has(S,"ist installiert",40), texts(S)[-6:]); shot("setup-danach"); ok("neue Dateien", all(sha(DIR/n)==sha(NEU+"\\"+n) for n in ECHT)); wizard_end(start=False)
def x3_deinstallieren_beim_laden():
    alter_stand(); bereit(80); karte(); click(A,"Jetzt aktualisieren",ctype="Button"); ok("lädt", wait(curl_laedt,60), N.log); subprocess.Popen(reg()["UninstallString"]); win(U,40); time.sleep(1); ok("Laden läuft noch", bool(lader())); win(A).set_focus(); time.sleep(.5); close_window(A); win(U).set_focus(); time.sleep(.5); click(U,"Deinstallieren",ctype="Button")
    ok("Deinstallation klappt im ersten Anlauf", has(U,"entfernt",30), texts(U)[-6:]); shot("entfernt"); click(U,"Schließen",ctype="Button"); ok("Programmordner weg", wait(lambda: not DIR.exists(),10), [p.name for p in DIR.iterdir()] if DIR.exists() else ""); ok("Tresor bleibt", (DATA/"vault.aegis").is_file())
def x4_ohne_netz():
    anfang(); bereit(0); N.weg=True; karte(); t=time.time(); click(A,"Jetzt aktualisieren",ctype="Button"); ok("ohne Netz endet es bald mit einer Meldung", wait(lambda: "Updates: Update fehlgeschlagen" in alltext(),60), alltext()); print(f"nach {time.time()-t:.1f} s",(DATA/"update.json").read_text("utf-8"))
    ok("Tresor bleibt offen", "Neuer Eintrag" in alltext(), alltext()[:300])
    if "Verstanden" not in alltext(): karte()
    shot("fehler"); click(A,"Verstanden",ctype="Button"); time.sleep(.5); N.weg=False; N.log=[]
    if "Jetzt aktualisieren" not in alltext(): karte()
    ok("danach wieder angeboten", "Jetzt aktualisieren" in alltext(), alltext()); keyboard.send_keys("{ESC}"); schliessen()
def x5_abrisse_und_stillstand():
    """Vom Startbildschirm aus: Jede Verbindung reißt nach 2 MB, einmal kommt über 60 Sekunden gar nichts."""
    wait(lambda: not lader(),30); (DATA/"update.json").unlink(missing_ok=True); N.neu(); start_netz(); find(A,"Jetzt aktualisieren",45); N.log=[]; N.schnitt=2_000_000; N.rate=400_000; pid=procs("aegis.exe")[0].pid; click(A,"Jetzt aktualisieren",ctype="Button"); t=time.time()
    ok("Startbildschirm zeigt das Laden", has(A,"Update wird geladen",10) and has(A,"Weiter zu Aegis",5), alltext()); shot("laedt-start"); ok("erster Abriss, dann geht es weiter", wait(lambda: len(N.gross())>=3,90), N.log)
    wait(curl_laedt,30); N.halt=True; h=time.time(); alt=[p.pid for p in procs("curl.exe")]; ok("Stillstand: curl gibt nach rund 60 Sekunden auf", bool(alt) and wait(lambda: not set(alt)&{p.pid for p in procs("curl.exe")},100) and time.time()-h>50, f"{time.time()-h:.0f} s"); N.halt=False
    ok("Dateien am Ende richtig ersetzt", wait(ist_neu,240), f"{time.time()-t:.0f} s"); ok("App startet von selbst neu", wait(lambda: [p.pid for p in procs("aegis.exe")] not in([],[pid]),30)); shot("neu-gestartet")
    summe=sum(e["n"] for e in N.gross()); soll=sum(os.path.getsize(p) for p in ECHT.values()); ok("fortgesetzt statt von vorn", soll<=summe<soll*1.35, f"{summe} von {soll} Bytes in {len(N.gross())} Verbindungen, {sum('ab' in e for e in N.log)} Abrisse"); N.neu(); master_unlock(); ok("Tresor öffnet", has(A,"Neuer Eintrag",30), alltext()[:300])
def x6_alter_updater():
    """Gegenprobe: Der echte alte Updater scheitert mit derselben Bremse."""
    anfang(r"C:\old\aegis-v0.4.4-setup.exe"); bereit(120); vor=sha(DIR/"aegis.exe"); karte(); click(A,"Jetzt aktualisieren",ctype="Button"); t=time.time(); ok("bis v0.4.6 kam nach 60 Sekunden ein Fehler", wait(lambda: json.loads((DATA/"update.json").read_text("utf-8")).get("status")=="error",200), (DATA/"update.json").read_text("utf-8")); print(f"nach {time.time()-t:.0f} s",N.log); ok("nichts ersetzt", sha(DIR/"aegis.exe")==vor)
def x7_junction():
    """Der Update-Ordner oder etwas darin ist eine Junction: Ihr Ziel darf nie geleert werden, das Update muss trotzdem klappen."""
    Z=Path(r"C:\t\fremd"); anfang()
    for wo in (STAGE, STAGE/"innen"):
        shutil.rmtree(Z,ignore_errors=True); (Z/"unter").mkdir(parents=True); (Z/"wichtig.txt").write_text("a"); (Z/"unter"/"auch.txt").write_text("b"); alter_stand(); wo.parent.mkdir(parents=True,exist_ok=True)
        subprocess.run(["cmd","/c","mklink","/J",str(wo),str(Z)],check=True); bereit(0); pid=procs("aegis.exe")[0].pid; karte(); click(A,"Jetzt aktualisieren",ctype="Button")
        ok(f"{wo.name}: Update klappt", wait(ist_neu,90), alltext()[:300]); ok(f"{wo.name}: Ziel der Junction unberührt", (Z/"wichtig.txt").is_file() and (Z/"unter"/"auch.txt").is_file() and len(list(Z.iterdir()))==2, [p.name for p in Z.rglob("*")])
        ok("App startet neu", wait(lambda: [p.pid for p in procs("aegis.exe")] not in([],[pid]),30)); win(A,30); time.sleep(3); schliessen()
TEILE={"netz":[x1_langsam],"netz2":[anfang,x2_schliessen_beim_laden,x3_deinstallieren_beim_laden],"netz3":[x4_ohne_netz,x5_abrisse_und_stillstand],"netz4":[x7_junction],"netzalt":[x6_alter_updater]}
