# logs.py <run> <outdir>: Logs fertiger Jobs holen, Bilder auspacken, Ergebnis zeigen
import subprocess,sys,re,base64,pathlib
R='repos/fabianh854-sketch/Aegis'; run,out=sys.argv[1],pathlib.Path(sys.argv[2]); out.mkdir(parents=True,exist_ok=True)
js=subprocess.run(['gh','api',f'{R}/actions/runs/{run}/jobs?per_page=50','--jq','.jobs[]|[.id,.name,.status,(.conclusion//"-")]|@tsv'],capture_output=True,text=True).stdout
for l in js.splitlines():
    i,n,s,c=l.split('\t'); print(f'## {n}: {s} {c}')
    if s!='completed': continue
    t=subprocess.run(['gh','api',f'{R}/actions/jobs/{i}/logs'],capture_output=True).stdout.decode('utf-8','replace')
    t='\n'.join(re.sub(r'^\ufeff?\d{4}-\S+Z ','',x) for x in t.splitlines()); part=re.sub(r'\W+','_',n); d=out/part; d.mkdir(exist_ok=True); keep=[]; img=None
    for x in t.splitlines():
        if x.startswith('@@IMG '): img=(x[6:],[]); keep.append(x)
        elif x.startswith('@@B ') and img: img[1].append(x[4:])
        elif x.startswith('@@END') and img: (d/(img[0]+'.jpg')).write_bytes(base64.b64decode(''.join(img[1]))); img=None
        else: keep.append(x)
    (out/(part+'.log')).write_text('\n'.join(keep)); 
    for x in keep:
        if re.match(r'(FAIL|FEHLT|SUMMARY|ERGEBNIS|HINWEIS|Überspringen)|.*(Error:|##\[error\])',x): print('  ',x[:600])
