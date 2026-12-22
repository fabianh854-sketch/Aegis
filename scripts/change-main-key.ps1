#Requires -Version 7
<#
.SYNOPSIS
    NOTFALL: ersetzt den Hauptschlüssel, wenn er verloren oder gestohlen ist.

.DESCRIPTION
    Braucht den USB-Stick mit dem Notfallschlüssel und die Notfallwörter. Das Signierwerkzeug
      1. öffnet den Notfallschlüssel direkt vom Stick (er wird nie auf den PC kopiert),
      2. legt den alten Hauptschlüssel als aegis-alt-<n>.key beiseite, falls er noch da ist,
      3. erzeugt einen neuen Hauptschlüssel mit neuem Passwort in %USERPROFILE%\.aegis-signing,
      4. signiert den Wechsel mit dem Notfallschlüssel und trägt den neuen Schlüssel in keys.rs und README ein.
    Danach fehlt noch das Notfall-Update; die Schritte stehen am Ende und in docs/notfall-schluesselwechsel.md.
    Veröffentlicht wird hier nichts.

.PARAMETER Drive
    Laufwerk des Sticks, z. B. E: (nur nötig, wenn mehrere USB-Laufwerke angeschlossen sind).
#>
[CmdletBinding()]
param([string]$Drive = '')

$ErrorActionPreference = 'Stop'
# Exit-Codes nativer Befehle prüfen die Hilfsfunktionen selbst; nicht vom Wert in $PROFILE abhängen.
$PSNativeCommandUseErrorActionPreference = $false
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)

. (Join-Path $PSScriptRoot 'release-helpers.ps1')

try {
    foreach ($tool in 'git', 'cargo') {
        if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { throw "Das Werkzeug '$tool' wurde nicht gefunden." }
    }
    $repo = Split-Path -Parent $PSScriptRoot
    Set-Location $repo
    $keyFile = Join-Path (Resolve-UsbRoot -Drive $Drive) 'aegis-notfall\notfall.key'
    if (-not (Test-Path -LiteralPath $keyFile -PathType Leaf)) { throw "Kein Notfallschlüssel gefunden: $keyFile" }
    $keyDir = Join-Path $env:USERPROFILE '.aegis-signing'
    $signExe = Build-SignTool

    Write-Host ''
    Write-Host 'NOTFALL: Der Hauptschlüssel von Aegis wird ersetzt.' -ForegroundColor Yellow
    Write-Host 'Nur fortfahren, wenn der Hauptschlüssel verloren oder gestohlen ist.' -ForegroundColor Yellow
    if ((Read-Host 'Zum Fortfahren "wechseln" eingeben') -cne 'wechseln') { throw 'Nicht bestätigt. Es wurde nichts geändert.' }

    # Direkt aufrufen, ohne Ausgabe abzufangen: Das Werkzeug fragt Wörter und Passwort selbst am Terminal ab.
    & $signExe rotate --recovery-key $keyFile --dir $keyDir --repo $repo
    if ($LASTEXITCODE -ne 0) { throw 'Der Schlüsselwechsel ist fehlgeschlagen, siehe oben. Änderungen im Repository verwirfst du mit: git checkout -- .' }

    Write-Host ''
    Write-Host '== Gegenprobe mit den neuen Schlüsseln ==' -ForegroundColor Cyan
    Invoke-Native cargo @('test', '--locked', '-p', 'aegis-sign', '-p', 'aegis-update')

    Write-Host ''
    Write-Host 'Der neue Hauptschlüssel ist eingetragen. Nächste Schritte:' -ForegroundColor Green
    Write-Host @"
  1. Stick abziehen und wegschließen. Er bleibt für den nächsten Notfall gültig.
  2. $keyDir\aegis.key offline sichern, das neue Passwort getrennt davon.
  3. Version in Cargo.toml erhöhen, "cargo check" ausführen und alles committen (keys.rs, README.md, Cargo.toml,
     Cargo.lock und den Ordner crates\aegis-update\keys).
  4. Tag setzen und pushen, dann das Notfall-Update veröffentlichen:
     pwsh scripts\release.ps1 -Version X.Y.Z -Security
Einzelheiten: docs\notfall-schluesselwechsel.md
"@
}
catch {
    Write-Host "Abbruch: $($_.Exception.Message)" -ForegroundColor Red
    exit 1
}
