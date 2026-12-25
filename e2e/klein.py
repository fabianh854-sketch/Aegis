# Kleine Änderungen an der Oberfläche für v0.4.7: Text am Update-Symbol, Doppelklick auf Einträge.
import time
from drv import *
def zweimal(x,y,pause=.08):
    """Eigene Ereignisse: mouse.press von pywinauto wartet vor jedem Druck die Doppelklick-Zeit von Windows ab (0,5 s)."""
    u=ctypes.windll.user32; clear_front(); mouse.move(coords=(x,y)); time.sleep(.8); t=time.time()
    for i in range(2):
        u.mouse_event(2,0,0,0,0); time.sleep(.05); u.mouse_event(4,0,0,0,0)
        if i==0: time.sleep(pause)
    print("DOPPELKLICK Dauer ms",round((time.time()-t)*1000)); time.sleep(1.2)
def mitte(e): r=e.rectangle(); return (r.left+r.right)//2,(r.top+r.bottom)//2
def offen_eintrag(): return find(A,"Zurück",2,ctype="Button") is not None
def k1_doppelklick():
    nav("list"); click(A,"Neuer Eintrag",30,ctype="Button"); put(A,0,"Zweites"); put(A,1,"nutzer77"); put(A,2,"Abc-12345-x"); click(A,"Speichern",ctype="Button"); has(A,"Zweites",10); time.sleep(1); shot("liste")
    for was in("Zweites","nutzer77","Fläche"):
        x,y=mitte(find(A,"Zweites" if was=="Fläche" else was,10,exact=True,ctype="Text"))
        if was=="Fläche": x=win(A).rectangle().left+500; y+=8
        press(x,y); time.sleep(1); ok(f"{was}: ein Klick öffnet nicht", not offen_eintrag(), alltext()[:300]); zweimal(x,y); w=[e.iface_value.CurrentValue for e in edits(A)]; ok(f"{was}: Doppelklick öffnet den richtigen Eintrag", offen_eintrag() and "Zweites" in w, (w,alltext()[:300])); shot("offen"); click(A,"Zurück",ctype="Button"); time.sleep(1)
    x,y=mitte(find(A,"Zweites",10,exact=True,ctype="Text"))
    for p in(.2,.35,.7): zweimal(x,y,p); auf=offen_eintrag(); ok(f"Pause {p} s: {'öffnet' if p<.5 else 'öffnet nicht'}", auf==(p<.5)); auf and (click(A,"Zurück",ctype="Button"),time.sleep(1))
def k2_symbol_text():
    click(A,"Seitenleiste ausklappen",ctype="Button"); time.sleep(1); e=find(A,"Updates: ",10,ctype="Button"); r=e.rectangle(); w=win(A).rectangle(); shot("leiste-offen"); ok("ganze Zeile ist ein Knopf", r.right-r.left>150, (r.left-w.left,r.right-w.left)); press(r.right-25,(r.top+r.bottom)//2); time.sleep(.8); ok("Klick auf den Text öffnet die Karte", "Installiert ist" in alltext(), alltext()[-300:]); shot("karte"); keyboard.send_keys("{ESC}"); time.sleep(.5)
    click(A,"Seitenleiste einklappen",ctype="Button"); time.sleep(1); r=find(A,"Updates: ",10,ctype="Button").rectangle(); ok("eingeklappt nur das Symbol", r.right-r.left<60, r.right-r.left); shot("leiste-zu")
def k3_sperrzeit_abstand():
    nav("set"); time.sleep(1); f=[]
    for k in(1,3,5,7,10):
        r=find(A,f"Nach {k} Minute{'' if k==1 else 'n'} sperren",10,exact=True).rectangle(); f.append(r)
    ab=[b.left-a.right for a,b in zip(f,f[1:])]; ok("Zeitfelder: 2 px Platz dazwischen", all(1<=x<=3 for x in ab), ab)
    for i,k in enumerate((1,3,5,7,10)):
        r=f[i]; press((r.left+r.right)//2,(r.top+r.bottom)//2); time.sleep(.6)
        ok(f"Klick auf {k} wählt {k}", bool(find(A,"Übernehmen",2))==(k!=5))
        n=f[i+1] if i<4 else f[i-1]; mouse.move(coords=((n.left+n.right)//2,(n.top+n.bottom)//2)); time.sleep(.5); shot(f"zeit-{k}-maus-daneben",sofort=True)
    nav("list")

def k4_kopiersperre():
    nav("list"); time.sleep(.6); setze=lambda: (clip_set("vorher"),time.sleep(.3)); u=ctypes.windll.user32
    def pfeil(): e=[e for c,nm,e in els(A) if c=="Button" and nm=="Details"][-1]; return mitte(e)
    def knopf(n): return find(A,n,5,ctype="Button")
    def tipp(x,y): u.SetCursorPos(x,y); time.sleep(.06); u.mouse_event(2,0,0,0,0); time.sleep(.05); u.mouse_event(4,0,0,0,0)
    setze(); zweimal(*pfeil()); ok("Doppelklick auf den Pfeil öffnet", offen_eintrag()); time.sleep(1); ok("Doppelklick auf den Pfeil kopiert nichts", clip()=="vorher", clip()); time.sleep(1)
    ziele={n:mitte(knopf(n)) for n in("Benutzername kopieren","Passwort kopieren")}; click(A,"Zurück",ctype="Button"); time.sleep(1)
    for n,wert in(("Benutzername kopieren","nutzer77"),("Passwort kopieren","Abc-12345-x")):
        setze(); p=pfeil(); clear_front(); tipp(*p); t=time.time(); time.sleep(.55); shot("ring",sofort=True); 
        while time.time()-t<.9: time.sleep(.01)
        tipp(*ziele[n]); d=time.time()-t; e=knopf(n); print("SPERRE",n,"Klick nach s",round(d,2)); time.sleep(.6); ok(f"{n}: nach {d:.1f} s noch gesperrt", clip()=="vorher", clip())
        ok(f"{n}: danach frei", bool(wait(lambda: knopf(n).is_enabled(),4)), round(time.time()-t,2)); print("FREI nach s höchstens",round(time.time()-t,2)); time.sleep(.3); tipp(*ziele[n]); ok(f"{n}: kopiert dann", bool(wait(lambda: clip()==wert,5)), clip()); shot("kopiert"); click(A,"Zurück",ctype="Button"); time.sleep(1)
    # Beim zweiten Öffnen gilt die Sperre wieder, nach dem Minimieren bleibt sie nicht hängen.
    setze(); tipp(*pfeil()); h=win(A).handle; time.sleep(.3); u.ShowWindow(h,6); time.sleep(3); u.ShowWindow(h,9); time.sleep(1); ok("nach dem Minimieren nicht mehr gesperrt", bool(wait(lambda: knopf("Passwort kopieren").is_enabled(),4))); shot("nach-minimieren"); click(A,"Zurück",ctype="Button"); time.sleep(.6)
    click(A,"Neuer Eintrag",ctype="Button"); put(A,0,"Drittes"); put(A,1,"frisch"); ok("neuer Eintrag ohne Sperre", knopf("Benutzername kopieren").is_enabled()); shot("neu")
