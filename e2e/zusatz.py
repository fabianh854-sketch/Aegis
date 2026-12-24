# Zusatznummer auf echtem Windows. Läuft als Teil von full.py; dessen Helfer kommen über zusatz.__dict__ dazu.
import ctypes, ctypes.wintypes as W, os, re, shutil, struct, subprocess, sys, time
from pathlib import Path
KEYF=Path(__import__("os").environ["LOCALAPPDATA"])/"Aegis"/"vault-key.dat"
ALPH="0123456789ABCDEFGHJKMNPQRSTVWXYZ"; CODES=[]
GB=re.compile(rb"(?:[%s]{4}[ \n]){7}[%s]{4}"%(ALPH.encode(),ALPH.encode()))
G=re.compile(r"(?:[%s]{4}[ \n]){7}[%s]{4}"%(ALPH,ALPH))
def number(code):
    n=0
    for c in code: n=n*32+ALPH.index(c)
    return ((n>>12)&((1<<128)-1)).to_bytes(16,"big")
def fmt(): return (DATA/"vault.aegis").read_bytes()[4]
def key(master, code=None):
    from argon2.low_level import ffi, Type, core
    d=(DATA/"vault.aegis").read_bytes(); m,t,p=struct.unpack("<III",d[5:17]); sec=number(code) if code else b""
    out=ffi.new("uint8_t[]",32); P=ffi.new("uint8_t[]",master.encode()); S=ffi.new("uint8_t[]",d[17:33]); K=ffi.new("uint8_t[]",sec) if sec else ffi.NULL
    c=ffi.new("argon2_context *",dict(version=0x13,out=out,outlen=32,pwd=P,pwdlen=len(master),salt=S,saltlen=16,secret=K,secretlen=len(sec),ad=ffi.NULL,adlen=0,t_cost=t,m_cost=m,lanes=p,threads=1,allocate_cbk=ffi.NULL,free_cbk=ffi.NULL,flags=0))
    assert core(c,Type.ID.value)==0; return bytes(ffi.buffer(out,32))
def opens(k):
    import nacl.bindings as nb
    d=(DATA/"vault.aegis").read_bytes(); n=60 if d[4]==2 else 57
    try: nb.crypto_aead_xchacha20poly1305_ietf_decrypt(d[n:],d[:n],d[33:57],k); return True
    except Exception: return False
# ---- Arbeitsspeicher von aegis.exe durchsuchen
class MBI(ctypes.Structure): _fields_=[("Base",ctypes.c_void_p),("AllocBase",ctypes.c_void_p),("AllocProt",W.DWORD),("Part",W.WORD),("Size",ctypes.c_size_t),("State",W.DWORD),("Protect",W.DWORD),("Type",W.DWORD)]
def regions():
    k=ctypes.WinDLL("kernel32"); k.OpenProcess.restype=ctypes.c_void_p; k.VirtualQueryEx.restype=ctypes.c_size_t
    h=ctypes.c_void_p(k.OpenProcess(0x410,False,procs("aegis.exe")[0].pid)); a=0; m=MBI()
    while k.VirtualQueryEx(h,ctypes.c_void_p(a),ctypes.byref(m),ctypes.sizeof(m)):
        if m.State==0x1000 and not m.Protect&0x101:
            b=ctypes.create_string_buffer(m.Size); got=ctypes.c_size_t()
            if k.ReadProcessMemory(h,ctypes.c_void_p(a),b,ctypes.c_size_t(m.Size),ctypes.byref(got)): yield b.raw
        a=(m.Base or 0)+m.Size
        if a>=0x7fffffff0000: break
    k.CloseHandle(h)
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
def needles(code, k=None):
    g=" ".join(code[i:i+4] for i in range(0,16,4))+"\n"+" ".join(code[i:i+4] for i in range(16,32,4)); r={}
    for name,t,step in (("roh",code,4),("gruppiert",g,5),("klein",code.lower(),4)):
        for i in range(0,len(t)-8,step):
            r[f"{name}{i}"]=t[i:i+9].encode() if name=="gruppiert" else t[i:i+8].encode(); r[f"{name}{i}/16"]=t[i:i+8].encode("utf-16le")
    r["nummer-a"]=number(code)[:8]; r["nummer-b"]=number(code)[8:]
    if k: r["schluessel-a"]=k[:12]; r["schluessel-b"]=k[16:28]
    return r
def clean(name, code, k):
    time.sleep(1.5); h,i=scan(needles(code,k)); ok("Arbeitsspeicher: "+name+": nichts von Code, Nummer oder Schlüssel", not h, (i,h))
# ---- Bedienung
def down():
    r=win(A).rectangle(); mouse.move(coords=(r.left+450,r.top+350)); time.sleep(.3)
    for _ in range(12): mouse.scroll(coords=(r.left+450,r.top+350), wheel_dist=-1); time.sleep(.05)
    time.sleep(1.5)
def up():
    r=win(A).rectangle(); mouse.move(coords=(r.left+450,r.top+350)); time.sleep(.3)
    for _ in range(14): mouse.scroll(coords=(r.left+450,r.top+350), wheel_dist=1); time.sleep(.05)
    time.sleep(1.5)
def panel(button):
    nav("list"); nav("set"); time.sleep(.6); down(); click(A,button,exact=True,ctype="Button"); time.sleep(1.2)
def visible(name):
    e=find(A,name,5,exact=True,ctype="Button"); r=win(A).rectangle(); b=e.rectangle(); ok(f"„{name}“ ist ohne Rollen zu sehen", b.top>=r.top+110 and b.bottom<=r.bottom, (b.top-r.top,b.bottom-r.top))
def shown():
    """Andere Programme bekommen den Code nicht mehr zu sehen, auch dieser Test nicht: Er holt ihn aus dem Arbeitsspeicher."""
    if not has(A,"nicht vorgelesen",20): dump(A); shot("kein-code"); raise RuntimeError("kein Notfallcode zu sehen")
    c={re.sub(rb"\s",b"",x).decode() for d in regions() for x in GB.findall(d)}; ok("genau ein Code wird angezeigt", len(c)==1, len(c)); code=c.pop()
    for _ in range(5): t=alltext()
    ok("mitlesende Programme bekommen den Code nicht", not any(code[i:i+4] in t for i in range(4,32,4))); return code
def locked(): nav("lock"); return has(A,"Gib deine PIN ein",8)
def unlock(): put(A,0,PIN); keyboard.send_keys("{ENTER}"); return has(A,"Testkonto",20)
def turn(plan_button=None, last="Einschalten"):
    """Vom Master-Passwort bis zum Notfallcode und wieder abtippen."""
    put(A,0,MASTER); click(A,"Weiter",exact=True,ctype="Button"); code=shown(); shot("aufschreiben"); visible("Ich habe ihn aufgeschrieben")
    h,i=scan(needles(code)); ok("Gegenprobe: angezeigter Code wird im Arbeitsspeicher gefunden", h, i)
    clip_set("vorher"); r=win(A).rectangle(); e=find(A,"Ich habe ihn",5).rectangle(); mouse.press(coords=(r.left+300,e.top-140)); mouse.move(coords=(r.left+620,e.top-140)); mouse.release(coords=(r.left+620,e.top-140)); keyboard.send_keys("^a^c"); time.sleep(.5); ok("angezeigter Code lässt sich nicht kopieren", clip()=="vorher", clip())
    click(A,"Ich habe ihn",ctype="Button"); time.sleep(1); ok("Feld zum Abtippen ist da, Aegis läuft", len(procs("aegis.exe"))==1 and len(edits(A))==1); before=(DATA/"vault.aegis").read_bytes(); v=lambda: edits(A)[0].iface_value.CurrentValue or ""
    keyboard.send_keys("^v"); time.sleep(.5); ok("Einfügen geht beim Abtippen nicht", v()=="", v())
    keyboard.send_keys(code[:31]+("0" if code[31]!="0" else "1"),pause=.03); time.sleep(.6); click(A,last,exact=True,ctype="Button"); ok("Vertipper wird gemeldet, nichts geändert", has(A,"Vertipper",8) and (DATA/"vault.aegis").read_bytes()==before, alltext()[-200:]); shot("vertipper")
    click_el(edits(A)[0]); keyboard.send_keys("^{END}{BACKSPACE}"+code[31]); time.sleep(.5); ok("mitlesende Programme bekommen beim Abtippen nur Punkte", re.sub(r"\s","",v())=="•"*32, v()); keyboard.send_keys("^a^c"); time.sleep(.4); ok("aus dem Feld lässt sich nichts kopieren", clip()=="vorher", clip())
    click(A,last,exact=True,ctype="Button"); return code
def clip_set(t):
    import win32clipboard as c
    c.OpenClipboard(); c.EmptyClipboard(); c.SetClipboardText(t,13); c.CloseClipboard()
def files_clean(code,k):
    bad=[]
    for d in (DATA,KEYF.parent):
        for f in d.rglob("*"):
            if f.is_file() and f.name!="running.lock" and any(v in f.read_bytes() for v in needles(code,k).values()): bad.append(f.name)
    ok("in den Dateien von Aegis steht nichts davon lesbar", not bad, bad)
def z1_update_aendert_nichts():
    p1_erster_start(); ok("Tresor bleibt nach dem Update Format 1, ohne vault-key.dat", fmt()==1 and not KEYF.exists()); ok("öffnet sich allein mit dem Master-Passwort (unabhängig nachgerechnet)", opens(key(MASTER)))
def z2_einschalten():
    shutil.copy(DATA/"vault.aegis", r"C:\t\ohne.aegis"); panel("Einschalten"); shot("warnung"); visible("Weiter")
    code=turn(); ok("eingeschaltet", has(A,"Zusatznummer eingeschaltet",15), alltext()[-300:]); shot("eingeschaltet"); CODES.append(code)
    ok("Tresor und Sicherung haben Format 2", fmt()==2 and (DATA/"vault.aegis.bak").read_bytes()[4]==2); ok("vault-key.dat ist da", KEYF.is_file()); ok("Karte „Verschlüsselung“ nennt Format 2", "vault.aegis · v2" in alltext(), alltext()[-300:])
    k=key(MASTER,code); ok("Datei öffnet mit Master-Passwort und Nummer", opens(k)); ok("Datei öffnet nicht mit dem Master-Passwort allein", not opens(key(MASTER)))
    files_clean(code,k); h,i=scan(needles(code)); ok("offen: Code und Nummer sind schon weg", not h, (i,h)); h,i=scan(needles(code,k)); ok("Gegenprobe: Schlüssel der offenen Sitzung wird gefunden", "schluessel-a" in h, (i,h))
    ok("gesperrt", locked()); clean("nach dem Sperren",code,k); ok("PIN entsperrt wie bisher", unlock())
def z3_neustart():
    schliessen(); start_app(); skip_splash(); find(A,"Tresor entsperren",15); ok("Start fragt nur nach dem Master-Passwort", len(edits(A))==1 and "Notfallcode" not in alltext(), alltext()); ok("Master-Passwort öffnet", not oeffnen(MASTER) and has(A,"Testkonto",20), alltext())
    click(A,"Details",ctype="Button"); put(A,1,"nach-zusatz"); click(A,"Speichern",ctype="Button"); ok("Speichern geht", has(A,"nach-zusatz",8) and fmt()==2)
def z4_anzeigen_und_auto_sperre():
    code=CODES[-1]; nav("set"); time.sleep(.6); up(); click(A,"Nach 1 Minute sperren",exact=True); click(A,"Übernehmen",ctype="Button"); panel("Verwalten"); shot("verwalten"); click(A,"Notfallcode anzeigen",exact=True,ctype="Button"); time.sleep(1.2); visible("Anzeigen"); shot("anzeigen")
    put(A,0,MASTER); put(A,1,"840217"); click(A,"Anzeigen",exact=True,ctype="Button"); ok("falsche PIN zeigt nichts", has(A,"Falsche PIN",15) and "nicht vorgelesen" not in alltext(), alltext()[-200:])
    put(A,0,"falsches-wort-1"); put(A,1,PIN); click(A,"Anzeigen",exact=True,ctype="Button"); ok("falsches Master-Passwort zeigt nichts", has(A,"Falsches Master-Passwort",15) and "nicht vorgelesen" not in alltext(), alltext()[-200:])
    put(A,0,MASTER); put(A,1,PIN); click(A,"Anzeigen",exact=True,ctype="Button"); ok("derselbe Code wird wieder gezeigt", shown()==code); shot("code"); t=time.time()
    nav("list"); time.sleep(1.5); h,i=scan(needles(code)); ok("Einstellungen verlassen: Code ist weg", not h, (i,h)); nav("set"); time.sleep(1); ok("und steht nicht mehr da", "nicht vorgelesen" not in alltext())
    panel("Verwalten"); click(A,"Notfallcode anzeigen",exact=True,ctype="Button"); time.sleep(1); put(A,0,MASTER); put(A,1,PIN); click(A,"Anzeigen",exact=True,ctype="Button"); shown(); t=time.time()
    ok("sperrt auch mit angezeigtem Code nach 1 Minute", wait(lambda: "Gib deine PIN ein" in alltext(),75), f"{time.time()-t:.0f} s"); clean("automatisch gesperrt, während der Code zu sehen war",code,key(MASTER,code)); unlock()
    nav("set"); time.sleep(.6); up(); click(A,"Nach 5 Minuten sperren",exact=True); click(A,"Übernehmen",ctype="Button")
def z5_altes_aegis():
    schliessen(); before=(sha(DATA/"vault.aegis"),sha(KEYF)); subprocess.Popen([r"C:\oldrel\aegis.exe"]); win(A,40); skip_splash(); click(A,"Später",6,ctype="Button") if find(A,"Später",6,ctype="Button") else None
    put(A,0,MASTER); keyboard.send_keys("{ENTER}"); ok("v@REL@ öffnet den Tresor nicht und sagt warum", has(A,"Format-Version",20), alltext()); shot("altes-aegis"); schliessen(); ok("v@REL@ ändert nichts", before==(sha(DATA/"vault.aegis"),sha(KEYF)))
    start_app(); ok("neue Version öffnet danach wie immer", not oeffnen(MASTER) and has(A,"Testkonto",20))
PS=r'''Add-Type -AssemblyName System.Security
try { $b=[IO.File]::ReadAllBytes('C:\t\share\vault-key.dat'); $n=[BitConverter]::ToUInt16($b,25); $d=[Security.Cryptography.ProtectedData]::Unprotect([byte[]]$b[27..(26+$n)],[Text.Encoding]::ASCII.GetBytes('ZWECK'),'CurrentUser'); $r='OK '+[BitConverter]::ToString($d) } catch { $r='FEHLER '+$_.Exception.Message }
try { $z=[Text.Encoding]::ASCII.GetBytes('probe'); $e=[Security.Cryptography.ProtectedData]::Unprotect([Security.Cryptography.ProtectedData]::Protect([byte[]](1,2,3),$z,'CurrentUser'),$z,'CurrentUser'); $s='EIGENES-GEHT' } catch { $s='EIGENES-GEHT-NICHT '+$_.Exception.Message }
[IO.File]::WriteAllText('AUS',"$env:USERNAME $r | $s")'''
def z6_fremdes_konto():
    sh=Path(r"C:\t\share"); sh.mkdir(exist_ok=True); shutil.copy(KEYF,sh/"vault-key.dat"); subprocess.run(["icacls",str(sh),"/grant","*S-1-1-0:(OI)(CI)F","/T"],capture_output=True)
    env={k:v for k,v in os.environ.items() if k.upper()!="PSMODULEPATH"}; go=lambda c: print(subprocess.run(c,env=env,capture_output=True,text=True,errors="replace",stdin=subprocess.DEVNULL,timeout=90))
    def run(name,zweck,out,other):
        (sh/f"{name}.ps1").write_text(PS.replace("ZWECK",zweck).replace("AUS",str(sh/out)),"utf-8"); cmd=f"powershell -NoProfile -ExecutionPolicy Bypass -File {sh/(name+'.ps1')}"
        if other: go(["powershell","-NoProfile","-NonInteractive","-Command",f"$c=New-Object Management.Automation.PSCredential('.\\fremd',(ConvertTo-SecureString 'Zw3!probe-Lauf' -AsPlainText -Force)); Start-Process powershell -Credential $c -WorkingDirectory C:\\ -LoadUserProfile -Wait -ArgumentList '-NoProfile -ExecutionPolicy Bypass -File {sh/(name+'.ps1')}'"])
        else: go(cmd)
        f=sh/out; return f.read_text("utf-8") if f.exists() else "keine Ausgabe"
    own=run("a","aegis-extra-key-v1","a.txt",False); f=KEYF.read_bytes(); n=int.from_bytes(f[25:27],"little"); num=number(CODES[-1]); ok("Gegenprobe: eigenes Konto kann den Schlüssel in vault-key.dat lesen", " OK " in own, own[:40])
    import nacl.bindings as nb; k=bytes.fromhex(own.split(" OK ")[1].split(" | ")[0].strip().replace("-","")); items=nb.crypto_aead_xchacha20poly1305_ietf_decrypt(f[27+n:],f[:1],f[1:25],k); ok("Windows bekommt nur einen Zufallsschlüssel, erst damit kommt die Nummer heraus", len(k)==32 and num not in f+k and num[:8] not in k and items[-16:]==num and len(items)==20)
    w=run("b","aegis-vault-state-v1","b.txt",False); ok("anderer Zweck: nicht lesbar", " FEHLER " in w, w)
    n=subprocess.run(["net","user","fremd","Zw3!probe-Lauf","/add"],capture_output=True,text=True,errors="replace",stdin=subprocess.DEVNULL,timeout=60); ok("zweites Windows-Konto angelegt", n.returncode==0, n); f=run("c","aegis-extra-key-v1","c.txt",True); ok("anderes Windows-Konto kann vault-key.dat nicht lesen", f.startswith("fremd FEHLER") and f.endswith("| EIGENES-GEHT"), f)
def z7_wechseln():
    old=CODES[-1]; kold=key(MASTER,old); shutil.copy(DATA/"vault.aegis", r"C:\t\alter-code.aegis"); panel("Verwalten"); click(A,"Neuen Notfallcode erzeugen",exact=True,ctype="Button"); time.sleep(1.2); shot("neuer-code"); visible("Weiter")
    code=turn(last="Code wechseln"); ok("Code gewechselt", has(A,"Neuer Notfallcode gilt",15), alltext()[-300:]); ok("neuer Code ist ein anderer", code!=old and code[:4]!=old[:4]); CODES.append(code)
    k=key(MASTER,code); ok("Datei öffnet nur mit der neuen Nummer", opens(k) and not opens(key(MASTER,old))); locked(); clean("alter Code nach dem Wechsel",old,kold); clean("neuer Code nach dem Wechsel",code,k); ok("PIN entsperrt nach dem Wechsel", unlock())
def z8_datei_ohne_nummer():
    schliessen(); shutil.copy(DATA/"vault.aegis", r"C:\t\jetzt.aegis"); shutil.copy(r"C:\t\ohne.aegis", DATA/"vault.aegis"); start_app(); master_unlock(); shot("ohne-nummer"); ok("untergeschobene Datei ohne Zusatznummer wird abgelehnt", "nicht angenommen" in alltext() and not find(A,"Testkonto",1), alltext())
    schliessen(); shutil.copy(r"C:\t\jetzt.aegis", DATA/"vault.aegis"); start_app(); ok("richtige Datei öffnet", not oeffnen(MASTER) and has(A,"Testkonto",20), alltext())
def z10_backup_ohne_nummer_und_reste():
    code=CODES[-1]; schliessen(); plain=Path(r"C:\t\ohne.aegis").read_bytes(); keys=KEYF.read_bytes(); KEYF.unlink(); before=(DATA/"vault.aegis").read_bytes()
    left=[DATA/"vault.aegis.0011223344556677.tmp",DATA/"vault.aegis.bak.0011223344556677.tmp",KEYF.with_name("vault-key.dat.0011223344556677.tmp")]
    for f,d in zip(left,(plain,plain,keys)): f.write_bytes(d)
    start_app(); skip_splash(); click(A,"Backup wiederherstellen"); time.sleep(1); click(A,"Andere Datei wählen",ctype="Button"); time.sleep(3); keyboard.send_keys(r"C:\t\ohne.aegis{ENTER}"); time.sleep(2)
    put(A,0,MASTER); put(A,1,PIN); click(A,"Backup prüfen",ctype="Button"); ok("Warnung: Zusatznummer ist nach diesem Backup aus", has(A,"Die Zusatznummer ist danach aus",30), alltext()); shot("backup-ohne-nummer"); visible("Wiederherstellen")
    click(A,"Abbrechen"); ok("Abbrechen ändert nichts", has(A,"Notfallcode (beginnt mit",10) and (DATA/"vault.aegis").read_bytes()==before and all(f.exists() for f in left), alltext())
    put(A,0,MASTER); typecode(1,code); keyboard.send_keys("{ENTER}"); ok("Master-Passwort und Code öffnen", has(A,"Testkonto",30), alltext()); time.sleep(1); ok("Hilfsdateien eines Absturzes sind weg, Nummer ist gespeichert", not any(f.exists() for f in left) and KEYF.is_file(), [f.name for f in left if f.exists()])
    for f in left[:2]: f.write_bytes(plain)
def z9_ausschalten():
    code=CODES[-1]; panel("Verwalten"); click(A,"Ausschalten",exact=True,ctype="Button"); time.sleep(1.2); put(A,0,MASTER); shot("ausschalten"); click(A,"Ausschalten",exact=True,ctype="Button"); ok("ausgeschaltet", has(A,"Zusatznummer ausgeschaltet",15), alltext()[-300:])
    ok("Karte „Verschlüsselung“ nennt wieder Format 1", "vault.aegis · v1" in alltext(), alltext()[-300:]); ok("Tresor und Sicherung wieder Format 1, vault-key.dat weg", fmt()==1 and (DATA/"vault.aegis.bak").read_bytes()[4]==1 and not KEYF.exists()); ok("keine Hilfsdateien mehr da", not list(DATA.glob("*.tmp")) and not list(KEYF.parent.glob("*.tmp"))); ok("öffnet allein mit dem Master-Passwort", opens(key(MASTER))); locked(); clean("nach dem Ausschalten",code,key(MASTER)); ok("PIN entsperrt nach dem Ausschalten", unlock())
    schliessen(); start_app(); ok("Neustart nach dem Ausschalten", not oeffnen(MASTER) and has(A,"Testkonto",20))
def typecode(i,code): click_el(edits(A)[i]); keyboard.send_keys("^a{BACKSPACE}"); keyboard.send_keys(code.lower(),pause=.03); time.sleep(.5)
def n1_nummer_fehlt():
    code=CODES[-1]; schliessen(); KEYF.unlink(); start_app(); skip_splash(); find(A,"Tresor entsperren",15); shot("nummer-fehlt"); ok("ohne vault-key.dat fragt Aegis nach dem Notfallcode", f"Notfallcode (beginnt mit {code[:4]})" in alltext() and len(edits(A))==2, alltext())
    put(A,0,MASTER); keyboard.send_keys("{ENTER}"); ok("ohne Code geht es nicht", has(A,"Bitte auch den Notfallcode",10)); typecode(1,code[:31]+("0" if code[31]!="0" else "1")); keyboard.send_keys("{ENTER}"); ok("Vertipper zählt nicht als Fehlversuch", has(A,"Vertipper",10) and not list(DATA.glob("*.tries")), [p.name for p in DATA.iterdir()])
    typecode(1,code); w=[e.iface_value.CurrentValue or "" for e in edits(A)][1]; ok("Sperrbildschirm gibt nur Punkte heraus", re.sub(r"\s","",w)=="•"*32, w); keyboard.send_keys("{ENTER}"); ok("Master-Passwort und Code öffnen", has(A,"Testkonto",30), alltext()); ok("Nummer ist wieder gespeichert", KEYF.is_file()); time.sleep(1); locked(); clean("mit dem Code entsperrt, dann gesperrt",code,key(MASTER,code)); unlock()
def n2_neuer_pc():
    code=CODES[-1]; schliessen(); shutil.copy(DATA/"vault.aegis", r"C:\t\usb.aegis"); shutil.rmtree(DATA); shutil.rmtree(KEYF.parent); start_app(); skip_splash(); click(A,"Vorhandenen Tresor importieren"); time.sleep(1)
    click(A,"Andere Datei wählen",ctype="Button"); time.sleep(3); keyboard.send_keys(r"C:\t\usb.aegis{ENTER}"); time.sleep(2); shot("import"); ok("Import fragt nach dem Notfallcode", f"beginnt mit {code[:4]}" in alltext() and len(edits(A))==3, alltext())
    put(A,0,MASTER); put(A,1,PIN); click(A,"Backup prüfen",ctype="Button"); ok("Import ohne Code geht nicht", has(A,"Bitte auch den Notfallcode",10), alltext()); typecode(2,code); click(A,"Backup prüfen",ctype="Button"); has(A,"Dieses Backup nehmen",30); shot("import-stand"); click(A,"Wiederherstellen",exact=True,ctype="Button")
    ok("Tresor auf dem neuen PC", has(A,"Testkonto",20) and fmt()==2 and KEYF.is_file(), alltext()); schliessen(); start_app(); ok("danach reicht dort das Master-Passwort", not oeffnen(MASTER) and has(A,"Testkonto",20), alltext())
def n3_deinstallieren_behaelt():
    schliessen(); uninstall(); ok("Deinstallieren behält Tresor und Zusatznummer", (DATA/"vault.aegis").is_file() and KEYF.is_file() and STATE.is_file())
    wizard(NEU+r"\setup.exe"); has(S,"ist installiert",30); wizard_end(); win(A,30); ok("neu installiert: öffnet ohne Notfallcode", not oeffnen(MASTER) and has(A,"Testkonto",20), alltext())
def n4_tresor_loeschen():
    nav("set"); time.sleep(.6); toggle("Tresor nach 5"); click(A,"Löschen einschalten"); keep=Path(r"C:\t\keep"); shutil.copytree(DATA,keep/"r"); schliessen(); shutil.copytree(KEYF.parent,keep/"l"); start_app()
    for i in range(5): skip_splash(); put(A,0,"falsch-falsch-%d"%i); keyboard.send_keys("{ENTER}"); time.sleep(1); wait(lambda: "Wird" not in alltext(),30); time.sleep(1)
    ok("Löschen nach 5 falschen Master-Passwörtern löscht auch die Zusatznummer", not list(DATA.glob("vault.aegis*")) and not KEYF.exists(), [p.name for p in KEYF.parent.iterdir()]); schliessen()
    for a,b in ((keep/"r",DATA),(keep/"l",KEYF.parent)): shutil.copytree(a,b,dirs_exist_ok=True)
def n5_alles_loeschen(): start_app(); schliessen(); uninstall(all_=True); ok("„Alles löschen“ entfernt auch die Zusatznummer", not DATA.exists() and not KEYF.exists())

def zeigen(master,p): put(A,0,master); put(A,1,p); click(A,"Anzeigen",exact=True,ctype="Button"); time.sleep(3)
def anzeigen_auf(): panel("Verwalten"); click(A,"Notfallcode anzeigen",exact=True,ctype="Button"); time.sleep(1.2)
def b1_pin_bremse_beim_anzeigen():
    anzeigen_auf(); zeigen(MASTER,"4829"); ok("zu kurze PIN: nur ein Hinweis", has(A,"Eine PIN hat 6 bis 12 Ziffern",5), alltext()[:400])
    for i in range(3):
        zeigen(MASTER,"8402%d7"%i)
        if i==0: ok("falsche PIN beim Anzeigen zählt, noch 4 Versuche", "Falsche PIN" in alltext() and "noch 4 Versuche" in alltext(), alltext()[:400])
    locked(); pin("840237"); ok("Sperrbildschirm zählt weiter: noch 1 Versuch", has(A,"noch 1 Versuch,",10), alltext()); ok("richtige PIN entsperrt", unlock()); anzeigen_auf()
    for i in range(5): zeigen(MASTER,"8402%d7"%i)
    t=time.time(); ok("nach 5 falschen PINs Wartezeit statt „Anzeigen“, kein Code", ohne_knopf("Anzeigen") and "nicht vorgelesen" not in alltext(), alltext()[:400]); locked(); ok("die Wartezeit gilt auch im Sperrbildschirm", ohne_knopf("Entsperren"), alltext())
    ok("Wartezeit endet nach etwa 60 s", wait(lambda: find(A,"Entsperren",.5,exact=True,ctype="Button"),80) and time.time()-t>45, f"{time.time()-t:.0f} s"); ok("danach entsperrt die PIN", unlock())
    anzeigen_auf(); zeigen(MASTER,PIN); ok("und der Code lässt sich zeigen", shown()==CODES[-1]); locked(); clean("nach Fehlversuchen und Anzeigen",CODES[-1],key(MASTER,CODES[-1])); unlock()
def b2_vorbereitet_dann_master_neu():
    """Neuer Notfallcode ist vorbereitet, dann wird das Master-Passwort geändert: Das alte darf nicht zurückkommen."""
    old=CODES[-1]; N="Zweites-Probe-Wort-7!"; panel("Verwalten"); click(A,"Neuen Notfallcode erzeugen",exact=True,ctype="Button"); time.sleep(1.2); put(A,0,MASTER); click(A,"Weiter",exact=True,ctype="Button"); neu=shown(); ok("neuer Code ist vorbereitet", neu!=old)
    up(); r=win(A).rectangle(); mouse.move(coords=(r.left+450,r.top+350))
    for _ in range(12):
        e=find(A,"Master-Passwort ändern",3,exact=True,ctype="Button"); b=e.rectangle()
        if b.top>r.top+120 and b.bottom<r.bottom-20: break
        mouse.scroll(coords=(r.left+450,r.top+350), wheel_dist=-1); time.sleep(1)
    click_el(e); time.sleep(1.5); put(A,0,MASTER); put(A,1,N); put(A,2,N); click(A,"Speichern",exact=True,ctype="Button"); ok("Master-Passwort geändert", has(A,"Master-Passwort geändert",15), alltext()[:300]); time.sleep(1); shot("master-neu-karte-zu")
    ok("vorbereiteter Code ist weg", "nicht vorgelesen" not in alltext() and find(A,"Verwalten",3,exact=True,ctype="Button") is not None, alltext()[-300:]); ok("Datei öffnet mit neuem Passwort und bisherigem Code", opens(key(N,old)) and not opens(key(MASTER,old)) and not opens(key(MASTER,neu)) and not opens(key(N,neu)))
    locked(); clean("vorbereiteter, verworfener Code",neu,None); clean("bisheriger Code, altes Passwort",old,key(MASTER,old)); ok("PIN entsperrt", unlock()); schliessen(); start_app(); ok("das neue Master-Passwort öffnet nach Neustart", not oeffnen(N) and has(A,"Testkonto",20), alltext()); b2_vorbereitet_dann_master_neu.neu=N
def b3_master_bremse():
    M=b2_vorbereitet_dann_master_neu.neu; panel("Verwalten"); click(A,"Ausschalten",exact=True,ctype="Button"); time.sleep(1.2)
    for i in range(5): put(A,0,"falsch-falsch-%d"%i); click(A,"Ausschalten",exact=True,ctype="Button"); time.sleep(3)
    t=time.time(); ok("nach 5 falschen Master-Passwörtern Wartezeit statt „Ausschalten“", ohne_knopf("Ausschalten"), alltext()[:400]); ok("Tresor ist noch da, weiter mit Nummer", fmt()==2 and KEYF.is_file()); locked(); ok("PIN entsperrt trotzdem", unlock()); nav("set"); time.sleep(1); up(); r=win(A).rectangle()
    for _ in range(12):
        e=find(A,"Master-Passwort ändern",3,exact=True,ctype="Button"); b=e.rectangle()
        if b.top>r.top+120 and b.bottom<r.bottom-20: break
        mouse.scroll(coords=(r.left+450,r.top+350), wheel_dist=-1); time.sleep(1)
    click_el(e); time.sleep(1.5); ok("dieselbe Wartezeit gilt für „Master-Passwort ändern“", ohne_knopf("Speichern") and time.time()-t<55, f"{time.time()-t:.0f} s")
    panel("Verwalten"); click(A,"Ausschalten",exact=True,ctype="Button"); time.sleep(1.2); ok("Wartezeit endet von selbst", wait(lambda: find(A,"Ausschalten",.5,exact=True,ctype="Button"),80), f"{time.time()-t:.0f} s"); put(A,len(edits(A))-1,M); click(A,"Ausschalten",exact=True,ctype="Button"); ok("danach lässt sich die Nummer ausschalten", has(A,"Zusatznummer ausgeschaltet",15) and fmt()==1 and not KEYF.exists(), alltext()[-300:]); ok("öffnet allein mit dem neuen Master-Passwort", opens(key(M)))
def z11_kopieren_mit_zusatznummer():
    """Kopieren startet kurz ein zweites aegis.exe: Es darf nichts von der Zusatznummer bekommen oder zurücklassen."""
    code=CODES[-1]; k=key(MASTER,code); datei=sha(DATA/"vault.aegis"),sha(KEYF)
    for i in range(3):
        nav("list"); time.sleep(.5); click(A,"Details",ctype="Button"); click(A,"Passwort kopieren",ctype="Button"); ok(f"mit Zusatznummer kopiert {i+1}", wait(lambda: clip()==SECRET,5)); click(A,"Zurück",ctype="Button"); time.sleep(.5)
        ok("Hilfsprozess ist beendet", wait(lambda: len(procs("aegis.exe"))==1,5)); h,j=scan(needles(code)); ok("offen, nach dem Kopieren: nichts von Code und Nummer", not h, (j,h))
        ok("gesperrt", locked()); ok("Zwischenablage ist beim Sperren leer", wait(lambda: not clip(),5)); clean(f"nach Kopieren und Sperren {i+1}",code,k)
        h,j=scan({"utf8":SECRET.encode(),"utf16":SECRET.encode("utf-16le")}); ok("Arbeitsspeicher: kopiertes Passwort ist weg", not h, (j,h)); ok("PIN entsperrt", unlock())
    ok("Tresor und vault-key.dat unverändert", datei==(sha(DATA/"vault.aegis"),sha(KEYF))); files_clean(code,k)
def w1_oft_wiederholen():
    for i in range(14):
        old=CODES[-1]; panel("Verwalten"); click(A,"Neuen Notfallcode erzeugen",exact=True,ctype="Button"); time.sleep(1.2); visible("Weiter"); put(A,0,MASTER); click(A,"Weiter",exact=True,ctype="Button"); code=shown(); visible("Ich habe ihn aufgeschrieben"); click(A,"Ich habe ihn",ctype="Button"); time.sleep(1); keyboard.send_keys(code,pause=.03); time.sleep(.5); click(A,"Code wechseln",exact=True,ctype="Button"); ok(f"Wechsel {i+1}", has(A,"Neuer Notfallcode gilt",15)); CODES.append(code)
        locked(); clean(f"Wechsel {i+1}, neuer Code",code,key(MASTER,code)); clean(f"Wechsel {i+1}, alter Code",old,None); unlock()
    for i in range(4):
        code=CODES[-1]; schliessen(); KEYF.unlink(); start_app(); skip_splash(); find(A,"Tresor entsperren",15); put(A,0,MASTER); typecode(1,code); keyboard.send_keys("{ENTER}"); ok(f"mit Code entsperrt {i+1}", has(A,"Testkonto",30)); locked(); clean(f"mit Code entsperrt {i+1}",code,key(MASTER,code)); unlock()
