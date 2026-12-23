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
                for i in range(0,11):
                    p=d.find(num[i:i+6])
                    while p>=0:
                        if abs(p-i-last)>0: hits.append((hex(a+p-i),hex(m.AllocBase or 0),hex(m.Type),hex(m.Protect),i,d[max(0,p-i-32):p-i+32].hex(" ",8))); last=p-i
                        p=d.find(num[i:i+6],p+1)
        a=(m.Base or 0)+m.Size
        if a>=0x7fffffff0000: break
    k.CloseHandle(h); return hits
bad={}
for v,n in (("gegenprobe",2),("nichts",5),("code",15),("ableiten",15),("alt-speichern",40),("alt-lesen",40),("neu",60)):
    bad[v]=0
    for r in range(n):
        p=subprocess.Popen([sys.argv[1],"ram_probe::wait_for_scan","--exact","--ignored","--nocapture"],env={**os.environ,"VARIANTE":v},stdin=subprocess.PIPE,stdout=subprocess.PIPE)
        num=None
        for l in p.stdout:
            if l.startswith(b"NUMMER"): num=bytes(x^0x5A for x in bytes.fromhex(l.split()[1].decode())); break
        h=scan(p.pid,num); p.kill(); p.wait()
        if h:
            bad[v]+=1
            if bad[v]<=3: print(v,r,num.hex(" ",8)); [print("   ",x) for x in h[:4]]
    print(f"ERGEBNIS {v}: {bad[v]} von {n} Läufen mit Resten")
sys.exit(0 if bad["gegenprobe"]==2 and not bad["neu"] and not bad["code"] and not bad["ableiten"] else 1)
