# Alte Deinstallation (v0.3.6) bei jemandem, der seitdem nur aktualisiert hat. C:\\out\\rel ist der geprüfte Stand, ausgegeben als
# letztes Release: Nur dann bestätigt das echte Manifest „ist aktuell“, und der Updater lädt den echten Installer von GitHub.
import json, shutil, subprocess, time
from drv import *
REL=r"C:\out\rel"; UN=DIR/"uninstall.exe"; UP=DIR/"aegis-updater.exe"; WEG=Path(r"C:\t\updater.weg")
def meldung():
    click(A,"Meldungen",exact=True,ctype="Button"); time.sleep(1); t=alltext(); shot("meldungen"); keyboard.send_keys("{ESC}"); time.sleep(.6); return "Die Deinstallation auf diesem PC ist veraltet" in t
def a1_alte_deinstallation_warnt():
    """Ohne Updater kann nichts erneuert werden: Dann muss Aegis warnen."""
    schliessen(); wait(lambda: not procs("aegis-updater.exe"),30); shutil.copy(REL+r"\aegis.exe",DIR/"aegis.exe"); shutil.copy(REL+r"\aegis-updater.exe",WEG); UP.unlink()
    ok("uninstall.exe ist noch die alte", sha(UN)==sha(OLDSETUP)); start_app(); ok("Rückfrage zum Stand des alten Tresors, dann öffnet er", oeffnen(MASTER) and has(A,"Testkonto",20), alltext()[:300]); ok("ohne Zusatznummer keine Meldung", not meldung())
    panel("Einschalten"); ok("Warnung beim Einschalten", "Die Deinstallation auf diesem PC ist veraltet" in alltext(), alltext()[-500:]); shot("warnung"); nav("list"); z2_einschalten()
    schliessen(); start_app(); master_unlock(MASTER); has(A,"Testkonto",20); ok("Meldung nach dem Master-Passwort", meldung())
def a2_updater_erneuert_sie():
    schliessen(); shutil.copy(WEG,UP); soll=sha(r"C:\oldrel\aegis-v@REL@-setup.exe"); start_app(); t=time.time(); ok("Updater ersetzt uninstall.exe durch den echten Installer v@REL@", wait(lambda: sha(UN)==soll,150), f"{time.time()-t:.0f} s")
    ok("Updater ist fertig", wait(lambda: not procs("aegis-updater.exe"),30)); ok("keine Reste im Programmordner", sorted(p.name for p in DIR.iterdir())==["aegis-updater.exe","aegis.exe","uninstall.exe"], [p.name for p in DIR.iterdir()]); ok("aegis.exe und Updater unverändert", sha(DIR/"aegis.exe")==sha(REL+r"\aegis.exe") and sha(UP)==sha(WEG)); st=(DATA/"update.json").read_text("utf-8"); ok("Status ist aktuell", json.loads(st).get("status")=="none", st)
    master_unlock(MASTER); has(A,"Testkonto",20); ok("keine Meldung mehr", not meldung()); m=UN.stat().st_mtime_ns; schliessen(); start_app(); time.sleep(20); wait(lambda: not procs("aegis-updater.exe"),30); ok("die nächste Suche lädt nichts mehr", UN.stat().st_mtime_ns==m); master_unlock(MASTER); has(A,"Testkonto",20)
def a3_deinstallieren(): n3_deinstallieren_behaelt()
def a4_deinstallieren_waehrend_des_ladens():
    """curl.exe wird beim Laden des Installers angehalten. So lange ist aegis-updater.exe in Benutzung."""
    schliessen(); wait(lambda: not procs("aegis-updater.exe"),30); shutil.copy(REL+r"\aegis.exe",DIR/"aegis.exe"); shutil.copy(WEG,UP); shutil.copy(OLDSETUP,UN); start_app(); c=[]
    # Nur neue Prozesse ansehen: Alle durchzugehen dauert so lange, dass ein schnelles Laden dazwischen schon fertig ist.
    alt=set(); t=time.time()
    while not c and time.time()-t<60:
        jetzt=set(psutil.pids())
        for i in jetzt-alt:
            try:
                p=psutil.Process(i); n=p.name().lower()
                if n in("curl.exe","aegis-updater.exe"): print("NEU",round(time.time()-t,2),n,[x[-60:] for x in p.cmdline()[-2:]])
                if p.name().lower()=="curl.exe" and p.cmdline()[-1].endswith("-setup.exe"): p.suspend(); c.append(p)
            except Exception: pass
        alt=jetzt
    print("LADEN nach",round(time.time()-t,1),"s angehalten",bool(c),"uninstall.exe noch alt",sha(UN)==sha(OLDSETUP),"Status",(DATA/"update.json").read_text("utf-8"))
    ok("Laden des Installers angehalten", bool(c)); schliessen(); tresor=sha(DATA/"vault.aegis"); subprocess.Popen(reg()["UninstallString"]); win(U,40); time.sleep(1); click(U,"Deinstallieren",ctype="Button")
    ok("Deinstallation meldet die Datei in Benutzung", has(U,"konnte nicht gelöscht werden",30), texts(U)[-6:]); shot("in-benutzung"); ok("Tresor unverändert", sha(DATA/"vault.aegis")==tresor)
    [p.resume() for p in c]; ok("Updater endet von selbst", wait(lambda: not procs("aegis-updater.exe"),90)); print("Programmordner danach:",[p.name for p in DIR.iterdir()] if DIR.exists() else "weg")
    click(U,"Erneut versuchen",ctype="Button"); b=find(U,"Deinstallieren",5,ctype="Button")
    if b: click_el(b)
    ok("zweiter Versuch räumt auf", has(U,"entfernt",30), texts(U)[-6:]); shot("entfernt"); click(U,"Schließen",ctype="Button"); ok("Programmordner weg", wait(lambda: not DIR.exists(),10), [p.name for p in DIR.iterdir()] if DIR.exists() else ""); ok("Tresor bleibt", sha(DATA/"vault.aegis")==tresor)
