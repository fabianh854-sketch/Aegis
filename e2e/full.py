import traceback, json, re, win32clipboard, win32con, win32file, win32gui, win32process
from drv import *
NEU=r"C:\out\neu"; ALT=r"C:\out\alt"; PART=sys.argv[1]; OLDV={"von036":"0.3.6","von037":"0.3.7","von038":"0.3.8","von039":"0.3.9","von040":"0.4.0","von041":"0.4.1","von042":"0.4.2","von043":"0.4.3","von044":"0.4.4","von045":"0.4.5","von046":"0.4.6","von047":"0.4.7","altdein":"0.3.6","echt47":"0.4.7"}.get(PART,"@REL@"); OLDSETUP=rf"C:\old\aegis-v{OLDV}-setup.exe"; STATE=LOCAL/"Aegis"/"vault-state.dat"
S="Aegis Setup"; U="Aegis deinstallieren"; A="Aegis"
MASTER="Probe-Tresor-2026!"; WEAK="240812"; PIN="739164"; SECRET="Geheim-Wort-77x"
if PART=="altwort": MASTER="KlasseBurgerking123!"  # bis v0.4.7 erlaubt, muss weiter aufgehen
LOCK=LOCAL/"Aegis"/"running.lock"
def lock_text():
    f=win32file.CreateFile(str(LOCK),win32con.GENERIC_READ,7,None,win32con.OPEN_EXISTING,0,None)
    try: return win32file.ReadFile(f,99)[1].decode()
    finally: f.Close()
def windows_of(pid):
    r=[]; win32gui.EnumWindows(lambda h,_: r.append(h) if win32gui.IsWindowVisible(h) and win32process.GetWindowThreadProcessId(h)[1]==pid else None, None); return r
def dialog(pid):
    t=[]
    for h in windows_of(pid):
        try: win32gui.EnumChildWindows(h, lambda c,_: t.append(win32gui.GetWindowText(c)), None)
        except Exception: pass
        try: t+=[e.element_info.name or "" for e in Desktop(backend="uia").window(handle=h).descendants()]
        except Exception: pass
    return [x for x in t if x]
def schliesse_dialog(pid):
    for h in windows_of(pid):
        try: win32gui.PostMessage(h,win32con.WM_CLOSE,0,0)
        except Exception: pass
def section(f):
    print("\n=== "+f.__name__)
    try: f()
    except Exception as e:
        traceback.print_exc(); shot("err-"+f.__name__); ok(f.__name__+" ohne Abbruch", False, repr(e)); finish()
def close_all():
    for n in ("aegis.exe",):
        for p in procs(n):
            p.terminate(); p.wait(10)
def close_window(t):
    r=win(t).rectangle(); press(r.right-23,r.top+20); time.sleep(1)
def at(t,x,y):
    r=win(t).rectangle(); press(r.left+x,r.top+y); time.sleep(.7)
def scroll():
    r=win(A).rectangle(); mouse.move(coords=(r.left+400,r.top+350)); time.sleep(.3)
    for _ in range(4): mouse.scroll(coords=(r.left+400,r.top+350), wheel_dist=-1); time.sleep(.15)
    time.sleep(.8)
def nav(which): at(A,28,{"search":87,"list":133,"fav":179,"gen":225,"set":271,"lock":514}[which])
def toggle(label):
    e=find(A,label,15); r=win(A).rectangle()
    for _,n,x in els(A):  # ab 0.4.6 trägt auch der Schalter selbst den Namen
        if label in n and x.rectangle().left>r.right-120: click_el(x); time.sleep(.7); return
    y=(e.rectangle().top+e.rectangle().bottom)//2+(10 if label in("Automatisch sperren","Tresor nach 5","Zwischenablage nach") else 0)
    press(r.right-50,y); time.sleep(.7)
def wizard(exe, desktop=None, upd=False, start=True):
    subprocess.Popen([exe]); win(S,40)
    if desktop is None: desktop=False
    print(texts(S)[:5]); click(S,"Weiter",ctype="Button"); click(S,"Ich akzeptiere"); click(S,"Weiter",ctype="Button")
    if desktop: click(S,"Auf dem Desktop")
    shot("optionen"); click(S,"Aktualisieren" if upd else "Installieren",ctype="Button")
def wizard_end(start=True):
    if not start: click(S,"Aegis jetzt starten")
    shot("fertig"); click(S,"Fertigstellen",ctype="Button")
    return wait(lambda: not procs("setup.exe") and not procs(f"aegis-v{OLDV}-setup.exe") and not Desktop(backend="uia").windows(title=S),15)
def skip_splash():
    e=find(A,"berspringen",4)
    if e: 
        try: click_el(e)
        except Exception: pass
LNK=ROAM/r"Microsoft\Windows\Start Menu\Programs\Aegis.lnk"
DESK=Path(os.environ["USERPROFILE"])/"Desktop"/"Aegis.lnk"
def start_app():
    os.startfile(str(LNK)); win(A,40)
def master_unlock(pw=MASTER, slow=60):
    skip_splash(); find(A,"Tresor entsperren",15); put(A,0,pw); keyboard.send_keys("{ENTER}")
    return wait(lambda: any(x in " ".join(texts(A)) for x in("Einträge","PIN festlegen","alsch","Ist das dein Tresor","nicht angenommen")),slow)
def pin(p): put(A,0,p); keyboard.send_keys("{ENTER}")
def clip():
    win32clipboard.OpenClipboard()
    try: return win32clipboard.GetClipboardData(13) if win32clipboard.IsClipboardFormatAvailable(13) else None
    finally: win32clipboard.CloseClipboard()
def alltext(): return " | ".join(texts(A))

def schliessen(): close_window(A); wait(lambda: not procs("aegis.exe"),10); close_all()
def oeffnen(pw, pin=None):
    """Entsperrt mit dem Master-Passwort. Liefert, ob die Rückfrage zum Stand kam."""
    master_unlock(pw)
    if not find(A,"Ist das dein Tresor",2): return False
    shot("rueckfrage"); print("Rückfrage:", texts(A)[-5:])
    if edits(A): put(A,0,pin)
    click(A,"Ja, öffnen",ctype="Button"); return True
def s1_alte_version_mit_tresor():
    import shutil
    wizard(OLDSETUP, desktop=True); ok(f"echtes {OLDV} installiert", has(S,"ist installiert",30)); wizard_end(); win(A,30)
    # Dauert die Update-Suche länger als 8 Sekunden, zeigt der Startbildschirm kein Angebot mehr, nur das Symbol an der Seite.
    if PART not in("main","zusatz"):
        wait(lambda: find(A,"Später",1,ctype="Button") or find(A,"bestätigen",1),40)
        if find(A,"Später",2,ctype="Button"): click(A,"Später",5,ctype="Button")
    # Ohne Update-Angebot endet der Startbildschirm von selbst; ein später Klick auf „Überspringen“ träfe „Vorhandenen Tresor importieren“.
    find(A,"bestätigen",45)
    put(A,0,MASTER); put(A,1,MASTER); keyboard.send_keys("{ENTER}"); find(A,"PIN festlegen",60); put(A,0,PIN); put(A,1,PIN); keyboard.send_keys("{ENTER}")
    click(A,"Neuer Eintrag",30,ctype="Button"); put(A,0,"Testkonto"); put(A,1,"fabelwesen"); put(A,2,SECRET); put(A,3,"Notiz bleibt da"); click(A,"Speichern",ctype="Button")
    if find(A,"Abbrechen",3): click(A,"Abbrechen",5,ctype="Button")
    ok(f"{OLDV}: Eintrag gespeichert", has(A,"Testkonto") and (DATA/"vault.aegis").is_file()); shutil.copy(DATA/"vault.aegis", r"C:\t\alt.aegis")
def s4_update_waehrend_aegis_laeuft():
    before={p.name:sha(p) for p in DIR.iterdir()}
    wizard(NEU+r"\setup.exe", upd=True)
    e=has(S,"Aegis läuft gerade",30); shot("laeuft-noch"); ok("Installer meldet laufendes Aegis", e, texts(S)[-6:])
    ok("alle alten Dateien unverändert, keine Reste", before=={p.name:sha(p) for p in DIR.iterdir()})
    close_window(A); ok("App lässt sich schließen", wait(lambda: not procs("aegis.exe"),10)); close_all()
    click(S,"Zurück",ctype="Button"); click(S,"Aktualisieren",ctype="Button")
    ok("Update auf 0.4.8 gelungen", has(S,"0.4.8 ist installiert",30))
    ok("neue Dateien richtig", all(sha(DIR/n)==sha(Path(NEU)/n) for n in("aegis.exe","aegis-updater.exe")) and len(list(DIR.iterdir()))==3, [p.name for p in DIR.iterdir()])
    ok("Apps-Eintrag 0.4.8", reg()["DisplayVersion"]=="0.4.8")
    wizard_end()
def p1_erster_start():
    win(A,30); shot("start"); q=oeffnen(MASTER)
    if OLDV=="0.3.6": ok("0.4.8 fragt beim ersten Mal nach dem Tresor von 0.3.6", q)
    else: ok(f"0.4.8 öffnet den Tresor von {OLDV} ohne Rückfrage", not q)
    ok(f"Eintrag aus {OLDV} ist da, ohne PIN-Frage", has(A,"Testkonto",20) and "PIN" not in alltext(), alltext()); shot("liste"); ok("Stand gemerkt", STATE.is_file())
def p2_zweiter_start():
    schliessen(); start_app(); ok("zweiter Start ohne Rückfrage", not oeffnen(MASTER) and has(A,"Testkonto",20), alltext())
def s5_grundfunktionen():
    p1_erster_start()
    ok("Update-Prüfung gegen GitHub: aktuell", wait(lambda: json.loads((DATA/"update.json").read_text("utf-8")).get("status")=="none",30), (DATA/"update.json").read_text("utf-8"))
    ok("Symbol in der Seitenleiste meldet „aktuell“", find(A,"Updates: Aegis ist aktuell",20,exact=True,ctype="Button") is not None, alltext()); ok("„Aktuell“ steht nicht mehr in der Titelleiste", "Text:Aktuell" not in texts(A))
    e=find(A,"Updates: ",5,ctype="Button"); q=win(A).rectangle(); y=(e.rectangle().top+e.rectangle().bottom)//2-q.top; ok("Symbol steht über „Sperren“", abs(y-468)<=2, y)
    click(A,"Updates: ",ctype="Button"); time.sleep(.6); shot("update-karte"); t=alltext(); ok("Karte zeigt Version und letzte Prüfung", "Installiert ist v0.4.8" in t and "Zuletzt geprüft" in t and "Jetzt aktualisieren" not in t, t)
    keyboard.send_keys("{ESC}"); time.sleep(.8); ok("Esc schließt die Karte", "Zuletzt geprüft" not in alltext())
    click(A,"Details",ctype="Button"); click(A,"Anzeigen"); time.sleep(.5); shot("details")
    v=[e.iface_value.CurrentValue for e in edits(A)]; ok("Passwort und Notiz unverändert", SECRET in v and "Notiz bleibt da" in v and "fabelwesen" in v, v)
    click(A,"Benutzername kopieren",ctype="Button"); ok("Benutzername kopieren", wait(lambda: clip()=="fabelwesen",5)); shot("haken")
    click(A,"Passwort kopieren",ctype="Button"); ok("Kopieren legt Passwort in die Zwischenablage", wait(lambda: clip()==SECRET,5)); t=time.time()
    ok("Zwischenablage nach 30 s leer", wait(lambda: not clip(),45), f"{time.time()-t:.0f} s")
    click(A,"Zurück",ctype="Button"); ok("Zurück ohne Änderung schließt", has(A,"Details",5) and not find(A,"Speichern",1))
    click(A,"Details",ctype="Button"); put(A,1,"geaendert"); click(A,"Zurück",ctype="Button"); ok("Zurück verwirft keine Änderungen", has(A,"Änderungen verwerfen",5) and find(A,"Speichern",1) is not None); shot("verwerfen")
    click(A,"Änderungen verwerfen",ctype="Button"); ok("Verwerfen stellt den alten Stand her", has(A,"fabelwesen",5) and not find(A,"geaendert",1))
    click(A,"Neuer Eintrag",ctype="Button"); put(A,0,"Zweites"); put(A,2,"abc"); click(A,"Speichern",ctype="Button"); ok("zweiter Eintrag gespeichert", has(A,"Zweites"))
    rollen={nm:c for c,nm,e in els(A) if nm in("Suchen","Alle Einträge","Favoriten","Passwortgenerator","Einstellungen","Sperren","Seitenleiste ausklappen")}; ok("Knöpfe der Seitenleiste sind für Vorleseprogramme Schaltflächen", len(rollen)==7 and set(rollen.values())=={"Button"}, rollen)
    nav("search"); ok("Lupe in der Seitenleiste öffnet das Suchfeld", wait(lambda: edits(A),4)); time.sleep(1); ok("und es bleibt offen", len(edits(A))==1); keyboard.send_keys("testk"); time.sleep(1); ok("Suche über die Seitenleiste filtert", has(A,"Testkonto",3) and not find(A,"Zweites",1)); keyboard.send_keys("{ESC}"); time.sleep(.8)
    ok("Suchfeld ist zuerst zu", not edits(A)); click(A,"Suchen",exact=True,ctype="Button"); time.sleep(.5); keyboard.send_keys("testk"); time.sleep(1); ok("Suche filtert", has(A,"Testkonto",3) and not find(A,"Zweites",1)); shot("suche")
    keyboard.send_keys("{ESC}"); time.sleep(.8); ok("Esc schließt die Suche", not edits(A) and has(A,"Zweites",3))
    ds=[e for c,nm,e in els(A) if c=="Button" and nm=="Details"]; click_el(ds[-1]); click(A,"Löschen"); click(A,"Wirklich löschen"); ok("Eintrag löschen", not find(A,"Zweites",2) and has(A,"Testkonto",5))
    nav("gen"); shot("generator"); ok("Generator", has(A,"Neu erzeugen")); click(A,"Neu erzeugen"); click(A,"Kopieren"); g=clip(); ok("Generator kopiert ein langes Passwort", g and len(g)>=12, len(g or ""))
    nav("lock"); ok("Sperren zeigt PIN-Eingabe", has(A,"Gib deine PIN ein",5)); shot("gesperrt"); ok("gesperrt: nichts vom Tresor in der Oberfläche", "Testkonto" not in alltext())
    ok("Zwischenablage beim Sperren geleert", wait(lambda: not clip(),5))
    ok("Update-Symbol auch im Sperrbildschirm", find(A,"Updates: Aegis ist aktuell",5,exact=True) is not None, alltext())
    ok("Link heißt nur „PIN vergessen?“", find(A,"PIN vergessen?",3,exact=True) is not None, alltext()); click(A,"PIN vergessen?",exact=True); ok("Link führt zum Master-Passwort", has(A,"Zurück zur PIN-Eingabe",5), alltext()); click(A,"Zurück zur PIN-Eingabe"); has(A,"Gib deine PIN ein",5)
    pin(PIN); ok("PIN entsperrt", has(A,"Testkonto",20))
def s5a_favoriten():
    click(A,"Neuer Eintrag",ctype="Button"); put(A,0,"Nebenkonto"); put(A,2,"abc"); click(A,"Speichern",ctype="Button"); has(A,"Nebenkonto")
    nav("fav"); ok("Favoriten sind zuerst leer", has(A,"Noch keine Favoriten",5) and not find(A,"Testkonto",1)); shot("favoriten-leer")
    nav("list"); click(A,"Zu Favoriten hinzufügen",ctype="Button"); ok("Stern meldet Erfolg", has(A,"Aus Favoriten entfernen",5)); shot("stern")
    nav("fav"); ok("nur der Favorit steht unter Favoriten", has(A,"Testkonto",5) and not find(A,"Nebenkonto",1), alltext()); shot("favoriten")
    schliessen(); start_app(); master_unlock(); nav("fav"); ok("Favorit bleibt nach Neustart", has(A,"Testkonto",5) and not find(A,"Nebenkonto",1), alltext())
    click(A,"Aus Favoriten entfernen",ctype="Button"); ok("Stern lässt sich entfernen", has(A,"Noch keine Favoriten",5))
    nav("list"); ds=[e for c,nm,e in els(A) if c=="Button" and nm=="Details"]; click_el(ds[-1]); click(A,"Löschen"); click(A,"Wirklich löschen"); ok("Nebenkonto gelöscht", not find(A,"Nebenkonto",2) and has(A,"Testkonto",5))
def s5b_alte_datei():
    import shutil
    shutil.copy(DATA/"vault.aegis", r"C:\t\kopie.aegis"); schliessen()
    shutil.copy(r"C:\t\alt.aegis", DATA/"vault.aegis"); start_app(); master_unlock(); shot("abgelehnt")
    ok("ältere Tresordatei wird abgelehnt", "nicht angenommen" in alltext() and not find(A,"Testkonto",1), alltext()); schliessen()
    shutil.copy(r"C:\t\kopie.aegis", DATA/"vault.aegis"); start_app(); ok("aktuelle Datei öffnet ohne Rückfrage", not oeffnen(MASTER) and has(A,"Testkonto",20), alltext())
def s5c_backup_wiederherstellen():
    click(A,"Neuer Eintrag",ctype="Button"); put(A,0,"Drittes"); put(A,2,"xyz"); click(A,"Speichern",ctype="Button"); ok("weiterer Eintrag", has(A,"Drittes"))
    schliessen(); start_app(); skip_splash(); click(A,"Backup wiederherstellen"); shot("backup-form")
    click(A,"Andere Datei",ctype="Button"); waehle(r"C:\t\kopie.aegis")
    ok("Dateidialog: Datei gewählt", has(A,"kopie.aegis",5), alltext())
    put(A,0,MASTER); put(A,1,"840217"); click(A,"Backup prüfen",ctype="Button"); ok("falsche PIN wird abgelehnt", has(A,"Falsche PIN",30), alltext())
    if not (edits(A)[0].iface_value.CurrentValue or ""): put(A,0,MASTER)
    put(A,1,PIN); click(A,"Backup prüfen",ctype="Button"); ok("Stand wird gezeigt", has(A,"Dieses Backup nehmen",30), alltext()); shot("backup-stand")
    click(A,"Wiederherstellen",exact=True,ctype="Button")
    ok("Backup ist der Tresor", has(A,"Testkonto",20) and not find(A,"Drittes",1), alltext()); ok("ersetzte Datei bleibt", (DATA/"vault.aegis.old").is_file())
def s5d_stand_fehlt():
    schliessen(); STATE.unlink(); start_app(); master_unlock(); shot("stand-fehlt")
    ok("ohne gemerkten Stand: Rückfrage mit PIN", has(A,"Ist das dein Tresor",5) and len(edits(A))==1, alltext())
    put(A,0,"840217"); click(A,"Ja, öffnen",ctype="Button"); ok("falsche PIN öffnet nicht", has(A,"Falsche PIN",10))
    put(A,0,PIN); click(A,"Ja, öffnen",ctype="Button"); ok("mit PIN geöffnet", has(A,"Testkonto",20)); ok("Stand wieder gemerkt", STATE.is_file())
def s5e_pin_vergessen():
    global PIN
    n="917305284617"; nav("set"); scroll(); click(A,"PIN ändern",ctype="Button"); time.sleep(1.5); ok("auch hier nur „PIN vergessen?“", find(A,"PIN vergessen?",5,exact=True) is not None); click(A,"PIN vergessen?",exact=True); shot("pin-vergessen")
    put(A,0,"falsch"); put(A,1,n); put(A,2,n); click(A,"Speichern",ctype="Button"); ok("falsches Master-Passwort setzt keine PIN", has(A,"Falsches Master-Passwort",15), alltext()[:300])
    put(A,0,MASTER); click(A,"Speichern",ctype="Button"); ok("neue PIN gesetzt", has(A,"PIN geändert",15), alltext()[:300]); time.sleep(4)
    nav("lock"); has(A,"Gib deine PIN ein",5); pin(PIN); ok("vergessene PIN gilt nicht mehr", has(A,"Falsche PIN",15)); pin(n); ok("neue PIN entsperrt", wait(lambda: "Gib deine PIN ein" not in alltext(),15)); PIN=n; nav("list")
def s6_pin_sperre():
    nav("lock"); has(A,"Gib deine PIN ein",5); keyboard.send_keys(PIN); time.sleep(2); ok("PIN allein öffnet nicht, erst Enter", "Gib deine PIN ein" in alltext()); pin("4829"); ok("zu kurze PIN: Hinweis statt Fehlversuch", has(A,"Eine PIN hat 6 bis 12 Ziffern",5), alltext()); shot("pin-zu-kurz")
    for i in range(5):
        if i==4: ok("nach 4 falschen PINs noch keine Wartezeit", find(A,"Entsperren",3,exact=True,ctype="Button") is not None, alltext())
        pin("8402%d7"%i); wait(lambda: "alsch" in alltext() or "arte" in alltext(),20); time.sleep(1.5); print(i+1, [t for t in texts(A)][-4:])
    shot("pin-wartezeit"); t=time.time()
    ok("nach 5 falschen PINs Wartezeit", not find(A,"Entsperren",1,exact=True,ctype="Button"), alltext())
    keyboard.send_keys(PIN+"{ENTER}"); time.sleep(3); ok("während der Wartezeit hilft auch die richtige PIN nicht", not find(A,"Testkonto",1))
    ok("Wartezeit endet nach etwa 60 s", wait(lambda: find(A,"Entsperren",.5,exact=True,ctype="Button"),80), f"{time.time()-t:.0f} s")
    pin(PIN); ok("danach entsperrt die richtige PIN", has(A,"Testkonto",20))
def offen():
    """Ist der Tresor offen? Aus dem Arbeitsspeicher gelesen: Seit egui 0.34 wird ein minimiertes Fenster nicht gezeichnet, UI Automation sieht dort nur den alten Stand."""
    return bool(scan({"eintrag":SECRET.encode()})[0])
def zurueck(h,name):
    ctypes.windll.user32.ShowWindow(h,9); time.sleep(.05); shot(name,sofort=True); time.sleep(1)
def s7_auto_sperre_minimiert():
    h=win(A).handle; ctypes.windll.user32.ShowWindow(h,6); t=time.time(); time.sleep(285)
    ok("nach 4:45 noch offen", offen()); 
    ok("sperrt minimiert nach 5 min", wait(lambda: not offen(),40), f"{time.time()-t:.0f} s, minimiert={bool(ctypes.windll.user32.IsIconic(h))}")
    zurueck(h,"wieder-da"); shot("auto-gesperrt"); ok("Hinweis Automatisch gesperrt", has(A,"Automatisch gesperrt",3)); pin(PIN); ok("danach entsperrt die PIN", has(A,"Testkonto",20))
def s7a_sperrzeit_eine_minute():
    st=DATA/"settings.json"; stufe=lambda: json.loads(st.read_text("utf-8")).get("auto_lock_minutes") if st.is_file() else None
    nav("set"); time.sleep(.6); shot("sperrzeit"); ok("Standard sind 5 Minuten, ohne „Übernehmen“", has(A,"Nach 5 Minuten Inaktivität",5) and not find(A,"Übernehmen",1), alltext())
    ok("alle fünf Zeiten sind da", all(any(nm==f"Nach {k} Minute{'' if k==1 else 'n'} sperren" for c,nm,e in els(A)) for k in(1,3,5,7,10)), alltext())
    click(A,"Nach 1 Minute sperren",exact=True); time.sleep(.6); shot("sperrzeit-gewaehlt"); ok("Klick wählt nur vor", has(A,"Übernehmen",3) and has(A,"Nach 5 Minuten Inaktivität",1) and stufe() in(None,5), (stufe(),alltext()))
    nav("list"); nav("set"); ok("Seitenwechsel verwirft die Vorauswahl", not find(A,"Übernehmen",1.5) and has(A,"Nach 5 Minuten Inaktivität",2))
    click(A,"Nach 1 Minute sperren",exact=True); click(A,"Übernehmen",ctype="Button"); ok("nach „Übernehmen“ gilt 1 Minute", has(A,"Nach 1 Minute Inaktivität",5) and stufe()==1, (stufe(),alltext())); shot("sperrzeit-uebernommen")
    schliessen(); start_app(); master_unlock(); has(A,"Testkonto",20); nav("set"); ok("1 Minute gilt nach dem Neustart weiter", has(A,"Nach 1 Minute Inaktivität",5), alltext()); nav("list")
    h=win(A).handle; ctypes.windll.user32.ShowWindow(h,6); t=time.time(); time.sleep(45)
    ok("nach 45 s noch offen", offen())
    ok("sperrt minimiert nach 1 Minute", wait(lambda: not offen(),25) and time.time()-t<66, f"{time.time()-t:.0f} s, minimiert={bool(ctypes.windll.user32.IsIconic(h))}")
    zurueck(h,"wieder-da-1min"); ok("Hinweis nach 1 Minute", has(A,"Automatisch gesperrt",3)); pin(PIN); ok("PIN entsperrt danach", has(A,"Testkonto",20))
WEISS="import tkinter as t; r=t.Tk(); r.title('Deckel'); r.configure(bg='white'); r.attributes('-fullscreen',True,'-topmost',{}); r.mainloop()"
def l11_offener_eintrag(arten=("minimiert","verdeckt")):
    """Sperrzeit 1 Minute. Eintrag offen, Passwort sichtbar: Nach dem Sperren darf nichts davon übrig sein, bevor das Fenster wieder zu sehen ist.
    Die UTF-16-Kopie wird nur gemessen: Sie entsteht, wenn ein Programm wie dieses das Fenster über UI Automation mitliest."""
    N={"utf8":SECRET.encode()}; U={"utf16":SECRET.encode("utf-16le")}
    for art in arten:
        nav("list"); click(A,"Details",ctype="Button"); print("OFFEN",VERS,art,"UTF-16 vor dem Anzeigen",len(scan(U)[0].get("utf16",[]))); click(A,"Anzeigen",exact=True,ctype="Button"); time.sleep(.7); shot("eintrag-offen"); print("OFFEN",VERS,art,"UTF-16 nach dem Anzeigen",len(scan(U)[0].get("utf16",[])))
        h=win(A).handle; t0=time.time(); d=None
        if art=="minimiert": ctypes.windll.user32.ShowWindow(h,6)
        else: d=subprocess.Popen([sys.executable,"-c",WEISS.format(True)])
        time.sleep(45); ok(f"{art}, Eintrag offen: nach 45 s noch offen", offen()); weg=wait(lambda: not scan(N)[0],30); dt=time.time()-t0; time.sleep(1); hits,info=scan(N); u,_=scan(U); print("OFFEN",VERS,art,"UTF-16 nach dem Sperren",u)
        ok(f"{art}, Eintrag offen: nach 1 Minute kein Passwort mehr im Speicher, Fenster noch unsichtbar", weg and not hits and dt<72 and bool(d or win32gui.IsIconic(h)), (f"{dt:.0f} s",info,hits))
        if d: d.kill(); time.sleep(.05); shot("aufgedeckt-eintrag",sofort=True); time.sleep(1)
        else: zurueck(h,"wieder-da-eintrag")
        ok(f"{art}, Eintrag offen: danach gesperrt", has(A,"Gib deine PIN ein",5), alltext())
        if art=="minimiert" and VERS=="neu":
            f=edits(A)[0]
            try: f.iface_value.SetValue("123456789"); time.sleep(1); print("SetValue angenommen")
            except Exception as e: print("SetValue abgelehnt:",type(e).__name__)
            ok("SetValue trägt nichts in das PIN-Feld ein", not (edits(A)[0].iface_value.CurrentValue or "") and "Gib deine PIN ein" in alltext(), edits(A)[0].iface_value.CurrentValue)
        pin(PIN); ok(f"{art}, Eintrag offen: PIN entsperrt", has(A,"Testkonto",20)); time.sleep(1)
    if VERS!="neu": return
    nav("search")
    if not wait(lambda: edits(A),4): print("Klick auf die Suche kam nicht an, noch einmal"); nav("search"); wait(lambda: edits(A),4)
    f=edits(A)[0]
    try: f.iface_value.SetValue("fremder text"); time.sleep(1)
    except Exception as e: print("SetValue abgelehnt:",type(e).__name__)
    ok("SetValue trägt nichts in die Suche ein", not (edits(A)[0].iface_value.CurrentValue or "") and has(A,"Testkonto",3), edits(A)[0].iface_value.CurrentValue)
    click_el(edits(A)[0]); keyboard.send_keys("Testk"); time.sleep(.7); ok("Gegenprobe: Tippen kommt an", edits(A)[0].iface_value.CurrentValue=="Testk", edits(A)[0].iface_value.CurrentValue); keyboard.send_keys("{ESC}"); time.sleep(.7)
def o0_vorbereiten():
    """Danach misst ohneuia.py in einem eigenen Prozess weiter."""
    eine_minute(); schliessen()
def l11_oft():
    eine_minute(); l11_offener_eintrag(("minimiert","minimiert","minimiert","verdeckt"))
def rand(titel,name):
    """Vor weißem Hintergrund: Außerhalb der runden Ecken muss alles weiß bleiben, kein Schatten und keine Linie."""
    h=win(titel).handle; d=subprocess.Popen([sys.executable,"-c",WEISS.format(False)]); time.sleep(4); win32gui.SetWindowPos(h,-1,0,0,0,0,3); time.sleep(1); l,t,r,b=win32gui.GetWindowRect(h); m=24
    im=ImageGrab.grab(all_screens=True).convert("RGB").crop((l-m,t-m,r+m,b+m)); win32gui.SetWindowPos(h,-2,0,0,0,0,3); d.kill(); time.sleep(.5)
    o=io.BytesIO(); im.save(o,"JPEG",quality=92); x=base64.b64encode(o.getvalue()).decode(); global RAND; RAND+=1; print(f"@@IMG 9{RAND}-rand-{name}"); [print("@@B "+x[i:i+3000]) for i in range(0,len(x),3000)]; print("@@END")
    w,hh=im.size; px=im.load(); SW,SH=[ctypes.windll.user32.GetSystemMetrics(k) for k in(0,1)]; aus=[(i,j,px[i,j]) for i in range(w) for j in range(hh) if (i<m-1 or j<m-1 or i>w-m or j>hh-m) and 0<=l-m+i<SW and 0<=t-m+j<SH and min(px[i,j])<250]
    ecke=[px[m+1,m+1],px[w-m-2,m+1],px[m+1,hh-m-2],px[w-m-2,hh-m-2]]; ok(f"{name}: kein Schatten und keine Linie um das Fenster", not aus, (len(aus),aus[:4])); ok(f"{name}: Ecken sind rund, dahinter ist es weiß", all(min(c)>200 for c in ecke), ecke)
RAND=0
def r1_rand():
    rand(A,"Aegis"); schliessen(); subprocess.Popen([NEU+r"\setup.exe"]); win(S,40); time.sleep(2); rand(S,"Installer"); close_window(S); ok("Installer lässt sich schließen", wait(lambda: not procs("setup.exe"),10))
def l10_verdeckt_und_minimiert():
    """Zeit läuft auch ohne Zeichnen weiter. Sperrzeit ist hier noch 1 Minute."""
    nav("list"); time.sleep(.5); deckel=subprocess.Popen([sys.executable,"-c","import tkinter as t; r=t.Tk(); r.title('Deckel'); r.attributes('-fullscreen',True,'-topmost',True); r.mainloop()"]); t0=time.time(); time.sleep(5); shot("verdeckt",sofort=True); time.sleep(40)
    ok("ganz verdeckt: nach 45 s noch offen", offen()); ok("ganz verdeckt: sperrt nach 1 Minute", wait(lambda: not offen(),25) and time.time()-t0<70, f"{time.time()-t0:.0f} s"); deckel.kill(); time.sleep(.05); shot("aufgedeckt",sofort=True); time.sleep(1); ok("Hinweis nach dem Aufdecken", has(A,"Automatisch gesperrt",3), alltext()); pin(PIN); ok("PIN entsperrt nach dem Aufdecken", has(A,"Testkonto",20))
    click(A,"Details",ctype="Button"); click(A,"Passwort kopieren",ctype="Button"); da=wait(lambda: clip()==SECRET,5); t0=time.time(); h=win(A).handle; ctypes.windll.user32.ShowWindow(h,6); time.sleep(20); ok("minimiert: nach 20 s noch in der Zwischenablage", da and clip()==SECRET)
    ok("minimiert: nach 30 s geleert", wait(lambda: not clip(),20) and time.time()-t0<40, f"{time.time()-t0:.0f} s"); zurueck(h,"nach-dem-leeren"); click(A,"Zurück",5,ctype="Button"); has(A,"Testkonto",5)
def s8_neustart_und_einstellungen():
    nav("set"); r=win(A).rectangle(); mouse.scroll(coords=(r.left+400,r.top+350), wheel_dist=20); time.sleep(1); shot("einstellungen"); toggle("Tresor nach 5"); shot("warnung"); ok("Warnung vor dem Einschalten", has(A,"Alle Passwörter gehen dabei verloren",5)); click(A,"Löschen einschalten")
    st=DATA/"settings.json"; ok("Einstellung gespeichert", '"delete_vault_after_failures": true' in st.read_text() or '"delete_vault_after_failures":true' in st.read_text(), st.read_text())
    click(A,"Master-Passwort ändern",ctype="Button"); N="Neues-Probe-Wort-9!"; time.sleep(1); shot("formular"); r=win(A).rectangle(); b=[e.rectangle() for e in edits(A)]+[find(A,"Speichern",5,ctype="Button").rectangle()]; ok("Formular rollt von selbst ganz ins Bild", all(x.top>=r.top+110 and x.bottom<=r.bottom for x in b), [(x.top-r.top,x.bottom-r.top) for x in b]); put(A,0,MASTER); put(A,1,N); put(A,2,N); click(A,"Speichern",ctype="Button"); ok("Meldung zum neuen Master-Passwort", has(A,"geändert",15), alltext()[:300]); shot("master-geaendert")
    click(A,"PIN ändern",ctype="Button"); time.sleep(1); shot("pin-formular"); put(A,0,PIN); put(A,1,"604913"); put(A,2,"604913"); click(A,"Speichern",ctype="Button"); ok("PIN geändert", has(A,"PIN geändert",10), alltext()[:300]); time.sleep(4)
    nav("lock"); has(A,"Gib deine PIN ein",5); pin(PIN); ok("alte PIN gilt nicht mehr", has(A,"Falsche PIN",15)); pin("604913"); ok("neue PIN entsperrt", wait(lambda: "Gib deine PIN ein" not in alltext(),15))
    close_window(A); wait(lambda: not procs("aegis.exe"),10); start_app()
    ok("altes Master-Passwort gilt nicht mehr", master_unlock(MASTER) and has(A,"alsch",20), alltext()); shot("falsches-master")
    ok("neues Master-Passwort öffnet ohne neue PIN-Frage", master_unlock(N) and has(A,"Testkonto",20), alltext())
    return N
def s9_tresor_loeschen():
    import shutil; shutil.copytree(DATA, r"C:\t\sicher")
    close_window(A); wait(lambda: not procs("aegis.exe"),10); start_app()
    for i in range(5):
        skip_splash(); put(A,0,"falsch-falsch-%d"%i); keyboard.send_keys("{ENTER}"); time.sleep(1); wait(lambda: "Wird" not in alltext(),30); time.sleep(1); print(i+1, texts(A)[-4:]); 
        if i==3: shot("letzter-versuch"); ok("vor dem 5. Versuch ist der Tresor noch da", (DATA/"vault.aegis").exists())
    shot("geloescht"); ok("Tresor und Backup nach 5 falschen Master-Passwörtern weg", not list(DATA.glob("vault.aegis*")), [p.name for p in DATA.iterdir()])
    ok("App bietet Neuanfang an", has(A,"bestätigen",10), alltext())
    close_window(A); wait(lambda: not procs("aegis.exe"),10)
    for p in Path(r"C:\t\sicher").iterdir(): shutil.copy(p, DATA/p.name)
def uninstall(all_=False, running=False):
    subprocess.Popen(reg()["UninstallString"]); win(U,40); time.sleep(1)
    if all_: click(U,"Auch meinen Tresor")
    shot("deinstallieren"); click(U,"Alles löschen" if all_ else "Deinstallieren",ctype="Button")
    if running:
        ok("Deinstallation meldet laufendes Aegis", has(U,"Aegis läuft gerade",20)); ok("dabei nichts gelöscht", len(list(DIR.iterdir()))==3 and LNK.is_file()); close_all()
        click(U,"Erneut versuchen",ctype="Button"); click(U,"Alles löschen" if all_ else "Deinstallieren",ctype="Button")
    ok("Deinstallation fertig", has(U,"entfernt",20)); shot("entfernt"); click(U,"Schließen",ctype="Button")
    ok("Programmordner weg", wait(lambda: not DIR.exists(),5)); ok("Verknüpfungen weg", not LNK.exists() and not DESK.exists()); ok("Apps-Eintrag weg", reg() is None)
    import tempfile; T=Path(tempfile.gettempdir()); ok("Temp-Kopie löscht sich", wait(lambda: not list(T.glob("aegis-uninstall-*")),25), [p.name for p in T.glob("aegis-uninstall-*")])
def s10_deinstallieren_mit_tresor_behalten():
    start_app(); uninstall(running=True); ok("Tresor bleibt erhalten", (DATA/"vault.aegis").is_file())
def s11_neu_installieren_und_alter_tresor():
    wizard(NEU+r"\setup.exe"); ok("Neuinstallation 0.4.8", has(S,"ist installiert",30)); wizard_end(); win(A,30)
    ok("Desktop-Verknüpfung nur auf Wunsch", LNK.exists() and not DESK.exists())
    ok("alter Tresor öffnet nach Neuinstallation", (print("Rückfrage:", oeffnen("Neues-Probe-Wort-9!","604913")) or has(A,"Testkonto",20)), alltext()); close_window(A); wait(lambda: not procs("aegis.exe"),10); close_all()
def s12_alles_loeschen(): uninstall(all_=True); ok("Tresor, Einstellungen und Stand gelöscht", not DATA.exists() and not STATE.exists())
def s13_installer():
    P=NEU+r"\setup.exe"; wizard(P); ok("Installation", has(S,"ist installiert",30)); wizard_end(start=False); time.sleep(2); ok("Aegis startet nicht ungefragt", not procs("aegis.exe"))
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNKEY, 0, winreg.KEY_SET_VALUE) as k: winreg.SetValueEx(k,"DisplayVersion",0,winreg.REG_SZ,"0.5.0")
    subprocess.Popen([P]); ok("kein Downgrade", has(S,"ältere Version",30) and not find(S,"Weiter",1,ctype="Button")); shot("kein-downgrade"); click(S,"Schließen",ctype="Button")
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNKEY, 0, winreg.KEY_SET_VALUE) as k: winreg.SetValueEx(k,"DisplayVersion",0,winreg.REG_SZ,"0.3.9")
    # Aegis läuft aus einem anderen Ordner (wie aus dem Zip): Der Installer muss es an der Sperre merken.
    import shutil; shutil.copytree(NEU, r"C:\t\zip"); Z=r"C:\t\zip\aegis.exe"; subprocess.Popen([Z]); win(A,40); time.sleep(5); ok("Sperre von der Kopie gehalten", lock_text()==f"app {procs('aegis.exe')[0].pid}")
    before={p.name:(sha(p),p.stat().st_mtime_ns) for p in DIR.iterdir()}; wizard(P,upd=True); ok("Installer merkt Aegis aus anderem Ordner", has(S,"Aegis läuft gerade",30), texts(S)[-6:]); shot("laeuft-anderswo")
    ok("dabei nichts geändert", before=={p.name:(sha(p),p.stat().st_mtime_ns) for p in DIR.iterdir()}); close_all(); click(S,"Zurück",ctype="Button"); click(S,"Aktualisieren",ctype="Button"); ok("Update", has(S,"ist installiert",30)); ok("keine Reste", len(list(DIR.iterdir()))==3); wizard_end(start=False); time.sleep(1); subprocess.Popen([Z]); win(A,40); time.sleep(5); uninstall(running=True)
    wizard(P); ok("wieder installiert", has(S,"ist installiert",30)); wizard_end(); win(A,30); time.sleep(5); uninstall(all_=True, running=True)
def l1_einrichten():
    wizard(NEU+r"\setup.exe", desktop=True); ok("Installation 0.4.8", has(S,"ist installiert",30)); wizard_end(); win(A,30)
    find(A,"bestätigen",45); shot("ersteinrichtung")
    put(A,0,"Passwort1234"); put(A,1,"Passwort1234"); keyboard.send_keys("{ENTER}"); ok("leicht erratbares Master-Passwort wird abgelehnt", has(A,"Zu leicht zu erraten",10) and not (DATA/"vault.aegis").exists(), alltext()); shot("zu-leicht")
    put(A,0,MASTER); put(A,1,MASTER); keyboard.send_keys("{ENTER}"); find(A,"PIN festlegen",60); put(A,0,PIN); put(A,1,PIN); keyboard.send_keys("{ENTER}")
    click(A,"Neuer Eintrag",30,ctype="Button"); put(A,0,"Testkonto"); put(A,2,SECRET); click(A,"Speichern",ctype="Button"); ok("0.4.8 frisch: Eintrag gespeichert", has(A,"Testkonto"))
def wheel(delta):
    ctypes.windll.user32.mouse_event(0x800,0,0,ctypes.c_ulong(delta & 0xffffffff),0)
def tops():
    # els() liefert [], wenn die UI Automation gerade nicht antwortet: dann noch einmal fragen.
    for _ in range(10):
        t=[e.rectangle().top for c,nm,e in els(A) if c=="Button" and nm=="Details"]
        if t: return t
        time.sleep(.3)
    raise RuntimeError("keine Einträge sichtbar")
def l2_liste_rollt():
    for i in range(7):
        click(A,"Neuer Eintrag",ctype="Button"); put(A,0,f"Eintrag {i+1}"); click(A,"Speichern",ctype="Button"); has(A,f"Eintrag {i+1}",10)
    time.sleep(1); a=tops(); shot("liste-oben"); print(a); ok("Felder im Abstand von 68 px", len(a)>=6 and all(y-x==68 for x,y in zip(a,a[1:])), a)
    r=win(A).rectangle(); mouse.move(coords=(r.left+450,r.top+300)); time.sleep(.5)
    pos=lambda: a[0]-tops()[0]
    wheel(-120); time.sleep(1.5); p=pos(); ok("eine Raste rollt genau ein Feld", p==68, p); shot("liste-eine-raste")
    wheel(-120); wheel(-120); wheel(-120); time.sleep(2); p=pos(); ok("am Ende stehen ganze Felder", p==136, p); shot("liste-ende")
    wheel(120); wheel(120); wheel(120); time.sleep(2); p=pos(); ok("zurück nach oben", p==0, p)
    for _ in range(4): wheel(-20); time.sleep(.05)
    time.sleep(2); p=pos(); ok("kleine Schritte wie beim Touchpad rasten auf ein ganzes Feld ein", p==68, p)
    wheel(120); time.sleep(1.5); ok("Klick nach dem Rollen trifft den richtigen Eintrag", (click(A,"Details",ctype="Button"), time.sleep(1), "Testkonto" in [e.iface_value.CurrentValue for e in edits(A)])[2]); click(A,"Zurück",ctype="Button")
def mark(): click(A,"Meldungen",exact=True,ctype="Button"); time.sleep(.8)
def l3_meldungen():
    click(A,"Neuer Eintrag",ctype="Button"); put(A,0,"Meldetest"); click(A,"Speichern",ctype="Button"); has(A,"Meldetest",10); shot("zeile"); mark(); shot("meldungen")
    t=alltext(); ok("Liste zeigt die Meldung mit Datum und Uhrzeit", "Gespeichert" in t and "Alle löschen" in t and re.search(r"\d\d?\.\d\d?\.\d{4}.*\d\d?:\d\d", t), t)
    keyboard.send_keys("{ESC}"); time.sleep(.8); ok("Esc schließt die Liste", not find(A,"Alle löschen",1))
    nav("lock"); has(A,"Gib deine PIN ein",5); ok("Sperrbildschirm ohne Meldungen", "Meldungen" not in alltext() and "Gespeichert" not in alltext(), alltext())
    pin("840217"); ok("falsche PIN gemeldet", has(A,"Falsche PIN",15)); shot("falsche-pin"); pin(PIN); ok("entsperrt", has(A,"Testkonto",20)); shot("zeile-falsche-pin"); time.sleep(9.5); shot("symbol-rot")
    ok("Zeile ist nach 8 s weg", "falsche PIN" not in alltext(), alltext()); mark(); shot("meldungen-wichtig"); ok("wichtige Meldung steht vollständig in der Liste", "Vor dem Entsperren: 1 falsche PIN" in alltext(), alltext())
    nav("lock"); ok("gesperrt ist die Liste sofort weg", has(A,"Gib deine PIN ein",5) and "Vor dem Entsperren" not in alltext(), alltext()); pin(PIN); has(A,"Testkonto",20)
    mark(); ok("Wichtiges ist nach dem Entsperren wieder da", "Vor dem Entsperren: 1 falsche PIN" in alltext(), alltext()); click(A,"Alle löschen",ctype="Button"); time.sleep(1); mark(); ok("„Alle löschen“ leert die Liste", has(A,"Keine Meldungen",3), alltext()); keyboard.send_keys("{ESC}"); time.sleep(.6)
def l4_weiches_scrollen():
    r=win(A).rectangle(); mitte=lambda: (mouse.move(coords=(r.left+450,r.top+330)), time.sleep(.5)); zeile=lambda: find(A,"Nach 5 Minuten sperren",10,exact=True)
    nav("set"); time.sleep(1); e=zeile(); y=lambda: e.rectangle().top; a=y(); mitte(); shot("einstellungen-oben")
    w=[]; wheel(-120); t=time.time()
    while time.time()-t<1.5: w.append(a-y()); time.sleep(.01)
    zw=sorted(set(w)-{0,w[-1]}); ok("Einstellungen: eine Raste rollt 68 px", w[-1]==68, w[-1]); ok("und zwar weich, ohne Zurückspringen", len(zw)>=2 and w==sorted(w), sorted(set(w))); shot("einstellungen-gerollt")
    nav("list"); time.sleep(1); f=tops(); mitte(); wheel(-120); time.sleep(1.5); ok("Liste rollt für sich ein Feld", f[0]-tops()[0]==68, (f[0],tops()[0]))
    nav("fav"); time.sleep(1); nav("set"); time.sleep(1); e=zeile(); ok("Einstellungen haben sich die Stelle gemerkt", a-y()==68, a-y())
    nav("list"); time.sleep(1); ok("Liste auch", f[0]-tops()[0]==68, (f[0],tops()[0])); mitte(); wheel(120); time.sleep(1.5)
    nav("set"); time.sleep(1); mitte(); wheel(120); wheel(120); time.sleep(1.5); e=zeile(); ok("oben ist Schluss", a==y(), a-y()); nav("list"); time.sleep(1)
def l5_doppelter_start():
    pid=procs("aegis.exe")[0].pid; h=win(A).handle; ctypes.windll.user32.ShowWindow(h,6); time.sleep(1); os.startfile(str(LNK)); time.sleep(4)
    ok("zweiter Start über das Startmenü: weiter ein Aegis, Fenster wieder da", [p.pid for p in procs("aegis.exe")]==[pid] and not win32gui.IsIconic(h), len(procs("aegis.exe")))
    nav("lock"); has(A,"Gib deine PIN ein",5); os.startfile(str(LNK)); time.sleep(4); ok("gesperrt bleibt gesperrt", "Gib deine PIN ein" in alltext() and "Testkonto" not in alltext() and len(procs("aegis.exe"))==1, alltext()); pin(PIN); ok("PIN entsperrt", has(A,"Testkonto",20))
def l6_karte_verschluesselung():
    r=win(A).rectangle(); nav("set"); time.sleep(1); mouse.move(coords=(r.left+450,r.top+330)); time.sleep(.5)
    for _ in range(12): wheel(-120); time.sleep(.1)
    time.sleep(1.5); shot("karte-verschluesselung"); t=texts(A); ok("Karte nennt Verschlüsselung und Datei", all("Text:"+x in t for x in("Dein Tresor ist verschlüsselt","vault.aegis · v1","Argon2id","XChaCha20-Poly1305")), t)
    e=[find(A,x,3,exact=True).rectangle() for x in("Dein Tresor ist verschlüsselt","XChaCha20-Poly1305")]; ok("Karte steht ganz im Fenster", all(x.top>r.top+100 and x.bottom<r.bottom and x.right<r.right for x in e), [(x.top-r.top,x.bottom-r.top) for x in e])
    for _ in range(12): wheel(120); time.sleep(.1)
    time.sleep(1.5); nav("list")
def ohne_knopf(n):
    """Formular da, Knopf weg. Die Restzeit an seiner Stelle ist nur gemalt, für UI Automation unsichtbar: siehe Bild."""
    time.sleep(1); shot("ohne-"+n.lower()); return len(edits(A))>0 and find(A,n,1,exact=True,ctype="Button") is None
def l7_master_aendern_bremst():
    N="Neues-Probe-Wort-9!"
    def formular():
        nav("set"); time.sleep(1); has(A,"Einstellungen",5)
        if not edits(A): click(A,"Master-Passwort ändern",ctype="Button"); time.sleep(1.5)
    wartet=lambda: ohne_knopf("Speichern")
    formular(); put(A,0,MASTER); put(A,1,"Sommer2026!!!"); put(A,2,"Sommer2026!!!"); click(A,"Speichern",exact=True,ctype="Button"); ok("auch beim Ändern: leicht erratbares abgelehnt", has(A,"Zu leicht zu erraten",10), alltext()[:300]); put(A,1,N); put(A,2,N)
    for i in range(5):
        ok(f"Versuch {i+1} ist möglich", find(A,"Speichern",5,exact=True,ctype="Button") is not None); put(A,0,"falsch-falsch-%d"%i); click(A,"Speichern",exact=True,ctype="Button"); time.sleep(3)
        if i==0: ok("Meldung nennt die übrigen Versuche", has(A,"Falsches Master-Passwort",5) and "noch 4 Versuche" in alltext(), alltext()[:400])
    t=time.time(); shot("master-wartezeit"); ok("nach 5 falschen Master-Passwörtern Wartezeit statt „Speichern“", wartet(), alltext()[:500]); ok("Tresor ist noch da", (DATA/"vault.aegis").is_file())
    nav("lock"); has(A,"Gib deine PIN ein",5); pin(PIN); ok("PIN entsperrt trotzdem", has(A,"Testkonto",20)); formular(); ok("Sperren spart die Wartezeit nicht", wartet(), alltext()[:500])
    schliessen(); start_app(); master_unlock(); ok("Entsperren mit dem Master-Passwort geht weiter", has(A,"Testkonto",20), alltext()[:300]); formular(); ok("Neustart spart die Wartezeit nicht", wartet(), alltext()[:500])
    ok("Wartezeit endet von selbst", wait(lambda: find(A,"Speichern",.5,exact=True,ctype="Button"),80) and time.time()-t>50, f"{time.time()-t:.0f} s")
    put(A,0,MASTER); put(A,1,N); put(A,2,N); click(A,"Speichern",exact=True,ctype="Button"); ok("danach lässt sich das Master-Passwort ändern", has(A,"Master-Passwort geändert",15), alltext()[:300])
    schliessen(); start_app(); ok("das neue gilt", master_unlock(N) and has(A,"Testkonto",20), alltext()[:300])
def l8_pin_aendern_bremst():
    n="604913"
    def formular():
        nav("set"); time.sleep(1); has(A,"Einstellungen",5); scroll()
        if not edits(A): click(A,"PIN ändern",ctype="Button"); time.sleep(1.5)
    def speichern(alt,neu,noch): put(A,0,alt); put(A,1,neu); put(A,2,noch); click(A,"Speichern",exact=True,ctype="Button"); time.sleep(1.5)
    formular(); speichern("840200",n,"604914"); ok("Tippfehler in der neuen PIN wird zuerst gemeldet", has(A,"Die PINs stimmen nicht überein",5), alltext()[:400])
    speichern("4829",n,n); ok("zu kurze aktuelle PIN: nur ein Hinweis", has(A,"Eine PIN hat 6 bis 12 Ziffern",5), alltext()[:400])
    for i in range(3):
        speichern("8402%d7"%i,n,n)
        if i==0: ok("beides kostet keinen Versuch, die erste falsche PIN lässt 4 übrig", has(A,"Aktuelle PIN ist falsch",5) and "noch 4 Versuche" in alltext(), alltext()[:400]); shot("pin-aendern-falsch")
    nav("lock"); has(A,"Gib deine PIN ein",5); pin("840237"); ok("Sperrbildschirm zählt weiter: noch 1 Versuch", has(A,"noch 1 Versuch,",10), alltext()); pin(PIN); ok("richtige PIN entsperrt", has(A,"Testkonto",20))
    formular()
    for i in range(5): speichern("8402%d7"%i,n,n)
    t=time.time(); shot("pin-aendern-wartezeit"); ok("nach 5 falschen PINs Wartezeit statt „Speichern“", has(A,"5 falsche PINs",3) and ohne_knopf("Speichern"), alltext()[:500]); ok("Tresor ist noch da", (DATA/"vault.aegis").is_file())
    nav("lock"); has(A,"Gib deine PIN ein",5); ok("die Wartezeit gilt auch im Sperrbildschirm", ohne_knopf("Entsperren"), alltext())
    ok("Wartezeit endet nach etwa 60 s", wait(lambda: find(A,"Entsperren",.5,exact=True,ctype="Button"),80) and time.time()-t>50, f"{time.time()-t:.0f} s")
    pin(PIN); ok("alte PIN gilt weiter", has(A,"Testkonto",20), alltext()[:300]); nav("list")
def l9_groessengrenze():
    v=DATA/"vault.aegis"; schliessen(); gut=v.read_bytes()
    with open(v,"r+b") as f: f.truncate(64*1024*1024+1)
    try:
        start_app(); skip_splash(); find(A,"Tresor entsperren",15); put(A,0,MASTER); keyboard.send_keys("{ENTER}"); ok("Datei über 64 MB wird gemeldet und nicht geöffnet", has(A,"größer als 64 MB",30) and not find(A,"Testkonto",1), alltext()); shot("zu-gross"); schliessen()
    finally: close_all(); v.write_bytes(gut)
    start_app(); master_unlock(); ok("mit der echten Datei öffnet Aegis wieder", has(A,"Testkonto",20), alltext()[:300])
def u1_neuer_updater_holt_echtes_letztes_release():
    wizard(ALT+r"\setup.exe"); ok("Installation (als 0.4.1 ausgegeben)", has(S,"ist installiert",30)); wizard_end(); win(A,30)
    ok("installiert ist der neue Bau", sha(DIR/"aegis-updater.exe")==sha(ALT+r"\aegis-updater.exe"))
    # „Später“ muss genau dort erscheinen, wo „Überspringen“ war. Die Suche dauert nur kurz, deshalb mehrere Versuche.
    mid=lambda e: (lambda r: ((r.left+r.right)//2,(r.top+r.bottom)//2))(e.rectangle()); skip=None
    for _ in range(4):
        end=time.time()+20
        while time.time()<end:
            try:
                e=next((e for c,nm,e in els(A) if nm in("Überspringen","Später") and c=="Button"),None)
                if e is None: continue
                if e.element_info.name=="Später": break
                skip=mid(e)
            except Exception: pass
        if skip: break
        schliessen(); start_app()
    later=find(A,"Später",45,ctype="Button"); time.sleep(1); print("Überspringen", skip, "Später", mid(later)); shot("startbildschirm")
    if skip: ok("„Später“ steht genau an der Stelle von „Überspringen“", max(abs(a-b) for a,b in zip(skip,mid(later)))<=2, (skip,mid(later)))
    else: print("HINWEIS: „Überspringen“ war nie zu sehen, Stelle nicht verglichen")
    schliessen(); wait(lambda: not procs("aegis-updater.exe"),30); netz.start_netz(); find(A,"Später",45,ctype="Button")  # ab hier über den Zwischenrechner, damit sich der Updater anhalten lässt
    ok("Update wird angeboten", has(A,"Jetzt aktualisieren",45), alltext()); click(A,"Später",exact=True,ctype="Button"); has(A,"Master-Passwort festlegen",15)
    N="Updates: Update auf v@REL@ verfügbar"; ok("nach „Später“ zeigt das Symbol das Update", find(A,N,10,exact=True,ctype="Button") is not None, alltext()); shot("symbol-update")
    vor=sha(DIR/"aegis.exe"); click(A,N,exact=True,ctype="Button"); time.sleep(4); shot("karte-update"); t=alltext(); ok("Klick öffnet nur die Karte mit beiden Versionen", "v0.4.1" in t and "v@REL@" in t and "Jetzt aktualisieren" in t and sha(DIR/"aegis.exe")==vor and len(procs("aegis.exe"))==1, t)
    import shutil; shutil.copytree(ALT, r"C:\t\zweiter"); alt_pid=procs("aegis.exe")[0].pid
    click(A,"Jetzt aktualisieren",ctype="Button"); art=""; end=time.time()+90
    while time.time()<end and not art.startswith("update "):
        try: art=lock_text()
        except Exception: pass
        time.sleep(.02)
    # Während der Updater lädt, startet jemand Aegis aus einem anderen Ordner.
    netz.N.halt=True
    p=subprocess.Popen([r"C:\t\zweiter\aegis.exe"]); ok("Updater hält die Sperre, das alte Aegis ist beendet", art.startswith("update ") and not psutil.pid_exists(alt_pid), art)
    ok("Hinweis während des Updates", wait(lambda: any("aktualisiert" in x and "startet danach von selbst" in x for x in dialog(p.pid)),15), dialog(p.pid)); shot("hinweis-update"); schliesse_dialog(p.pid); ok("Hinweis zu, kein zweites Aegis", wait(lambda: p.poll()==0,10)); netz.N.halt=False
    ok("aegis.exe ist das echte @REL@", wait(lambda: sha(DIR/"aegis.exe")==sha(r"C:\oldrel\aegis.exe"),120)); ok("Updater ist der echte @REL@", wait(lambda: sha(DIR/"aegis-updater.exe")==sha(r"C:\oldrel\aegis-updater.exe"),20))
    ok("App startet neu", wait(lambda: len(procs("aegis.exe"))==1,30)); ok("Apps-Eintrag @REL@", wait(lambda: reg()["DisplayVersion"]=="@REL@",20), reg()["DisplayVersion"])
def u2_updater_bei_laufendem_aegis():
    # Aegis läuft (wieder), wenn der Updater ersetzen will: Er darf nichts anfassen.
    schliessen(); T=Path(r"C:\t\zweiter"); vor={p.name:sha(p) for p in T.iterdir()}
    subprocess.Popen([str(T/"aegis.exe")]); win(A,40); time.sleep(12); (DATA/"update.json").unlink(missing_ok=True); t=time.time()
    subprocess.run([str(T/"aegis-updater.exe"),"--install","--wait-pid","4294967292"],timeout=60); st=json.loads((DATA/"update.json").read_text("utf-8")); print(st, f"{time.time()-t:.1f} s")
    ok("Updater bricht bei laufendem Aegis ab", "nicht rechtzeitig beendet" in st.get("message",""), st); ok("nichts ersetzt, weiter ein Aegis", vor=={p.name:sha(p) for p in T.iterdir()} and len(procs("aegis.exe"))==1); close_all()
def u3_klick_ohne_update():
    # Aegis (als 0.4.1) bietet das echte @REL@ an. Bis zum Klick wird der Updater durch 0.4.8 ersetzt: Für ihn gibt es nichts Neueres.
    import shutil
    for n in("aegis.exe","aegis-updater.exe"): shutil.copy(ALT+"\\"+n, DIR/n)
    (DATA/"update.json").unlink(missing_ok=True)  # Fehler aus u2, stünde sonst statt des Updates am Symbol
    start_app(); click(A,"Später",45,exact=True,ctype="Button"); find(A,"bestätigen",20); put(A,0,MASTER); put(A,1,MASTER); keyboard.send_keys("{ENTER}"); find(A,"PIN festlegen",60); put(A,0,PIN); put(A,1,PIN); keyboard.send_keys("{ENTER}"); has(A,"Neuer Eintrag",30)
    st=DATA/"settings.json"; d=json.loads(st.read_text("utf-8")) if st.is_file() else {}; d["check_updates_on_start"]=False; st.write_text(json.dumps(d),"utf-8")
    shutil.copy(NEU+r"\aegis-updater.exe", DIR/"aegis-updater.exe"); pid=procs("aegis.exe")[0].pid; vor=sha(DIR/"aegis.exe")
    click(A,"Updates: Update auf",ctype="Button"); time.sleep(1); click(A,"Jetzt aktualisieren",ctype="Button")
    ok("die offene Karte zeigt, dass es nichts Neueres gibt", has(A,"Updates: Aegis ist aktuell",40) and "Zuletzt geprüft" in alltext() and "Jetzt aktualisieren" not in alltext(), alltext()); shot("nichts-installiert"); ok("Aegis bleibt dabei offen", [p.pid for p in procs("aegis.exe")]==[pid]); keyboard.send_keys("{ESC}"); time.sleep(.6)
    ok("Dateien unverändert", sha(DIR/"aegis.exe")==vor)
    s=json.loads((DATA/"update.json").read_text("utf-8")); ok("update.json nennt das Ergebnis der Prüfung", s.get("found",{}).get("status")=="none", s)
    ok("Symbol zeigt denselben Stand", find(A,"Updates: Aegis ist aktuell",5,exact=True,ctype="Button") is not None, alltext()); ok("Tresor ist noch offen", has(A,"Neuer Eintrag",20), alltext()); close_all()
# ---- Lücken 19 bis 21, neu in v0.4.3
import ctypes.wintypes as W
class MBI(ctypes.Structure): _fields_=[("Base",ctypes.c_void_p),("AllocBase",ctypes.c_void_p),("AllocProt",W.DWORD),("Part",W.WORD),("Size",ctypes.c_size_t),("State",W.DWORD),("Protect",W.DWORD),("Type",W.DWORD)]
def scan(needles):
    k=ctypes.WinDLL("kernel32"); k.OpenProcess.restype=ctypes.c_void_p; k.VirtualQueryEx.restype=ctypes.c_size_t
    h=ctypes.c_void_p(k.OpenProcess(0x410,False,procs("aegis.exe")[0].pid)); a=0; m=MBI(); hits={}; tot=0; lost=0
    while k.VirtualQueryEx(h,ctypes.c_void_p(a),ctypes.byref(m),ctypes.sizeof(m)):
        if m.State==0x1000 and not m.Protect&0x101:
            b=ctypes.create_string_buffer(m.Size); got=ctypes.c_size_t()
            if k.ReadProcessMemory(h,ctypes.c_void_p(a),b,ctypes.c_size_t(m.Size),ctypes.byref(got)):
                d=b.raw; tot+=len(d)
                for n,v in needles.items():
                    p=d.find(v)
                    if p>=0: hits.setdefault(n,[]).append((hex(a+p),hex(m.AllocBase or 0),hex(m.Type),hex(m.Protect),d[max(0,p-32):p+32].hex(" ",8)))
            else: lost+=m.Size
        a=(m.Base or 0)+m.Size
        if a>=0x7fffffff0000: break
    k.CloseHandle(h); return hits,f"{tot>>20} MiB gelesen, {lost>>10} KiB nicht lesbar"
def flip(src, dst):
    d=bytearray(Path(src).read_bytes()); d[-1]^=1; Path(dst).write_bytes(d)
def g1_beschaedigtes_backup():
    st=DATA/"settings.json"; v=DATA/"vault.aegis"; nav("set"); schliessen(); flip(v, r"C:\t\kaputt.aegis"); vor=sha(v)
    d=json.loads(st.read_text("utf-8")) if st.is_file() else {}; d["delete_vault_after_failures"]=True; st.write_text(json.dumps(d),"utf-8")
    start_app(); skip_splash(); click(A,"Backup wiederherstellen"); click(A,"Andere Datei",ctype="Button"); waehle(r"C:\t\kaputt.aegis"); ok("beschädigtes Backup gewählt", has(A,"kaputt.aegis",5), alltext())
    def pruefen(pw):
        put(A,0,pw); put(A,1,PIN); click(A,"Backup prüfen",30,exact=True,ctype="Button"); time.sleep(1); wait(lambda: "Wird geprüft" not in alltext(),40); time.sleep(.5); return alltext()
    for i in range(6):
        t=pruefen(MASTER); ok(f"richtiges Passwort, Versuch {i+1}: Backup beschädigt, Tresor noch da", "nicht zum Backup" in t and v.is_file() and sha(v)==vor, t[-300:])
        if i==0: shot("backup-beschaedigt")
    ok("kein Zähler für Fehlversuche übrig", not list(DATA.glob("vault.aegis*.tries")), [p.name for p in DATA.iterdir()])
    t=pruefen("falsch-falsch-1"); shot("backup-falsches-passwort"); ok("falsches Passwort zählt wie bisher, und zwar als erstes", "alsch" in t and "noch 4 Versuche" in t and "Tresor gelöscht" in t, t[-300:])
    t=pruefen(MASTER); ok("das richtige danach zählt nicht dazu", "nicht zum Backup" in t and v.is_file(), t[-300:])
    schliessen(); start_app(); ok("Tresor öffnet mit dem Master-Passwort", master_unlock() and has(A,"Testkonto",20), alltext()[:300])
    schliessen(); d=json.loads(st.read_text("utf-8")); d["delete_vault_after_failures"]=False; st.write_text(json.dumps(d),"utf-8"); start_app(); master_unlock(); has(A,"Testkonto",20)
def g2_reste_nach_absturz():
    import shutil
    v=DATA/"vault.aegis"; R=[DATA/"vault.aegis.0011223344556677.tmp",DATA/"vault.aegis.bak.8899aabbccddeeff.tmp"]; F=[DATA/"vault.aegis.kopie-von-hand.tmp",DATA/"notizen.tmp"]
    legen=lambda: [shutil.copy(v,p) for p in R]; [shutil.copy(v,p) for p in F]; da=lambda: [p.name for p in R if p.exists()]
    schliessen(); legen(); start_app(); master_unlock("falsch-falsch-9"); ok("falsches Master-Passwort lässt die Reste liegen", has(A,"alsch",10) and len(da())==2, (da(),alltext()[:200]))
    bak=sha(DATA/"vault.aegis.bak"); master_unlock(); ok("nach dem Entsperren sind die Reste weg", has(A,"Testkonto",20) and wait(lambda: not da(),5), da()); ok("Sicherung unverändert", sha(DATA/"vault.aegis.bak")==bak)
    legen(); nav("lock"); has(A,"Gib deine PIN ein",5); ok("Sperren allein löscht nichts", len(da())==2); pin(PIN); ok("mit der PIN entsperrt, Reste weg", has(A,"Testkonto",20) and wait(lambda: not da(),5), da())
    global MASTER
    N="Neues-Probe-Wort-9!"; legen(); nav("set"); time.sleep(1); click(A,"Master-Passwort ändern",ctype="Button"); time.sleep(1.5); put(A,0,MASTER); put(A,1,N); put(A,2,N); click(A,"Speichern",exact=True,ctype="Button")
    ok("Master-Passwort geändert, ohne Warnung", has(A,"Master-Passwort geändert",15) and "alten Passwort" not in alltext(), alltext()[:400]); ok("Reste mit dem alten Passwort sind weg", not da(), da()); shot("nach-wechsel")
    ok("fremde Dateien bleiben", all(p.exists() for p in F)); [p.unlink() for p in F]; MASTER=N
    schliessen(); start_app(); ok("das neue Master-Passwort öffnet", master_unlock(N) and has(A,"Testkonto",20), alltext()[:300])
def g3_kopiertes_passwort():
    B={"utf8":SECRET.encode(),"utf16":SECRET.encode("utf-16le")}; Z="Zwischenablage nach"
    def kopieren(): nav("list"); click(A,"Details",ctype="Button"); click(A,"Passwort kopieren",ctype="Button"); ok("kopiert", wait(lambda: clip()==SECRET,5)); click(A,"Zurück",ctype="Button"); time.sleep(.5)
    def sperren(): nav("lock"); has(A,"Gib deine PIN ein",5); time.sleep(1.5)
    def auf(): pin(PIN); has(A,"Testkonto",20)
    def sauber(n): h,i=scan(B); ok("Arbeitsspeicher: "+n+": kopiertes Passwort nicht mehr da", not h, (i,h))
    schliessen(); start_app(); master_unlock(MASTER); has(A,"Testkonto",20); nav("set"); time.sleep(1); toggle(Z); shot("leeren-aus"); nav("list")
    sperren(); sauber("gesperrt, nichts kopiert"); auf(); kopieren(); h,i=scan(B); ok("Gegenprobe: offen und kopiert wird es gefunden", "utf8" in h, (i,list(h)))
    sperren(); sauber("gesperrt, Leeren aus"); ok("Text bleibt in der Zwischenablage", clip()==SECRET); auf()
    nav("set"); time.sleep(1); toggle(Z); kopieren(); nav("set"); time.sleep(1); toggle(Z); sperren(); ok("lief noch eine Frist, wird beim Sperren geleert", wait(lambda: not clip(),5)); sauber("gesperrt, Frist lief"); auf()
    nav("set"); time.sleep(1); toggle(Z); kopieren(); sperren(); ok("Leeren an: beim Sperren leer", wait(lambda: not clip(),5)); sauber("gesperrt, Leeren an"); auf()
def m1_einrichten():
    """Wie l1, aber wahlweise mit dem echten v@REL@ als Vergleich."""
    if not PART.endswith("043"): return l1_einrichten()
    wizard(OLDSETUP); ok("echtes @REL@ installiert", has(S,"ist installiert",30)); wizard_end(); win(A,30); find(A,"bestätigen",45)
    put(A,0,MASTER); put(A,1,MASTER); keyboard.send_keys("{ENTER}"); find(A,"PIN festlegen",60); put(A,0,PIN); put(A,1,PIN); keyboard.send_keys("{ENTER}")
    click(A,"Neuer Eintrag",30,ctype="Button"); put(A,0,"Testkonto"); put(A,2,SECRET); click(A,"Speichern",ctype="Button"); has(A,"Testkonto")
# ---- Rest des kopierten Passworts, neu in v0.4.4. Je Messung ein anderes Passwort, sonst zählt ein alter Block mehrfach.
VERS="alt" if PART.endswith("043") else "neu"; ZA="Zwischenablage nach"; PW=[SECRET,"Kiesel-Turm-31q","Walnuss-Boot-58z","Laterne-Moos-94k"]
def nur_eins(): return wait(lambda: len(procs("aegis.exe"))==1,10)
def suche(): nur_eins(); h,j=scan({f"{k}/{p[:6]}":p.encode(k) for p in PW for k in("utf-8","utf-16le")}); return h,j
def m1b_weitere_eintraege():
    for i,p in enumerate(PW[1:],1): click(A,"Neuer Eintrag",30,ctype="Button"); put(A,0,f"Konto{i}"); put(A,2,p); click(A,"Speichern",ctype="Button"); ok(f"Konto{i} gespeichert", has(A,f"Konto{i}"))
def details(i):
    nav("list"); time.sleep(.5); ds=[e for c,nm,e in els(A) if c=="Button" and nm=="Details"]; assert len(ds)==len(PW),len(ds); click_el(ds[i]); frei(find(A,"Passwort kopieren",10,ctype="Button"))
def kopiere(i):
    details(i); click(A,"Passwort kopieren",ctype="Button"); assert wait(lambda: clip() in PW,5), clip(); p=clip(); click(A,"Zurück",ctype="Button"); time.sleep(.4); return p
def sperre(): nav("lock"); has(A,"Gib deine PIN ein",5); time.sleep(1.5)
def frisch(an=True):
    schliessen(); start_app(); master_unlock(MASTER); has(A,"Testkonto",20)
    if not an: nav("set"); time.sleep(1); toggle(ZA); nav("list")
def melde(n,h,j,rein=True):
    print("MESSUNG",VERS,n,{k:[x[:4] for x in v] for k,v in h.items()},j)
    if VERS=="neu" and rein: ok(f"{n}: kein kopiertes Passwort im Speicher", not h, (list(h),j))
def m2_messen():
    # „Leeren“ gilt nur bis zum Schließen, nach jedem Start ist es wieder an.
    for runde in range(4):
        frisch(an=runde%2==0); seen=set()
        for i in range(len(PW)):
            p=kopiere(i); seen.add(p); h,j=suche(); print("OFFEN",VERS,p[:6],list(h)); sperre(); c=clip(); ok("Zwischenablage nach dem Sperren wie eingestellt", bool(c)==(runde%2==1), bool(c))
            melde(f"Runde {runde+1} {p[:6]} gesperrt, Leeren {'aus' if runde%2 else 'an'}",*suche()); pin(PIN); has(A,"Testkonto",20)
        ok(f"Runde {runde+1}: vier verschiedene Passwörter kopiert", len(seen)==len(PW), len(seen))
def m3_frist():
    """Leeren an: 30 Sekunden warten, dann offen, gesperrt und nach dem Entsperren suchen."""
    frisch()
    for i in range(len(PW)):
        p=kopiere(i); ok("nach 30 s geleert", wait(lambda: not clip(),45)); time.sleep(1); h,j=suche(); melde(f"{p[:6]} nach 30 s, offen, UTF-16",{k:v for k,v in h.items() if k.startswith("utf-16")},j)
        sperre(); melde(f"{p[:6]} nach 30 s, gesperrt",*suche()); pin(PIN); has(A,"Testkonto",20)
def formate():
    win32clipboard.OpenClipboard()
    try:
        r={}; f=0
        while True:
            f=win32clipboard.EnumClipboardFormats(f)
            if not f: return r
            try: n=win32clipboard.GetClipboardFormatName(f)
            except Exception: n=str(f)
            try: d=win32clipboard.GetClipboardData(f)
            except Exception as e: d=repr(e)
            r[n]=d if n in("CanIncludeInClipboardHistory","CanUploadToCloudClipboard") else type(d).__name__
    finally: win32clipboard.CloseClipboard()
def h1_formate_und_dauer():
    import threading, statistics
    seq=ctypes.windll.user32.GetClipboardSequenceNumber; frisch(); details(0); e=find(A,"Passwort kopieren",10,ctype="Button"); r=e.rectangle(); xy=((r.left+r.right)//2,(r.top+r.bottom)//2); clear_front(); time.sleep(.5); D=[]; cmd=set(); stop=[False]
    def lauschen():
        while not stop[0]:
            for p in psutil.process_iter(["name"]):
                if (p.info["name"] or "").lower()=="aegis.exe":
                    try: cmd.add(" ".join(p.cmdline()[1:]))
                    except Exception: pass
    for i in range(10):
        mouse.move(coords=xy); time.sleep(.25); n=seq(); mouse.press(coords=xy); time.sleep(.12); t=time.perf_counter(); ctypes.windll.user32.mouse_event(4,0,0,0,0)
        while seq()==n and time.perf_counter()-t<6: pass
        D.append((time.perf_counter()-t)*1000); time.sleep(3)
    print("DAUER",VERS,"Klick bis Zwischenablage in ms:",[round(d) for d in D],"Median",round(statistics.median(D))); ok("Kopieren dauert unter 500 ms", statistics.median(D)<500, round(statistics.median(D)))
    ok("Kopieren hat geklappt, Hilfsprozess ist beendet", clip() in PW and nur_eins(), len(procs("aegis.exe"))); f=formate(); print("FORMATE",VERS,f)
    ok("Ausschluss aus Verlauf, Cloud und Beobachtern steht drin", "ExcludeClipboardContentFromMonitorProcessing" in f, f)
    t=threading.Thread(target=lauschen); t.start()
    for i in range(8): mouse.move(coords=xy); time.sleep(.25); mouse.press(coords=xy); time.sleep(.12); mouse.release(coords=xy); time.sleep(2.7)
    stop[0]=True; t.join(); print("BEFEHLSZEILEN",VERS,cmd); ok("kein Passwort in einer Befehlszeile", not any(p in c for p in PW for c in cmd), cmd)
    if VERS=="neu": ok("Hilfsprozess wurde gesehen", any("--clipboard-set" in c for c in cmd), cmd)
def h7_hinweis_schalter():
    H="Ausschalten gilt nur bis zum nächsten Start"; n=lambda: alltext().count(H)
    frisch(); nav("set"); time.sleep(1); ok("Hinweis steht bei der Zwischenablage", n()==1, n()); shot("schalter-an"); toggle(ZA); toggle("Automatisch sperren"); ok("ausgeschaltet steht er bei beiden", n()==2, n()); shot("schalter-aus")
    schliessen(); start_app(); master_unlock(MASTER); has(A,"Testkonto",20); nav("set"); time.sleep(1); ok("nach dem Neustart ist das automatische Sperren wieder an", n()==1 and "Inaktivität" in alltext(), alltext()[:400]); nav("list")
    kopiere(0); sperre(); ok("und das Leeren auch", wait(lambda: not clip(),5)); pin(PIN); has(A,"Testkonto",20)
def h2_hilfsprozess_direkt():
    if VERS!="neu": return
    X=str(DIR/"aegis.exe"); D=[]
    def lauf(a,t): b=time.perf_counter(); r=subprocess.run([X,a],input=t.encode(),timeout=20).returncode; D.append(round((time.perf_counter()-b)*1000)); return r
    for i in range(5): assert lauf("--clipboard-set",f"wort{i}")==71
    print("DAUER Hilfsprozess in ms:",D); ok("setzt den Text", clip()=="wort4"); ok("fremder Text bleibt", lauf("--clipboard-clear","anderes")==71 and clip()=="wort4"); ok("fremder Text bleibt auch beim Sperren", lauf("--clipboard-clear-always","anderes")==71 and clip()=="wort4")
    ok("eigener Text wird geleert", lauf("--clipboard-clear","wort4")==71 and not clip())
    lauf("--clipboard-set","wort9"); halt=besitzer(False)  # ohne Fenster dürften zwei Prozesse sie zugleich öffnen
    try: c1=lauf("--clipboard-clear","wort9"); t1=D[-1]
    finally: halt.set(); time.sleep(.5)
    ok("Zwischenablage gerade gesperrt: später noch einmal", c1==72 and clip()=="wort9", (c1,t1)); ok("kein Prozess übrig, Aegis läuft weiter", nur_eins())
def besitzer(anbieten):
    """Eigenes Fenster mit Nachrichtenschleife: hält die Zwischenablage offen oder bietet Text an, den es nie liefert."""
    import threading
    bereit=threading.Event(); fertig=threading.Event(); u=ctypes.windll.user32; u.SetClipboardData.argtypes=[ctypes.c_uint,ctypes.c_void_p]
    def f():
        h=win32gui.CreateWindowEx(0,"STATIC","probe",0,0,0,0,0,0,0,0,None)
        for _ in range(50):
            if u.OpenClipboard(ctypes.c_void_p(h)): break
            time.sleep(.05)
        if anbieten: u.EmptyClipboard(); u.SetClipboardData(13,None); u.CloseClipboard()
        bereit.set()
        while not fertig.is_set(): win32gui.PumpWaitingMessages(); time.sleep(.005)
        if not anbieten: u.CloseClipboard()
        win32gui.DestroyWindow(h)
    threading.Thread(target=f,daemon=True).start(); assert bereit.wait(10); return fertig
def h6_nicht_lesbar_und_festgehalten():
    da=lambda: bool(win32clipboard.IsClipboardFormatAvailable(13))
    frisch(); kopiere(0); halt=besitzer(True); ok("Gegenprobe: Text steht da, lässt sich aber nicht lesen", da()); sperre(); print("nicht lesbarer Text nach dem Sperren noch da:",VERS,da()); ok("nicht lesbarer Text wird beim Sperren geleert", wait(lambda: not da(),5)); halt.set(); time.sleep(.5); pin(PIN); has(A,"Testkonto",20)
    fremd=[p for p in PW if p!=kopiere(1)][:2]; N={p[:6]:p.encode() for p in fremd}; h,j=scan(N); ok("Gegenprobe: offen sind die anderen Passwörter im Speicher", len(h)==2, list(h))
    halt=besitzer(False); t=time.time(); nav("lock"); h,j=scan(N); print("SPERREN bei festgehaltener Zwischenablage",VERS,"Suche fertig nach",round(time.time()-t,1),"s, noch da:",list(h))
    if VERS=="neu": ok("Tresor ist schon zu, während Aegis auf die Zwischenablage wartet", not h, list(h))
    wait(lambda: "Gib deine PIN ein" in alltext(),30); print("Sperrbildschirm nach",VERS,round(time.time()-t,1),"s"); halt.set(); time.sleep(.5); ok("Aegis reagiert wieder", has(A,"Gib deine PIN ein",10)); print("Text noch da:",VERS,da()); pin(PIN); ok("PIN entsperrt danach", has(A,"Testkonto",20))
def h3_fremder_inhalt():
    import win32clipboard as c
    frisch(); kopiere(0)
    c.OpenClipboard(); c.EmptyClipboard(); c.SetClipboardText("fremder Text",13); c.CloseClipboard(); sperre(); ok("fremder Text bleibt beim Sperren", clip()=="fremder Text"); pin(PIN); has(A,"Testkonto",20)
    kopiere(1); bild=bytes([40,0,0,0,1,0,0,0,1,0,0,0,1,0,24,0])+bytes(24)+bytes(4); c.OpenClipboard(); c.EmptyClipboard(); c.SetClipboardData(8,bild); c.CloseClipboard(); sperre()
    c.OpenClipboard(); da=c.IsClipboardFormatAvailable(8); c.CloseClipboard(); print("Bild nach dem Sperren noch da:",VERS,bool(da))
    if VERS=="neu": ok("fremdes Bild bleibt beim Sperren", da)
    pin(PIN); has(A,"Testkonto",20)
def h4_schliessen_nach_kopieren():
    for i in range(3):
        frisch(); details(i); r=win(A).rectangle(); click(A,"Passwort kopieren",ctype="Button"); press(r.right-23,r.top+20)
        ok(f"Schließen gleich nach dem Kopieren, {i+1}: beendet, nichts übrig", wait(lambda: not procs("aegis.exe"),10), len(procs("aegis.exe"))); ok("Zwischenablage ist leer", wait(lambda: not clip(),3), bool(clip())); start_app()
def h5_update_nach_kopieren():
    """Als 0.4.1 ausgegeben, bietet das echte @REL@ an: direkt nach dem Kopieren aktualisieren."""
    wizard(ALT+r"\setup.exe"); ok("Installation (als 0.4.1 ausgegeben)", has(S,"ist installiert",30)); wizard_end(); win(A,30); click(A,"Später",45,exact=True,ctype="Button"); find(A,"bestätigen",20)
    put(A,0,MASTER); put(A,1,MASTER); keyboard.send_keys("{ENTER}"); find(A,"PIN festlegen",60); put(A,0,PIN); put(A,1,PIN); keyboard.send_keys("{ENTER}"); click(A,"Neuer Eintrag",30,ctype="Button"); put(A,0,"Testkonto"); put(A,2,SECRET); click(A,"Speichern",ctype="Button"); has(A,"Testkonto")
    click(A,"Updates: Update auf",ctype="Button"); b=find(A,"Jetzt aktualisieren",10,ctype="Button").rectangle(); keyboard.send_keys("{ESC}"); time.sleep(.8); u=find(A,"Updates: Update auf",10,ctype="Button").rectangle()
    m=lambda r: ((r.left+r.right)//2,(r.top+r.bottom)//2); click(A,"Details",ctype="Button"); click(A,"Passwort kopieren",ctype="Button"); voll=clip(); click(A,"Zurück",ctype="Button"); press(*m(u)); press(*m(b)); shot("nach-klick")
    ok("war kopiert", voll==SECRET); ok("aegis.exe ist das echte @REL@", wait(lambda: sha(DIR/"aegis.exe")==sha(r"C:\oldrel\aegis.exe"),120)); ok("Updater ist der echte @REL@", wait(lambda: sha(DIR/"aegis-updater.exe")==sha(r"C:\oldrel\aegis-updater.exe"),20))
    ok("App startet neu, nur einmal", wait(lambda: len(procs("aegis.exe"))==1,30)); ok("Zwischenablage ist leer", not clip()); master_unlock(); ok("Tresor öffnet", has(A,"Testkonto",30), alltext()[:300])
from zusatz import *
from blitz import *
from altdein import *
PARTS={"frist":[m1_einrichten,m1b_weitere_eintraege,m3_frist],"frist043":[m1_einrichten,m1b_weitere_eintraege,m3_frist],"kopie":[m1_einrichten,m1b_weitere_eintraege,m2_messen],"kopie043":[m1_einrichten,m1b_weitere_eintraege,m2_messen],"helfer":[m1_einrichten,m1b_weitere_eintraege,h1_formate_und_dauer,h2_hilfsprozess_direkt,h3_fremder_inhalt,h4_schliessen_nach_kopieren,h6_nicht_lesbar_und_festgehalten,h7_hinweis_schalter],"helfer043":[m1_einrichten,m1b_weitere_eintraege,h1_formate_und_dauer,h3_fremder_inhalt,h6_nicht_lesbar_und_festgehalten],"helferupd":[h5_update_nach_kopieren],"main":[s1_alte_version_mit_tresor,s4_update_waehrend_aegis_laeuft,s5_grundfunktionen,s5a_favoriten,s5b_alte_datei,s5c_backup_wiederherstellen,s5d_stand_fehlt,s5e_pin_vergessen,s6_pin_sperre],
 "rest":[l1_einrichten,s8_neustart_und_einstellungen,s9_tresor_loeschen,s10_deinstallieren_mit_tresor_behalten,s11_neu_installieren_und_alter_tresor,s12_alles_loeschen],
 "von037":[s1_alte_version_mit_tresor,s4_update_waehrend_aegis_laeuft,p1_erster_start,p2_zweiter_start],
 "von039":[s1_alte_version_mit_tresor,s4_update_waehrend_aegis_laeuft,p1_erster_start,p2_zweiter_start],
 "von040":[s1_alte_version_mit_tresor,s4_update_waehrend_aegis_laeuft,p1_erster_start,p2_zweiter_start],
 "von044":[s1_alte_version_mit_tresor,s4_update_waehrend_aegis_laeuft,p1_erster_start,p2_zweiter_start],"von045":[s1_alte_version_mit_tresor,s4_update_waehrend_aegis_laeuft,p1_erster_start,p2_zweiter_start],"von046":[s1_alte_version_mit_tresor,s4_update_waehrend_aegis_laeuft,p1_erster_start,p2_zweiter_start],"von047":[s1_alte_version_mit_tresor,s4_update_waehrend_aegis_laeuft,p1_erster_start,p2_zweiter_start],
 "von043":[s1_alte_version_mit_tresor,s4_update_waehrend_aegis_laeuft,p1_erster_start,p2_zweiter_start],
 "von042":[s1_alte_version_mit_tresor,s4_update_waehrend_aegis_laeuft,p1_erster_start,p2_zweiter_start],
 "von041":[s1_alte_version_mit_tresor,s4_update_waehrend_aegis_laeuft,p1_erster_start,p2_zweiter_start],
 "von038":[s1_alte_version_mit_tresor,s4_update_waehrend_aegis_laeuft,p1_erster_start,p2_zweiter_start],
 "von036":[s1_alte_version_mit_tresor,s4_update_waehrend_aegis_laeuft,p1_erster_start,p2_zweiter_start],
 "rand":[l1_einrichten,r1_rand],
 "ohne":[m1_einrichten,o0_vorbereiten],"ohne043":[m1_einrichten,o0_vorbereiten],
 "altdein":[s1_alte_version_mit_tresor,a1_alte_deinstallation_warnt,a2_updater_erneuert_sie,a3_deinstallieren,a4_deinstallieren_waehrend_des_ladens],
 "offen":[m1_einrichten,l11_oft],"offen043":[m1_einrichten,l11_oft],
 "blitz":[m1_einrichten,b1_blitz],"blitz043":[m1_einrichten,b1_blitz],"schirm":[m1_einrichten,b2_ohne_anzeige],"plus":[m1_einrichten,p1_plus,p2_plus_nach_einfuegen],"plus043":[m1_einrichten,p1_plus,p2_plus_nach_einfuegen],"einfuegen":[m1_einrichten,e1_einfuegen,e2_tasten,e3_nur_im_feld],"einfuegen043":[m1_einrichten,e1_einfuegen],
 "bremse":[l1_einrichten,l8_pin_aendern_bremst,l7_master_aendern_bremst],
 "lock":[l1_einrichten,l2_liste_rollt,l3_meldungen,l4_weiches_scrollen,l5_doppelter_start,l6_karte_verschluesselung,s7_auto_sperre_minimiert,s7a_sperrzeit_eine_minute,l10_verdeckt_und_minimiert,l11_offener_eintrag,l8_pin_aendern_bremst,l9_groessengrenze,l7_master_aendern_bremst],"setup":[s13_installer],
 "zusatz":[s1_alte_version_mit_tresor,s4_update_waehrend_aegis_laeuft,z1_update_aendert_nichts,z2_einschalten,z3_neustart,z4_anzeigen_und_auto_sperre],
 "zusatzalt":[s1_alte_version_mit_tresor,z2_einschalten,s4_update_waehrend_aegis_laeuft,p1_erster_start,p2_zweiter_start,z3_neustart,z4_anzeigen_und_auto_sperre],
 "zusatz2":[l1_einrichten,z2_einschalten,z5_altes_aegis,z7_wechseln,z8_datei_ohne_nummer,z6_fremdes_konto,z10_backup_ohne_nummer_und_reste,z9_ausschalten],
 "zusatz3":[l1_einrichten,z2_einschalten,z11_kopieren_mit_zusatznummer,b1_pin_bremse_beim_anzeigen,b2_vorbereitet_dann_master_neu,b3_master_bremse],
 "oft":[l1_einrichten,z2_einschalten,w1_oft_wiederholen],
 "neupc":[l1_einrichten,z2_einschalten,n1_nummer_fehlt,n2_neuer_pc,n3_deinstallieren_behaelt,n4_tresor_loeschen,n5_alles_loeschen],
 "luecken":[l1_einrichten,g1_beschaedigtes_backup,g2_reste_nach_absturz,g3_kopiertes_passwort],"upd":[u1_neuer_updater_holt_echtes_letztes_release,u2_updater_bei_laufendem_aegis,u3_klick_ohne_update]}
import zusatz; zusatz.__dict__.update({k:v for k,v in globals().items() if not k.startswith("__")})
import altdein; altdein.__dict__.update({k:v for k,v in globals().items() if not k.startswith("__")})
import blitz; blitz.__dict__.update({k:v for k,v in globals().items() if not k.startswith("__")})
import netz; netz.__dict__.update({k:v for k,v in globals().items() if not k.startswith("__") and k not in("N",)}); PARTS.update(netz.TEILE)
import anmelden; anmelden.__dict__.update({k:v for k,v in {**blitz.__dict__,**globals()}.items() if not k.startswith("__") and k not in anmelden.__dict__}); PARTS["anmelden"]=[m1_einrichten,anmelden.a1_verlauf,anmelden.a2_pin,anmelden.a3_master,anmelden.a4_bestaetigen,anmelden.a5_anderswo]; PARTS["anmelden043"]=[m1_einrichten,anmelden.a1_verlauf,anmelden.a2_pin,anmelden.a3_master]
import klein; klein.__dict__.update({k:v for k,v in globals().items() if not k.startswith("__") and k not in klein.__dict__}); PARTS["klein"]=[m1_einrichten,klein.k1_doppelklick,klein.k2_symbol_text,klein.k3_sperrzeit_abstand,klein.k4_kopiersperre]
import groesse; groesse.__dict__.update({k:v for k,v in globals().items() if not k.startswith("__") and k not in groesse.__dict__}); PARTS["groesse"]=[m1_einrichten]+groesse.TEILE
import ecken; ecken.__dict__.update({k:v for k,v in globals().items() if not k.startswith("__") and k not in ecken.__dict__}); PARTS["ecken"]=PARTS["ecken043"]=[m1_einrichten,ecken.c1_app,ecken.c2_installer]
PARTS["fokus"]=[m1_einrichten,blitz.f1_ohne_fokus]
PARTS["minim"]=PARTS["minim043"]=[m1_einrichten,blitz.v1_minimiert_offen]
PARTS["mfokus"]=PARTS["mfokus043"]=[m1_einrichten,blitz.v2_ohne_fokus]
import gemerkt; gemerkt.__dict__.update({k:v for k,v in groesse.__dict__.items() if not k.startswith("__") and k not in gemerkt.__dict__}); PARTS["gemerkt"]=[m1_einrichten]+gemerkt.TEILE
import echt; echt.__dict__.update({k:v for k,v in globals().items() if not k.startswith("__") and k not in echt.__dict__}); PARTS["echt47"]=[s1_alte_version_mit_tresor,echt.e1_echtes_update,p1_erster_start,p2_zweiter_start,echt.e2_danach_aktuell]
import liste; liste.__dict__.update({k:v for k,v in globals().items() if not k.startswith("__") and k not in liste.__dict__}); PARTS.update({"liste":[liste.q0_wort_beim_anlegen,liste.q1_lupe,liste.q2_wort_beim_aendern],"liste043":[m1_einrichten,liste.q1_lupe],"ordner":[liste.o0_esc,liste.o0_maus,liste.o0_wahl,liste.o1_ordnerauswahl],"ordner043":[liste.o0_esc,liste.o0_maus,liste.o0_wahl],"altwort":[s1_alte_version_mit_tresor,s4_update_waehrend_aegis_laeuft,p1_erster_start,p2_zweiter_start]})
import ueber; ueber.__dict__.update({k:v for k,v in {**liste.__dict__,**globals()}.items() if not k.startswith("__") and k not in ueber.__dict__}); PARTS["ueber"]=[ueber.u0_installer,ueber.u4_klick_ohne_bewegung,l1_einrichten,ueber.u1_ansicht,ueber.u2_bausteine,ueber.u3_wechseln_und_sperren]
for f in PARTS[PART]: section(f)
finish()
