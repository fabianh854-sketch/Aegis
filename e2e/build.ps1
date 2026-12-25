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
