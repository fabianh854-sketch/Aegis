#Requires -Version 7
<#
.SYNOPSIS
    Gemeinsame Funktionen für die Skripte in diesem Ordner (wird per Dot-Sourcing geladen).

.DESCRIPTION
    Bis auf Invoke-Native, Get-NativeOutput, Get-AegisReleases, Build-SignTool, Resolve-UsbRoot und die drei Funktionen zum Bau
    der .exe-Dateien (…ReleaseRustFlags, …ReleaseExe) sind alle Funktionen rein (kein Netz, keine Dateien) und lassen sich mit festen Beispieldaten prüfen. Ein Release-Objekt hat die Felder tagName, isDraft, isPrerelease und
    assets (Liste der Dateinamen).
#>

# Führt einen nativen Befehl aus und bricht bei Exit-Code <> 0 ab (ErrorActionPreference greift dafür nicht).
function Invoke-Native {
    param([Parameter(Mandatory)][string]$Exe, [string[]]$ArgList = @())
    & $Exe @ArgList
    if ($LASTEXITCODE -ne 0) {
        throw "Befehl fehlgeschlagen (Exit $LASTEXITCODE): $Exe $($ArgList -join ' ')"
    }
}

# Wie Invoke-Native, liefert aber die Ausgabe zeilenweise zurück.
function Get-NativeOutput {
    param([Parameter(Mandatory)][string]$Exe, [string[]]$ArgList = @())
    $out = & $Exe @ArgList
    if ($LASTEXITCODE -ne 0) {
        throw "Befehl fehlgeschlagen (Exit $LASTEXITCODE): $Exe $($ArgList -join ' ')"
    }
    return ,@($out)   # Komma: auch bei einer einzigen Zeile ein Array liefern
}

# Schalter für den Bau der ausgelieferten Programme, für CARGO_ENCODED_RUSTFLAGS (hat Vorrang vor RUSTFLAGS;
# Trenner 0x1f, damit Leerzeichen in Ordnernamen nicht stören). Auch release.yml baut damit.
#   crt-static          C-Laufzeit einbinden, damit die .exe ohne Visual-C++-Redistributable startet.
#   control-flow-guard  Windows bricht ab, wenn ein Fehler einen Sprung an eine falsche Stelle auslöst.
#   remap-path-prefix   Ordner dieses PCs (samt Benutzername) nicht in die Dateien schreiben. Passen mehrere,
#                       gilt der letzte. Ab Rust 1.101 kann das `trim-paths` im Cargo-Profil übernehmen.
function Get-ReleaseRustFlags {
    param([Parameter(Mandatory)][string]$RepoRoot)
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $sysroot = (Get-NativeOutput rustc @('--print', 'sysroot'))[0]
    $flags = @(
        '-C', 'target-feature=+crt-static'
        '-C', 'control-flow-guard'
        "--remap-path-prefix=$($env:USERPROFILE)=/home"
        "--remap-path-prefix=$cargoHome=/cargo"
        "--remap-path-prefix=$sysroot=/rust"
        "--remap-path-prefix=$RepoRoot=/aegis"
    )
    return $flags -join [char]0x1f
}

# Prüft eine fertige .exe und liefert die Liste der Mängel (leer = in Ordnung): Schutzfunktionen von Windows
# eingeschaltet, keine Ordner dieses PCs enthalten.
function Test-ReleaseExe {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][string]$RepoRoot)
    $problems = @()
    $bytes = [IO.File]::ReadAllBytes($Path)
    $pe = [BitConverter]::ToInt32($bytes, 0x3c)
    # Optional Header beginnt 24 Byte nach "PE\0\0"; DllCharacteristics liegt darin bei 70.
    $flags = [BitConverter]::ToUInt16($bytes, $pe + 24 + 70)
    foreach ($f in @(@(0x0020, 'High Entropy ASLR'), @(0x0040, 'ASLR'), @(0x0100, 'DEP'), @(0x4000, 'Control Flow Guard'))) {
        if (($flags -band $f[0]) -eq 0) { $problems += "$($f[1]) ist nicht eingeschaltet." }
    }
    # Einmal als 8-Bit-Text und zweimal als UTF-16 (gerade und ungerade Startstelle).
    $texts = @([Text.Encoding]::Latin1.GetString($bytes), [Text.Encoding]::Unicode.GetString($bytes),
        [Text.Encoding]::Unicode.GetString($bytes, 1, $bytes.Length - 1))
    $folders = @("\Users\$(Split-Path -Leaf $env:USERPROFILE)", $env:USERPROFILE, $env:CARGO_HOME, $RepoRoot) | Where-Object { $_ } | Select-Object -Unique
    foreach ($folder in $folders) {
        # UTF-8-Schreibweise des Pfads im 8-Bit-Text suchen (Umlaute im Benutzernamen).
        $utf8 = [Text.Encoding]::Latin1.GetString([Text.Encoding]::UTF8.GetBytes($folder))
        $found = $texts[0].Contains($utf8, 'OrdinalIgnoreCase') -or $texts[0].Contains($utf8.Replace('\', '/'), 'OrdinalIgnoreCase')
        foreach ($t in $texts[1], $texts[2]) { $found = $found -or $t.Contains($folder, 'OrdinalIgnoreCase') }
        if ($found) { $problems += "Der Ordner $folder steht in der Datei." }
    }
    return , $problems
}

# Baut ausgelieferte Programme mit den Schaltern oben und bricht ab, wenn eines die Prüfung nicht besteht.
function Build-ReleaseExe {
    param([Parameter(Mandatory)][string]$RepoRoot, [Parameter(Mandatory)][string]$TargetDir, [Parameter(Mandatory)][string[]]$Package)
    $old = $env:CARGO_ENCODED_RUSTFLAGS
    try {
        $env:CARGO_ENCODED_RUSTFLAGS = Get-ReleaseRustFlags -RepoRoot $RepoRoot
        Invoke-Native cargo (@('build', '--release', '--locked') + @($Package | ForEach-Object { '-p', $_ }))
    }
    finally { $env:CARGO_ENCODED_RUSTFLAGS = $old }
    foreach ($name in $Package) {
        $exe = Join-Path $TargetDir "release\$name.exe"
        if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw "Erwartete Datei fehlt nach dem Build: $exe" }
        $problems = Test-ReleaseExe -Path $exe -RepoRoot $RepoRoot
        if ($problems.Count -gt 0) { throw "$name.exe besteht die Prüfung nicht:`n$($problems -join "`n")" }
        Write-Host "$name.exe: Schutzfunktionen an, keine Ordner dieses PCs enthalten." -ForegroundColor Green
    }
}

# Version wie im Updater (aegis-update/src/version.rs): MAJOR.MINOR.PATCH, optional mit führendem v,
# nur Ziffern, keine führende Null. Alles andere ergibt $null.
function ConvertTo-AegisVersion {
    param([AllowNull()][AllowEmptyString()][string]$Text)
    if ($null -eq $Text) { return $null }
    $m = [regex]::Match($Text, '^v?(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$')
    if (-not $m.Success) { return $null }
    $parts = @()
    foreach ($i in 1..3) {
        $n = [uint64]0
        # Wie u32 im Updater: größere Zahlen sind keine gültige Version.
        if (-not [uint64]::TryParse($m.Groups[$i].Value, [ref]$n) -or $n -gt [uint32]::MaxValue) { return $null }
        $parts += $n
    }
    return [pscustomobject]@{ Major = $parts[0]; Minor = $parts[1]; Patch = $parts[2]; Text = "$($parts[0]).$($parts[1]).$($parts[2])" }
}

# -1, 0 oder 1 (wie a <=> b).
function Compare-AegisVersion {
    param([Parameter(Mandatory)]$A, [Parameter(Mandatory)]$B)
    foreach ($f in 'Major', 'Minor', 'Patch') {
        if ($A.$f -lt $B.$f) { return -1 }
        if ($A.$f -gt $B.$f) { return 1 }
    }
    return 0
}

# Liest die Einträge von TRUSTED_KEYS aus dem Quelltext von keys.rs.
# Kommentare werden nur außerhalb von Zeichenketten entfernt ("//" darf in Base64 vorkommen).
# Unerwartetes Format oder ein Eintrag, der kein Minisign-Public-Key ist, ergibt @() (Abbruch, nie Weitermachen).
function Get-TrustedKeysFromSource {
    param([Parameter(Mandatory)][AllowEmptyString()][string]$Source)
    $clean = [regex]::Replace($Source, '"[^"\\]*"|/\*.*?\*/|//[^\r\n]*', {
            param($m)
            if ($m.Value.StartsWith('"')) { $m.Value } else { '' }
        }, 'Singleline')
    $m = [regex]::Match($clean, 'TRUSTED_KEYS\s*:\s*&\[\s*&str\s*\]\s*=\s*&\[(?<body>[^\]]*)\]\s*;')
    if (-not $m.Success) { return @() }
    $body = $m.Groups['body'].Value
    $entries = @([regex]::Matches($body, '"([^"]*)"') | ForEach-Object { $_.Groups[1].Value })
    # Außer Zeichenketten, Kommas und Leerraum darf nichts im Rumpf stehen.
    if (([regex]::Replace($body, '"[^"]*"', '') -replace '[\s,]', '') -ne '') { return @() }
    foreach ($key in $entries) {
        # Minisign-Public-Key: "RW" + 54 Base64-Zeichen (2 Byte Algorithmus, 8 Byte ID, 32 Byte Schlüssel).
        if ($key -cnotmatch '^RW[A-Za-z0-9+/]{54}$') { return @() }
    }
    return $entries
}

# Laufende Nummer des Hauptschlüssels aus dem Quelltext von keys.rs. Stände vor v0.3.6 kennen sie nicht: 0.
function Get-MainKeySerialFromSource {
    param([Parameter(Mandatory)][AllowEmptyString()][string]$Source)
    $m = [regex]::Match($Source, '(?m)^pub const MAIN_KEY_SERIAL: u32 = ([0-9]{1,9});')
    if ($m.Success) { return [int]$m.Groups[1].Value }
    if ($Source.Contains('MAIN_KEY_SERIAL')) { throw 'MAIN_KEY_SERIAL in keys.rs ist nicht lesbar.' }
    return 0
}

# Baut aegis-sign aus dem sauberen, ausgecheckten Stand und liefert den Pfad. Das Werkzeug bekommt Passwörter;
# deshalb nie aus einem Stand mit ungeprüften Änderungen.
function Build-SignTool {
    $dirty = Get-NativeOutput git @('status', '--porcelain')
    if ($dirty.Count -gt 0) {
        throw "Der Arbeitsbaum ist nicht sauber. Das Signierwerkzeug wird aus diesem Stand gebaut und bekommt deine Eingaben; deshalb nur mit sauberem, geprüftem Stand:`n$($dirty -join "`n")"
    }
    Write-Host 'Signierwerkzeug wird gebaut aus:' -ForegroundColor Cyan
    # Out-Host: Die Ausgabe gehört auf den Bildschirm, nicht in den Rückgabewert.
    Invoke-Native git @('-c', 'core.quotepath=off', '--no-pager', 'log', '-1', '--format=%h %an %s') | Out-Host
    Invoke-Native cargo @('build', '--release', '--locked', '-p', 'aegis-sign') | Out-Host
    $meta = (Get-NativeOutput cargo @('metadata', '--no-deps', '--format-version', '1', '--locked')) -join "`n" | ConvertFrom-Json
    $exe = Join-Path $meta.target_directory 'release\aegis-sign.exe'
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw "Erwartete Datei fehlt nach dem Build: $exe" }
    return $exe
}

# Wurzel des USB-Sticks, z. B. "E:\". Ohne Angabe wird der einzige angeschlossene USB-Datenträger genommen.
function Resolve-UsbRoot {
    param([AllowEmptyString()][string]$Drive)
    if ($Drive) {
        if ($Drive -notmatch '^[A-Za-z]:?\\?$') { throw "Ungültiges Laufwerk '$Drive'. Beispiel: -Drive E:" }
        $letter = $Drive.Substring(0, 1).ToUpperInvariant()
    }
    else {
        $letters = @(Get-Disk | Where-Object BusType -EQ 'USB' | Get-Partition | Where-Object DriveLetter |
                ForEach-Object { [string]$_.DriveLetter })
        if ($letters.Count -eq 0) { throw 'Kein USB-Stick gefunden. Einstecken oder das Laufwerk angeben, z. B. -Drive E:' }
        if ($letters.Count -gt 1) {
            throw "Mehrere USB-Laufwerke gefunden ($(($letters | ForEach-Object { "${_}:" }) -join ', ')). Bitte eines angeben, z. B. -Drive $($letters[0]):"
        }
        $letter = $letters[0]
    }
    if ("${letter}:" -eq $env:SystemDrive) { throw "$letter`: ist das Windows-Laufwerk. Der Notfallschlüssel gehört nur auf den Stick." }
    if (-not (Test-Path -LiteralPath "${letter}:\")) { throw "Laufwerk ${letter}: ist nicht erreichbar." }
    return "${letter}:\"
}

# Nur veröffentlichte Releases (kein Entwurf, kein Vorab-Release) mit gültigem Versions-Tag, mit Feld Version.
function Get-PublishedVersionedReleases {
    param([AllowNull()][object[]]$Releases)
    foreach ($r in @($Releases)) {
        if ($null -eq $r -or $r.isDraft -or $r.isPrerelease) { continue }
        $v = ConvertTo-AegisVersion $r.tagName
        if ($null -eq $v) { continue }
        [pscustomobject]@{ tagName = $r.tagName; assets = @($r.assets); Version = $v }
    }
}

function Select-HighestRelease {
    param([AllowNull()][object[]]$Candidates)
    $best = $null
    foreach ($c in @($Candidates)) {
        if ($null -eq $c) { continue }
        if ($null -eq $best -or (Compare-AegisVersion $c.Version $best.Version) -gt 0) { $best = $c }
    }
    return $best
}

# Vorgänger eines neuen Releases: höchste Version UNTER $Version (nicht das zuletzt veröffentlichte).
function Select-PreviousRelease {
    param([AllowNull()][object[]]$Releases, [Parameter(Mandatory)][string]$Version)
    $new = ConvertTo-AegisVersion $Version
    if ($null -eq $new) { throw "Ungültige Version '$Version'." }
    $below = Get-PublishedVersionedReleases $Releases | Where-Object { (Compare-AegisVersion $_.Version $new) -lt 0 }
    return Select-HighestRelease @($below)
}

# Das Release, das auch der Updater als neuestes ansieht: höchste Version.
function Select-LatestRelease {
    param([AllowNull()][object[]]$Releases)
    return Select-HighestRelease @(Get-PublishedVersionedReleases $Releases)
}

# Hat irgendein Release (auch Entwurf oder Vorab-Release) ein Manifest? Dann gibt es keinen "ersten" signierten Release mehr.
function Test-AnyReleaseHasManifest {
    param([AllowNull()][object[]]$Releases)
    foreach ($r in @($Releases)) {
        if ($null -ne $r -and @($r.assets) -contains 'aegis-manifest.json') { return $true }
    }
    return $false
}

# Vergleicht das neu signierte Manifest mit dem heruntergeladenen. Liefert die Liste der Abweichungen (leer = in Ordnung).
function Test-RefreshedManifest {
    param([Parameter(Mandatory)]$Old, [Parameter(Mandatory)]$New, [Parameter(Mandatory)][string]$Tag)
    $problems = @()
    $tagVersion = ConvertTo-AegisVersion $Tag
    if ($null -eq $tagVersion) { return @("Ungültiger Tag '$Tag'.") }
    foreach ($pair in @(@('alten', $Old), @('neuen', $New))) {
        $v = ConvertTo-AegisVersion ([string]$pair[1].version)
        if ($null -eq $v -or [string]$pair[1].version -cne $tagVersion.Text) {
            $problems += "Version im $($pair[0]) Manifest ist '$($pair[1].version)', erwartet $($tagVersion.Text) (Tag $Tag)."
        }
    }
    foreach ($field in 'schema', 'security', 'min_secure') {
        if ([string]$Old.$field -cne [string]$New.$field) {
            $problems += "Feld $field hat sich geändert: '$($Old.$field)' -> '$($New.$field)'."
        }
    }
    $files = { param($m) (@($m.files) | ForEach-Object { "$($_.name)=$($_.sha256)" } | Sort-Object) -join ';' }
    $oldFiles = & $files $Old
    $newFiles = & $files $New
    if ($oldFiles -cne $newFiles -or $oldFiles -eq '') {
        $problems += "Dateien oder Prüfsummen haben sich geändert: '$oldFiles' -> '$newFiles'."
    }
    return , $problems
}

# Alle Releases des Repositorys über die GitHub-API (alle Seiten, auch Entwürfe), als Release-Objekte.
function Get-AegisReleases {
    param([Parameter(Mandatory)][string]$Repo)
    $jq = '.[] | {tagName: .tag_name, isDraft: .draft, isPrerelease: .prerelease, assets: [.assets[].name]} | tojson'
    $lines = & gh api --paginate "repos/$Repo/releases?per_page=100" --jq $jq
    if ($LASTEXITCODE -ne 0) { throw "Befehl fehlgeschlagen (Exit $LASTEXITCODE): gh api repos/$Repo/releases" }
    return , @(@($lines) | Where-Object { $_ } | ForEach-Object { $_ | ConvertFrom-Json })
}

function Get-DownloadNotes {
    <#
    .SYNOPSIS
        Erklärt am Anfang der Release-Beschreibung, welche Datei man herunterladen soll.
        Die übrigen Dateien braucht der eingebaute Updater; sie müssen am Release bleiben.
    #>
    param(
        [Parameter(Mandatory)][string]$Tag,
        [switch]$Security
    )
    $zip = "aegis-$Tag-windows-x64.zip"
    $setup = "aegis-$Tag-setup.exe"
    $securityLine = if ($Security) {
        "> **Sicherheitsupdate:** Bitte zeitnah aktualisieren.`n`n"
    } else { '' }
    return @"
$securityLine## Download

**Zum Installieren brauchst du nur eine Datei: ``$setup``**
Starten und dem Assistenten folgen – ohne Administratorrechte, mit Startmenü-Eintrag und Deinstallation unter „Apps“.
Windows SmartScreen kann beim ersten Start warnen („Unbekannter Herausgeber“): „Weitere Informationen“ → „Trotzdem ausführen“.

| Datei | Wofür |
|---|---|
| ``$setup`` | **Der Installer** – installiert oder aktualisiert Aegis, prüft vorher die Signatur der Programmdateien |
| ``$zip`` | Ohne Installation: entpacken und ``aegis.exe`` starten (``aegis-updater.exe`` im selben Ordner lassen) |
| ``$setup.minisig`` | Signatur des Installers, zum Prüfen vor dem Starten |
| ``$setup.sha256`` | Prüfsumme des Installers |
| ``aegis.exe``, ``aegis-updater.exe`` | Lädt der eingebaute Updater automatisch – nicht von Hand nötig |
| ``aegis-manifest.json``, ``aegis-manifest.json.minisig`` | Signiertes Manifest für den Updater – nicht von Hand nötig |
| ``$zip.sha256`` | Prüfsumme der Zip |
| Source code | Quellcode, von GitHub automatisch erzeugt |

**Schon installiert (ab v0.2.0)?** Nichts herunterladen – Aegis meldet das Update selbst und installiert es per Klick.
**Echtheit prüfen:** siehe README, Abschnitt „Download prüfen“.
"@ + "`n`n---`n`n"
}
