# Das veröffentlichte v0.4.6 aktualisiert sich über das echte GitHub auf das veröffentlichte letzte Release.
import json
from drv import *
REAL=Path(r"C:\oldrel")
def e1_echtes_update():
    alt=sha(DIR/"aegis.exe"); ok("installiert ist nicht schon das letzte Release", alt!=sha(REAL/"aegis.exe")); tresor=sha(DATA/"vault.aegis"); pid=procs("aegis.exe")[0].pid
    N="Updates: Update auf v@REL@ verfügbar"; e=find(A,N,60,exact=True,ctype="Button"); st=DATA/"update.json"; print("Status:",st.read_text("utf-8") if st.exists() else "fehlt")
    ok("v0.4.6 bietet das echte v@REL@ an", e is not None, alltext()); shot("angebot"); click(A,N,exact=True,ctype="Button"); time.sleep(3); shot("karte")
    click(A,"Jetzt aktualisieren",ctype="Button"); t=time.time()
    ok("aegis.exe ist das veröffentlichte v@REL@", wait(lambda: sha(DIR/"aegis.exe")==sha(REAL/"aegis.exe"),150), f"{time.time()-t:.0f} s")
    ok("aegis-updater.exe ist das veröffentlichte v@REL@", wait(lambda: sha(DIR/"aegis-updater.exe")==sha(REAL/"aegis-updater.exe"),30))
    ok("Aegis startet von selbst neu", wait(lambda: len(procs("aegis.exe"))==1 and procs("aegis.exe")[0].pid!=pid,40))
    ok("Apps-Eintrag v@REL@", wait(lambda: reg()["DisplayVersion"]=="@REL@",20), reg()["DisplayVersion"])
    ok("Tresor unverändert", sha(DATA/"vault.aegis")==tresor); ok("keine Reste im Programmordner", wait(lambda: sorted(p.name for p in DIR.iterdir())==["aegis-updater.exe","aegis.exe","uninstall.exe"],20), [p.name for p in DIR.iterdir()])
def e2_danach_aktuell():
    schliessen(); wait(lambda: not procs("aegis-updater.exe"),30); st=DATA/"update.json"; st.unlink(missing_ok=True); subprocess.run([str(DIR/"aegis-updater.exe"),"--check"],timeout=90)
    s=json.loads(st.read_text("utf-8")); ok("v@REL@ prüft über GitHub und meldet aktuell", s.get("status")=="none", s)
