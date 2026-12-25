$ErrorActionPreference='Stop'
. ./scripts/release-helpers.ps1
pip install pynacl; $pub = python e2e\sign.py pub
$root=$PWD.Path; $target=Join-Path $root 'target'
$k='crates/aegis-update/src/keys.rs'; $s=Get-Content $k -Raw
$i=$s.IndexOf('];', $s.IndexOf('TRUSTED_KEYS: ')); $s=$s.Insert($i,"    `"$pub`",`n"); Set-Content $k $s -NoNewline; git diff --stat
function Bau($v,$out) {
  $p="C:\t\p$v"; New-Item -ItemType Directory $p,$out -Force | Out-Null
  Build-ReleaseExe -RepoRoot $root -TargetDir $target -Package 'aegis-app','aegis-updater'
  Copy-Item "$target\release\aegis-app.exe" $p\aegis.exe; Copy-Item "$target\release\aegis-updater.exe" $p
  python e2e\sign.py $p $v
  $env:AEGIS_PAYLOAD_DIR=$p
  Build-ReleaseExe -RepoRoot $root -TargetDir $target -Package 'aegis-setup'
  Copy-Item "$target\release\aegis-setup.exe" "$out\setup.exe"; Copy-Item $p\* $out
}
Invoke-Native cargo @('fetch','--locked')
((Get-Content Cargo.toml -Raw) -replace '(?m)^version = "[\d.]+"','version = "0.4.7"') | Set-Content Cargo.toml -NoNewline
Invoke-Native cargo @('update','--workspace','--offline')
Bau '0.4.7' 'C:\out\neu'
# Derselbe Stand, nur als 0.4.1 ausgegeben: So muss der neue Updater das letzte echte Release holen.
((Get-Content Cargo.toml -Raw) -replace '(?m)^version = "[\d.]+"','version = "0.4.1"') | Set-Content Cargo.toml -NoNewline
Invoke-Native cargo @('update','--workspace','--offline')
Bau '0.4.1' 'C:\out\alt'
# Noch einmal, als das letzte Release ausgegeben: Dann bestätigt das echte Manifest „ist aktuell“ (für altdein.py).
$rel=(gh api repos/fabianh854-sketch/Aegis/releases/latest --jq .tag_name).TrimStart('v')
((Get-Content Cargo.toml -Raw) -replace '(?m)^version = "[\d.]+"',"version = `"$rel`"") | Set-Content Cargo.toml -NoNewline
Invoke-Native cargo @('update','--workspace','--offline')
Bau $rel 'C:\out\rel'
Write-Host '== Gegenprobe: das echte v0.3.6 muss durchfallen =='
gh release download v0.3.6 --repo fabianh854-sketch/Aegis --pattern 'aegis*.exe' --dir C:\old
$u=$env:USERPROFILE; $env:USERPROFILE='C:\Users\Fabian'
foreach($f in 'aegis.exe','aegis-updater.exe','aegis-v0.3.6-setup.exe'){ $r=Test-ReleaseExe -Path "C:\old\$f" -RepoRoot 'C:\Users\Fabian\Documents\Coding\Rust-Apps\Aegis'; Write-Host "$f`: $($r -join ' | ')"; if(-not ($r -match 'Control Flow')){throw 'Gegenprobe CFG'}; if(-not ($r -match 'Fabian')){throw 'Gegenprobe Pfad'} }
$env:USERPROFILE=$u
Write-Host '== CFG-Tabellen =='
$d=(Get-ChildItem 'C:\Program Files\Microsoft Visual Studio','C:\Program Files (x86)\Microsoft Visual Studio' -Recurse -Filter dumpbin.exe -ErrorAction SilentlyContinue | Where-Object FullName -Match 'Hostx64\\x64' | Select-Object -First 1).FullName
foreach($f in 'aegis.exe','aegis-updater.exe','setup.exe'){ $f; & $d /loadconfig "C:\out\neu\$f" | Select-String 'Guard' | Select-Object -First 12 | Out-String | Write-Host
  $t=[Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes("C:\out\neu\$f")); [regex]::Matches($t,'(?i)[a-z]:[\\/][\w .\\/-]{4,60}|/(home|cargo|rust|aegis)[/\\][\w.\\/-]{3,50}').Value | Select-Object -Unique -First 8 | ForEach-Object { "  $_" } | Write-Host }
Get-ChildItem C:\out -Recurse -File | Format-Table FullName,Length
