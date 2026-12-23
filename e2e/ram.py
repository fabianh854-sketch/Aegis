# ram.py <test.exe>: Welcher Schritt lässt die Zusatznummer im Arbeitsspeicher liegen?
import ctypes, os, subprocess, sys
import ctypes.wintypes as W
sys.stdout.reconfigure(encoding="utf-8",line_buffering=True)
class MBI(ctypes.Structure): _fields_=[("Base",ctypes.c_void_p),("AllocBase",ctypes.c_void_p),("AllocProt",W.DWORD),("Part",W.WORD),("Size",ctypes.c_size_t),("State",W.DWORD),("Protect",W.DWORD),("Type",W.DWORD)]
def scan(pid,num):
    k=ctypes.WinDLL("kernel32"); k.OpenProcess.restype=ctypes.c_void_p; k.VirtualQueryEx.restype=ctypes.c_size_t
    h=ctypes.c_void_p(k.OpenProcess(0x410,False,pid)); a=0; m=MBI(); hits=[]
    while k.VirtualQueryEx(h,ctypes.c_void_p(a),ctypes.byref(m),ctypes.sizeof(m)):
        if m.State==0x1000 and not m.Protect&0x101:
            b=ctypes.create_string_buffer(m.Size); got=ctypes.c_size_t()
            if k.ReadProcessMemory(h,ctypes.c_void_p(a),b,ctypes.c_size_t(m.Size),ctypes.byref(got)):
                d=b.raw; last=-99
                for i in (range(0,11) if len(num)==16 else range(0,len(num)-7,8)):
                    w=num[i:i+(6 if len(num)==16 else 8)]; p=d.find(w)
                    while p>=0:
                        if abs(p-i-last)>0: hits.append((hex(a+p-i),hex(m.AllocBase or 0),hex(m.Type),hex(m.Protect),i,d[max(0,p-i-32):p-i+32].hex(" ",8))); last=p-i
                        p=d.find(w,p+1)
        a=(m.Base or 0)+m.Size
        if a>=0x7fffffff0000: break
    k.CloseHandle(h); return hits
bad={}
for v,n in (("gegenprobe",2),("roh",100),("vorrat",60),("nichts",100),("code",15),("ableiten",15),("alt-speichern",60),("alt-lesen",30),("neu",60)):
    bad[v]=0; most=0
    for r in range(n):
        p=subprocess.Popen([sys.argv[1],"ram_probe::wait_for_scan","--exact","--ignored","--nocapture"],env={**os.environ,"VARIANTE":v},stdin=subprocess.PIPE,stdout=subprocess.PIPE)
        num=None
        for l in p.stdout:
            if l.startswith(b"NUMMER"): num=bytes(x^0x5A for x in bytes.fromhex(l.split()[1].decode())); break
        h=scan(p.pid,num); p.kill(); p.wait()
        if h:
            bad[v]+=1
            if v=="vorrat": most=max(most,8*len({x[4] for x in h}))
            if bad[v]<=3: print(v,r,num.hex(" ",8)); [print("   ",x) for x in h[:4]]
    print(f"ERGEBNIS {v}: {bad[v]} von {n} Läufen mit Resten"+(f", höchstens {most} von 1024 Byte" if v=="vorrat" else "")); worst=most if v=="vorrat" else (worst if v!="gegenprobe" else 0)
sys.exit(0 if bad["gegenprobe"]==2 and worst<=512 and not any(bad[v] for v in ("nichts","code","ableiten","alt-speichern","alt-lesen","neu")) else 1)
