# PR 87 bis 89: schneller Klick auf die Lupe, zwei Wörter mit „123!“, Ordnerauswahl im Installer.
import ctypes, psutil, subprocess, time
from pathlib import Path
SCHWACH=["KlasseBurgerking123!","KlasseBurgerking!123","Klasse123Burgerking!","123KlasseBurgerking!"]; ZIEL=Path(r"C:\t\ziel")
def blitzklick(x,y):
    u=ctypes.windll.user32; clear_front(); mouse.move(coords=(x,y)); time.sleep(.6); u.mouse_event(2,0,0,0,0); u.mouse_event(4,0,0,0,0)
def q1_lupe():
    neu=not PART.endswith("043"); gut=[]
    for lauf in range(4):
        for von in("list","fav","set"):
            nav(von); time.sleep(.6); r=win(A).rectangle(); blitzklick(r.left+28,r.top+87); time.sleep(1); f=edits(A); offen=len(f)==1
            if offen: keyboard.send_keys("testk"); time.sleep(.6); offen=(edits(A)[0].iface_value.CurrentValue=="testk")
            gut.append(offen)
            if neu: ok(f"schneller Klick auf die Lupe ({von}, {lauf+1}): Feld offen und nimmt Text an", offen, alltext()[:300])
            if lauf==0 and von=="list": shot("lupe-schnell")
            keyboard.send_keys("{ESC}"); time.sleep(.9)
            if neu: ok("Esc schließt das Feld", not edits(A) or von=="set", len(edits(A)))
    print("SCHNELLE KLICKS", "v0.4.8-Stand" if neu else "v@REL@", sum(gut), "von", len(gut))
    if not neu: return
    # Mit Text sperren: Nach dem Entsperren ist das Feld leer und zu.
    r=win(A).rectangle(); nav("list"); blitzklick(r.left+28,r.top+87); time.sleep(.8); keyboard.send_keys("testk"); time.sleep(.5); nav("lock"); ok("gesperrt", has(A,"Gib deine PIN ein",5)); ok("Suchtext ist beim Sperren weg","testk" not in alltext()); pin(PIN); has(A,"Testkonto",20); time.sleep(1); ok("nach dem Entsperren ist die Suche zu", not edits(A), len(edits(A)))
def q2_wort_beim_aendern():
    nav("set"); time.sleep(1); click(A,"Master-Passwort ändern",ctype="Button"); time.sleep(1.5)
    for w in SCHWACH:
        put(A,0,MASTER); put(A,1,w); put(A,2,w); click(A,"Speichern",exact=True,ctype="Button"); ok(f"beim Ändern abgelehnt: {w}", has(A,"Zu leicht zu erraten",10), alltext()[:300])
    schliessen(); start_app(); ok("altes Master-Passwort gilt weiter", not oeffnen(MASTER) and has(A,"Testkonto",20))
def q0_wort_beim_anlegen():
    wizard(NEU+r"\setup.exe"); ok("Installation 0.4.8", has(S,"ist installiert",30)); wizard_end(); win(A,30); find(A,"bestätigen",45)
    for w in SCHWACH:
        put(A,0,w); put(A,1,w); keyboard.send_keys("{ENTER}"); ok(f"beim Anlegen abgelehnt: {w}", has(A,"Zu leicht zu erraten",10) and not (DATA/"vault.aegis").exists(), alltext()[:300])
    shot("zwei-woerter"); put(A,0,MASTER); put(A,1,MASTER); keyboard.send_keys("{ENTER}"); find(A,"PIN festlegen",60); put(A,0,PIN); put(A,1,PIN); keyboard.send_keys("{ENTER}")
    click(A,"Neuer Eintrag",30,ctype="Button"); put(A,0,"Testkonto"); put(A,2,SECRET); click(A,"Speichern",ctype="Button"); ok("Eintrag gespeichert", has(A,"Testkonto"))
def durchsuchen():
    """Klickt auf „Durchsuchen“, bis der Dialog kommt, und zählt die Klicks."""
    u=ctypes.windll.user32; u.GetForegroundWindow.restype=ctypes.c_void_p
    def da(): c=ctypes.create_unicode_buffer(99); u.GetClassNameW(ctypes.c_void_p(u.GetForegroundWindow()),c,99); return c.value
    for n in range(1,5):
        print("vorn vor dem Klick",da()); click(S,"Durchsuchen",ctype="Button")
        if wait(lambda: da()=="#32770",5): print("KLICKS bis zum Dialog",n); return
def weg():
    for p in psutil.process_iter():
        n=p.name().lower()
        if n=="setup.exe" or (n.startswith("aegis") and n.endswith("setup.exe")): p.kill()
    time.sleep(2)
def auf():
    weg(); setup=str(next(Path(r"C:\oldrel").glob("aegis*setup.exe"))) if PART.endswith("043") else NEU+r"\setup.exe"
    subprocess.Popen([setup]); win(S,40); click(S,"Weiter",ctype="Button"); click(S,"Ich akzeptiere"); click(S,"Weiter",ctype="Button")
def stand(was):
    u=ctypes.windll.user32; u.FindWindowW.restype=ctypes.c_void_p; w=win(S); h=ctypes.c_void_p(w.handle); g=u.GetForegroundWindow()
    print("STAND",was,"enabled",u.IsWindowEnabled(h),"vorn ist Setup",g==w.handle,"haengt",u.IsHungAppWindow(h),"Ordner",edits(S)[0].iface_value.CurrentValue if edits(S) else None,flush=True); shot(was)
def danach(was):
    stand(was+"-direkt"); click(S,"Auf dem Desktop"); time.sleep(1); stand(was+"-haken")
    durchsuchen(); u=ctypes.windll.user32; keyboard.send_keys("{ESC}"); time.sleep(1.5)
    click(S,"Zurück",ctype="Button"); time.sleep(1); stand(was+"-zurueck")
    h=ctypes.c_void_p(win(S).handle); u.ShowWindow(h,6); time.sleep(1.5); u.ShowWindow(h,9); time.sleep(1.5); stand(was+"-minimiert")
def o0_esc(): auf(); durchsuchen(); ordnerdialog(None); danach("esc")
def o0_maus():
    auf(); durchsuchen(); time.sleep(2); d=Desktop(backend="uia").window(handle=ctypes.windll.user32.GetForegroundWindow())
    click_el(next(e for e in d.descendants(control_type="Button") if e.element_info.automation_id=="2")); time.sleep(1.5); danach("maus")
def o0_wahl(): ZIEL.mkdir(exist_ok=True); auf(); durchsuchen(); ordnerdialog(str(ZIEL)); ok("gewählter Ordner bekommt den Unterordner Aegis", edits(S)[0].iface_value.CurrentValue==str(ZIEL/"Aegis"),edits(S)[0].iface_value.CurrentValue); danach("wahl"); weg()
def ordnerdialog(pfad):
    u=ctypes.windll.user32; u.GetForegroundWindow.restype=ctypes.c_void_p; h=None
    def da():
        nonlocal h
        h=u.GetForegroundWindow(); c=ctypes.create_unicode_buffer(99); u.GetClassNameW(ctypes.c_void_p(h),c,99); return c.value=="#32770"
    ok("Dialog zur Ordnerauswahl erscheint", wait(da,15)); time.sleep(2); d=Desktop(backend="uia").window(handle=h); shot("ordnerdialog")
    if pfad is None: keyboard.send_keys("{ESC}"); ok("Dialog abgebrochen", wait(lambda: not u.IsWindow(ctypes.c_void_p(h)),10)); time.sleep(1); return
    feld=lambda: next(e for e in d.descendants(control_type="Edit") if e.element_info.automation_id in("1152","1148"))
    for _ in range(5):
        feld().set_focus(); keyboard.send_keys("^a"+pfad,pause=.02); time.sleep(.5)
        if feld().iface_value.CurrentValue==pfad: break
    knopf=next(e for e in d.descendants(control_type="Button") if e.element_info.automation_id=="1"); print("Knopf",knopf.element_info.name); click_el(knopf); ok("Dialog ist zu", wait(lambda: not u.IsWindow(ctypes.c_void_p(h)),10)); time.sleep(1.5)
def o1_ordnerauswahl():
    (ZIEL/"Aegis").mkdir(parents=True,exist_ok=True); auf(); durchsuchen(); ordnerdialog(str(ZIEL/"Aegis")); w=edits(S)[0].iface_value.CurrentValue; ok("ein Ordner Aegis bekommt keinen zweiten", w==str(ZIEL/"Aegis"),w)
    click(S,"Installieren",ctype="Button"); ok("dort installiert", has(S,"ist installiert",30)); ok("drei Dateien im gewählten Ordner", sorted(p.name for p in (ZIEL/"Aegis").iterdir())==["aegis-updater.exe","aegis.exe","uninstall.exe"]); wizard_end(); win(A,30); ok("Aegis startet von dort", Path(procs("aegis.exe")[0].exe()).parent==ZIEL/"Aegis"); time.sleep(4); close_all()
    subprocess.Popen(reg()["UninstallString"]); win(U,40); time.sleep(1); click(U,"Deinstallieren",ctype="Button"); ok("deinstalliert", has(U,"entfernt",30)); shot("weg"); click(U,"Schließen",ctype="Button"); ok("Programmordner weg", wait(lambda: not (ZIEL/"Aegis").exists(),15)); ok("Eintrag unter Apps weg", reg() is None)
