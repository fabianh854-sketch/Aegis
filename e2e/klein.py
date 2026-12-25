# Kleine Änderungen an der Oberfläche für v0.4.7: Text am Update-Symbol, Doppelklick auf Einträge.
import time
from drv import *
def zweimal(x,y):
    clear_front(); mouse.move(coords=(x,y)); time.sleep(.3)
    for _ in range(2): mouse.press(coords=(x,y)); time.sleep(.05); mouse.release(coords=(x,y)); time.sleep(.08)
    time.sleep(1.2)
def mitte(e): r=e.rectangle(); return (r.left+r.right)//2,(r.top+r.bottom)//2
def offen_eintrag(): return find(A,"Zurück",2,ctype="Button") is not None
def k1_doppelklick():
    nav("list"); click(A,"Neuer Eintrag",30,ctype="Button"); put(A,0,"Zweites"); put(A,1,"nutzer77"); put(A,2,"Abc-12345-x"); click(A,"Speichern",ctype="Button"); has(A,"Zweites",10); time.sleep(1); shot("liste")
    for was in("Zweites","nutzer77","Fläche"):
        x,y=mitte(find(A,"Zweites" if was=="Fläche" else was,10,exact=True,ctype="Text"))
        if was=="Fläche": x=win(A).rectangle().left+500; y+=8
        press(x,y); time.sleep(1); ok(f"{was}: ein Klick öffnet nicht", not offen_eintrag(), alltext()[:300]); zweimal(x,y); ok(f"{was}: Doppelklick öffnet den richtigen Eintrag", offen_eintrag() and any("Zweites" in (e.iface_value.CurrentValue or "") or "Zweites"==e.element_info.name for e in edits(A)) or "Zweites" in alltext(), alltext()[:400]); shot("offen"); click(A,"Zurück",ctype="Button"); time.sleep(1)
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
