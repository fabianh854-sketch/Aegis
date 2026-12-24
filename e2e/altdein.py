# Alte Deinstallation (v0.3.6) bei jemandem, der seitdem nur aktualisiert hat. C:\\out\\rel ist der geprüfte Stand, ausgegeben als
# letztes Release: Nur dann bestätigt das echte Manifest „ist aktuell“, und der Updater lädt den echten Installer von GitHub.
import json, shutil, time
from drv import *
REL=r"C:\out\rel"; UN=DIR/"uninstall.exe"; UP=DIR/"aegis-updater.exe"; WEG=Path(r"C:\t\updater.weg")
def meldung():
    click(A,"Meldungen",exact=True,ctype="Button"); time.sleep(1); t=alltext(); shot("meldungen"); keyboard.send_keys("{ESC}"); time.sleep(.6); return "Deinstallation veraltet" in t
def a1_alte_deinstallation_warnt():
    """Ohne Updater kann nichts erneuert werden: Dann muss Aegis warnen."""
    schliessen(); wait(lambda: not procs("aegis-updater.exe"),30); shutil.copy(REL+r"\aegis.exe",DIR/"aegis.exe"); shutil.copy(REL+r"\aegis-updater.exe",WEG); UP.unlink()
    ok("uninstall.exe ist noch die alte", sha(UN)==sha(OLDSETUP)); start_app(); ok("Tresor öffnet nach dem Update", master_unlock(MASTER) and has(A,"Testkonto",20), alltext()[:300]); ok("ohne Zusatznummer keine Meldung", not meldung())
    panel("Einschalten"); ok("Warnung beim Einschalten", "Die Deinstallation auf diesem PC ist veraltet" in alltext(), alltext()[-500:]); shot("warnung"); nav("list"); z2_einschalten()
    schliessen(); start_app(); master_unlock(MASTER); has(A,"Testkonto",20); ok("Meldung nach dem Master-Passwort", meldung())
def a2_updater_erneuert_sie():
    schliessen(); shutil.copy(WEG,UP); soll=sha(r"C:\oldrel\aegis-v@REL@-setup.exe"); start_app(); t=time.time(); ok("Updater ersetzt uninstall.exe durch den echten Installer v@REL@", wait(lambda: sha(UN)==soll,150), f"{time.time()-t:.0f} s")
    ok("Updater ist fertig", wait(lambda: not procs("aegis-updater.exe"),30)); ok("keine Reste im Programmordner", sorted(p.name for p in DIR.iterdir())==["aegis-updater.exe","aegis.exe","uninstall.exe"], [p.name for p in DIR.iterdir()]); ok("aegis.exe und Updater unverändert", sha(DIR/"aegis.exe")==sha(REL+r"\aegis.exe") and sha(UP)==sha(WEG)); st=(DATA/"update.json").read_text("utf-8"); ok("Status ist aktuell", json.loads(st).get("status")=="none", st)
    master_unlock(MASTER); has(A,"Testkonto",20); ok("keine Meldung mehr", not meldung()); m=UN.stat().st_mtime_ns; schliessen(); start_app(); time.sleep(20); wait(lambda: not procs("aegis-updater.exe"),30); ok("die nächste Suche lädt nichts mehr", UN.stat().st_mtime_ns==m); master_unlock(MASTER); has(A,"Testkonto",20)
def a3_deinstallieren(): n3_deinstallieren_behaelt()
