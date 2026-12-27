# PR 90: Ansicht „Über Aegis“ in der App und Lizenzseite im Installer.
import ctypes, subprocess, time
from pathlib import Path
SEITEN={"Lizenz von Aegis":"Apache License","Datenschutz":"Aegis sammelt nichts","Haftung":"Master-Passwort und PIN, mit Zusatznummer"}
def rad(t,x,y,n):
    """Erst hinfahren, dann raste für Raste rollen: Ohne Bild dazwischen weiß egui nicht, welche Fläche gemeint ist."""
    r=win(t).rectangle(); mouse.move(coords=(r.left+x,r.top+y)); time.sleep(.3)
    for _ in range(n): mouse.scroll(coords=(r.left+x,r.top+y), wheel_dist=-1); time.sleep(.05)
    time.sleep(1.2)
def runter(n=20): rad(A,450,350,n)
def zurueck(): click(A,"Zurück",ctype="Button"); time.sleep(.8)
def hin():
    nav("set"); time.sleep(1); runter(); click(A,"Über Aegis: Anzeigen",ctype="Button"); time.sleep(.8)
def u0_installer():
    subprocess.Popen([NEU+r"\setup.exe"]); win(S,40); t=time.time(); click(S,"Weiter",ctype="Button"); ok("Lizenzseite erscheint", has(S,"Ich akzeptiere",10)); print("LIZENZSEITE nach",round(time.time()-t,2),"s"); alle=" | ".join(texts(S))
    for w in ("Aegis © 2026 HVX","Apache License","IBM Plex Sans","Rust-Standardbibliothek","mslnk","The Chromium Authors","Yevhenii Reizner","FreeType"): ok(f"Installer nennt {w}", w in alle)
    shot("lizenz-oben")
    for k in range(3): rad(S,480,260,40); shot(f"lizenz-gerollt{k}")
    p=[x for x in psutil.process_iter() if x.name().lower()=="setup.exe"][0]; print("INSTALLER MB",p.memory_info().rss//2**20); p.kill(); time.sleep(2)
def u1_ansicht():
    hin(); a=alltext(); ok("Version und Urhebervermerk", "Aegis 0.4.8" in a and "© 2026 HVX · freie Software, kostenlos" in a, a[:300]); shot("ueber"); ok("kein Vorname zu sehen","fabian" not in a.lower())
    for name,text in SEITEN.items():
        click(A,f"{name}: Lesen",ctype="Button"); ok(f"{name} zeigt seinen Text", has(A,text,5), alltext()[:300]); shot(name.split()[0].lower()); zurueck(); ok(f"zurück von {name}", has(A,"Aegis 0.4.8",5))
def u2_bausteine():
    click(A,"Verwendete Bausteine: Lesen",ctype="Button"); time.sleep(1); shot("bausteine"); k=[n for c,n,_ in els(A) if c=="Button" and n.endswith(": Lizenztext")]; print("BAUSTEINE",len(k),k[:12]); ok("mehr als 100 Bausteine mit Lizenztext", len(k)>100, len(k))
    ak=" ".join(t for t in k if "accesskit" in t); ok("AccessKit steht in der Liste", "accesskit" in ak, ak)
    click(A,k[0],exact=True,ctype="Button"); time.sleep(1); zu=find(A,k[0].replace(": Lizenztext",": Schließen"),5); ok("Lizenztext klappt auf", zu is not None); oben=zu.rectangle().top-win(A).rectangle().top; ok("Name und „Schließen“ bleiben beim Aufklappen zu sehen", 100<oben<540, oben); shot("baustein-offen"); click(A,k[0].replace(": Lizenztext",": Schließen"),exact=True,ctype="Button"); time.sleep(1); ok("und wieder zu", has(A,k[0],5))
    runter(120); shot("bausteine-ende"); zurueck(); zurueck(); ok("wieder in den Einstellungen", has(A,"Über Aegis: Anzeigen",5)); shot("einstellungen-ende")
def u3_wechseln_und_sperren():
    hin(); nav("list"); ok("Seitenleiste führt zu den Einträgen", has(A,"Testkonto",5)); nav("set"); time.sleep(1); ok("Einstellungen statt „Über Aegis“", "freie Software, kostenlos" not in alltext())
    hin(); click(A,"Datenschutz: Lesen",ctype="Button"); r=win(A).rectangle(); blitzklick(r.left+28,r.top+87); time.sleep(1); ok("Lupe führt aus „Über Aegis“ zur Suche", len(edits(A))==1 and has(A,"Testkonto",5), alltext()[:300]); keyboard.send_keys("{ESC}"); time.sleep(.8)
    hin(); click(A,"Verwendete Bausteine: Lesen",ctype="Button"); time.sleep(.5); nav("lock"); ok("gesperrt", has(A,"Gib deine PIN ein",5)); shot("gesperrt"); ok("Ansicht ist beim Sperren weg", "Lizenztext" not in alltext() and "Bausteine" not in alltext()); pin(PIN); ok("nach dem Entsperren die Einträge", has(A,"Testkonto",20) and "Bausteine" not in alltext())
def u4_klick_ohne_bewegung():
    """Gegenprobe zum Ordnerdialog, vor der Installation: Reicht nach dem Abbrechen eine kleine Mausbewegung?"""
    auf(); durchsuchen(); ordnerdialog(None); r=find(S,"Durchsuchen",5,ctype="Button").rectangle(); mouse.move(coords=(r.left+20,r.top+15)); time.sleep(.3); durchsuchen(); ordnerdialog(None); weg()
