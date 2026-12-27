# sign.py <ordner> <version>: Testmanifest, mit dem Wegwerfschlüssel aus key.bin signiert (minisign-Format)
import sys, json, time, hashlib, base64
from pathlib import Path
from nacl.signing import SigningKey
kid=b"TESTTEST"; kf=Path(r"C:\t\key.bin")
if not kf.exists():
    kf.parent.mkdir(exist_ok=True); kf.write_bytes(bytes(SigningKey.generate()))
sk=SigningKey(kf.read_bytes())
if sys.argv[1]=="pub": print(base64.b64encode(b"Ed"+kid+bytes(sk.verify_key)).decode()); sys.exit()
d=Path(sys.argv[1]); v=sys.argv[2]; t=int(time.time())
j=json.dumps(dict(schema=1,version=v,security=False,min_secure="0.3.4",issued_at=t,expires_at=t+7*86400,
  files=[dict(name=n,sha256=hashlib.sha256((d/n).read_bytes()).hexdigest()) for n in("aegis.exe","aegis-updater.exe")]),separators=(",",":")).encode()
s=sk.sign(hashlib.blake2b(j).digest()).signature; c=f"aegis-manifest v={v}"
g=sk.sign(s+c.encode()).signature
(d/"aegis-manifest.json").write_bytes(j)
(d/"aegis-manifest.json.minisig").write_bytes(f"untrusted comment: test\n{base64.b64encode(b'ED'+kid+s).decode()}\ntrusted comment: {c}\n{base64.b64encode(g).decode()}\n".encode())
