#Requires -Version 7
<#
.SYNOPSIS
    Erzeugt den Notfallschlüssel auf dem USB-Stick oder prüft ihn (-Check).

.DESCRIPTION
    Der Notfallschlüssel kann im Notfall einen neuen Hauptschlüssel bestätigen (docs/notfall-schluesselwechsel.md).
    Er entsteht direkt auf dem Stick im Ordner aegis-notfall, verschlüsselt mit mindestens 6 Wörtern, und liegt nie
    auf dem PC. Die Wörter fragt das Signierwerkzeug selbst ab; dieses Skript sieht sie nie. Ein vorhandener
    Notfallschlüssel wird nie überschrieben.

.PARAMETER Drive
    Laufwerk des Sticks, z. B. E: (nur nötig, wenn mehrere USB-Laufwerke angeschlossen sind).

.PARAMETER Check
    Probe: Lässt sich der Schlüssel mit den Wörtern öffnen, und ist er in Aegis eingetragen? Ändert nichts.
#>
[CmdletBinding()]
param(
    [string]$Drive = '',
    [switch]$Check
)

$ErrorActionPreference = 'Stop'
# Exit-Codes nativer Befehle prüfen die Hilfsfunktionen selbst; nicht vom Wert in $PROFILE abhängen.
$PSNativeCommandUseErrorActionPreference = $false
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)

. (Join-Path $PSScriptRoot 'release-helpers.ps1')

try {
    foreach ($tool in 'git', 'cargo') {
        if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { throw "Das Werkzeug '$tool' wurde nicht gefunden." }
    }
    Set-Location (Split-Path -Parent $PSScriptRoot)
    $dir = Join-Path (Resolve-UsbRoot -Drive $Drive) 'aegis-notfall'
    $signExe = Build-SignTool

    Write-Host ''
    if ($Check) {
        Write-Host "Prüfe $dir\notfall.key ..." -ForegroundColor Cyan
        & $signExe recovery-check --key (Join-Path $dir 'notfall.key')
        if ($LASTEXITCODE -ne 0) { throw 'Die Probe ist nicht bestanden, siehe oben.' }
        Write-Host 'Probe bestanden. Der Stick kann wieder an seinen sicheren Ort.' -ForegroundColor Green
        exit 0
    }

    Write-Host "Der Notfallschlüssel wird angelegt in: $dir" -ForegroundColor Cyan
    Write-Host @'
Überlege dir mindestens 6 Wörter und schreib sie zuerst auf Papier:
  - Jedes Wort hat mindestens 4 Buchstaben, keines kommt doppelt vor.
  - Erfundene Wörter sind erlaubt und gut. Kein bekannter Satz, keine Namen aus deinem Umfeld.
  - Groß- und Kleinschreibung ist egal, zwischen den Wörtern steht ein Leerzeichen.
Ohne die Wörter ist der Stick wertlos, auch für dich.
'@
    # Direkt aufrufen, ohne Ausgabe abzufangen: Das Werkzeug fragt die Wörter selbst am Terminal ab.
    & $signExe recovery-keygen --dir $dir
    if ($LASTEXITCODE -ne 0) { throw 'Der Notfallschlüssel wurde nicht erzeugt, siehe oben.' }

    Write-Host ''
    Write-Host 'Notfallschlüssel erzeugt. Nächste Schritte:' -ForegroundColor Green
    Write-Host @"
  1. Die Zeile oben, die mit RW beginnt, ist der öffentliche Teil. Nur sie kommt in Aegis (RECOVERY_KEYS in
     crates\aegis-update\src\keys.rs) und darf weitergegeben werden. Sie steht auch in $dir\notfall.pub.
  2. notfall.key und die Wörter nie verschicken, hochladen oder auf den PC kopieren.
  3. Stick abziehen und wegschließen. Den Zettel mit den Wörtern an einem anderen Ort aufbewahren.
"@
}
catch {
    Write-Host "Abbruch: $($_.Exception.Message)" -ForegroundColor Red
    exit 1
}
