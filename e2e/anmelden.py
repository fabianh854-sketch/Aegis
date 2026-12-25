# Beim Anmelden werden PIN und Master-Passwort nur getippt (neu in v0.4.7). Mit „043“ am Ende dasselbe mit dem letzten Release als Gegenprobe.
import subprocess, threading, time, winreg
from drv import *
def verlauf_an():
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Clipboard") as k: winreg.SetValueEx(k,"EnableClipboardHistory",0,winreg.REG_DWORD,1)
def win_v():
    for v,f in((0x5B,0),(0x56,0),(0x56,2),(0x5B,2)): u32.keybd_event(v,u32.MapVirtualKeyW(v,0),f,0); time.sleep(.05)
    time.sleep(2); shot("win-v",sofort=True); keyboard.send_keys("{ENTER}"); time.sleep(1.2)
TASTEN={"Strg+V":lambda: keyboard.send_keys("^v"),"Umschalt+Einfg":lambda: keyboard.send_keys("+{INSERT}"),"Win+V":win_v}
def hilfsprozesse(f):
    """Aufrufe von aegis.exe, während f läuft: Die Zwischenablage liest immer ein eigener kurzer Prozess."""
    cmd=set(); halt=[False]; alt=set(psutil.pids())
    def lauf():
        gesehen=set(alt)
        while not halt[0]:
            jetzt=set(psutil.pids())
            for x in jetzt-gesehen:
                try:
                    q=psutil.Process(x)
                    if q.name().lower()=="aegis.exe": cmd.add(" ".join(q.cmdline()[1:]))
                except Exception: pass
            gesehen=jetzt
    th=threading.Thread(target=lauf); th.start(); time.sleep(.3); f(); time.sleep(1); halt[0]=True; th.join(); return cmd
def feld(name, wert, tippen):
    """Alle Wege zum Einfügen in das eine Feld auf dem Bildschirm, danach Eintippen."""
    for weg,taste in TASTEN.items():
        lege(wert); clear_front(); click_el(edits(A)[0]); keyboard.send_keys("^a{BACKSPACE}"); time.sleep(.3)
        gelesen=hilfsprozesse(taste); t=alltext(); keyboard.send_keys("{ENTER}"); time.sleep(4); offen="Neuer Eintrag" in alltext(); print("ANMELDEN",VERS,name,weg,"offen" if offen else "zu","Zwischenablage gelesen","--clipboard-get" in gelesen)
        if VERS=="alt":
            if weg!="Win+V" or VERLAUF: ok(f"Gegenprobe {name}, {weg}: bisher ging Einfügen", offen, alltext()[:300])
            if offen: sperre()
            if name=="Master-Passwort": click(A,"PIN vergessen?",exact=True)
            continue
        ok(f"{name}, {weg}: öffnet nicht", not offen, alltext()[:300]); ok(f"{name}, {weg}: Zwischenablage nicht gelesen", "--clipboard-get" not in gelesen, gelesen)
        if weg!="Win+V" or VERLAUF: ok(f"{name}, {weg}: Hinweis am Feld", "Einfügen gesperrt, bitte eintippen" in t, t)
        if offen: return
        shot("gesperrt")
    if VERS=="neu": tippen(); ok(f"{name}: Eintippen öffnet", has(A,"Neuer Eintrag",30), alltext()[:300])
VERLAUF=False
def a1_verlauf():
    """Zeigt Win+V auf diesem Rechner den Verlauf? Sonst sagt der Test damit nichts."""
    global VERLAUF
    verlauf_an(); time.sleep(1); nav("list"); click(A,"Neuer Eintrag",30,ctype="Button"); wait(lambda: edits(A),5); lege("Verlauf-77"); click_el(edits(A)[0]); win_v(); w=edits(A)[0].iface_value.CurrentValue; VERLAUF=w=="Verlauf-77"
    print("VERLAUF","geht" if VERLAUF else "HINWEIS: Win+V fügt auf diesem Rechner nichts ein",repr(w)); schliessen(); start_app(); master_unlock(); has(A,"Testkonto",20)
def tippe(text): put(A,0,text); keyboard.send_keys("{ENTER}")
def a2_pin(): sperre(); has(A,"PIN vergessen?",10); feld("PIN",PIN,lambda: tippe(PIN))
def a3_master():
    if "PIN vergessen?" not in alltext(): sperre()
    click(A,"PIN vergessen?",exact=True); time.sleep(.6); feld("Master-Passwort",MASTER,lambda: tippe(MASTER))
def a4_bestaetigen():
    schliessen(); STATE.unlink(); start_app(); master_unlock(); ok("Rückfrage zum Stand", has(A,"Ist das dein Tresor",10) and len(edits(A))==1, alltext()[:300]); lege(PIN); click_el(edits(A)[0]); g=hilfsprozesse(TASTEN["Strg+V"]); ok("Rückfrage: Einfügen gesperrt", "--clipboard-get" not in g and "Einfügen gesperrt" in alltext(), (g,alltext()[:300])); shot("rueckfrage-gesperrt")
    click(A,"Ja, öffnen",ctype="Button"); time.sleep(2); ok("Rückfrage: leere PIN öffnet nicht", "Neuer Eintrag" not in alltext()); put(A,0,PIN); click(A,"Ja, öffnen",ctype="Button"); ok("Rückfrage: Eintippen öffnet", has(A,"Testkonto",20), alltext()[:300])
def a5_anderswo():
    """Beim Ändern der PIN bleibt Einfügen erlaubt."""
    nav("set"); scroll(); click(A,"PIN ändern",ctype="Button"); time.sleep(1.5); lege(PIN); click_el(edits(A)[0]); g=hilfsprozesse(TASTEN["Strg+V"]); ok("PIN ändern: Einfügen geht weiter", "--clipboard-get" in g and "Einfügen gesperrt" not in alltext(), g); shot("pin-aendern")
