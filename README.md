# Aegis

Passwortmanager in Rust, nur für Windows, mit nativer GUI (egui) und einem Benutzer.
Aegis selbst arbeitet vollständig offline; nur der getrennte Updater (`aegis-updater.exe`, siehe „Updates“) fragt auf Wunsch bei GitHub nach neuen Versionen.

## Aufbau

- `crates/aegis-core`: Krypto, Dateiformat, atomares Speichern. Ohne GUI, mit Tests.
- `crates/aegis-app`: Oberfläche, nutzt `aegis-core`. Kein Netzwerkzugriff (Binary `aegis.exe` im Release).
- `crates/aegis-ui`: Farben, Schriften und Bausteine, die App und Installer teilen.
- `crates/aegis-licenses`: Lizenztexte von Aegis und allen fremden Bausteinen, für App, Installer und Zip.
- `crates/aegis-update`: Prüfung signierter Update-Manifeste (Signatur, Ablauf, Versionen, Prüfsummen).
- `crates/aegis-updater`: Der einzige Teil mit Netzwerkzugriff (`aegis-updater.exe`), nur über `curl.exe` von Windows.
- `crates/aegis-sign`: Signierwerkzeug des Maintainers. Wird nicht ausgeliefert.
- `crates/aegis-setup`: Installer (`aegis-vX.Y.Z-setup.exe`). Enthält die signierten Programmdateien des Releases und prüft sie vor dem Installieren; installiert pro Benutzer, ohne Adminrechte.
- `scripts/`: Skripte für Schlüssel, Release und Manifest-Erneuerung (PowerShell 7).
- `docs/`: [Offene Punkte](docs/offene-punkte.md) und die Konzepte hinter größeren Änderungen (`docs/konzepte/`, Stand jeweils zum genannten Datum).
- `deny.toml`: Prüft Lizenzen, Sicherheitslücken und verbotene Netzwerk-Crates.
- `.github/`: Prüfungen bei Pull Requests, wöchentliche Suche nach bekannten Lücken in den Abhängigkeiten und Update-Vorschläge durch Dependabot.

Sicherheitslücke gefunden? Bitte vertraulich melden, siehe [SECURITY.md](SECURITY.md).

## Installieren

`aegis-vX.Y.Z-setup.exe` von der Release-Seite starten und dem Assistenten folgen:

- Installiert nach `%LOCALAPPDATA%\Programs\Aegis`, nur für dein Benutzerkonto und **ohne Administratorrechte**. So kann der Updater später ohne UAC-Abfrage aktualisieren.
- Legt eine Verknüpfung im Startmenü an (Desktop optional) und einen Eintrag unter **Einstellungen → Apps** mit Version und Größe.
- Prüft vor dem Kopieren Signatur und Prüfsummen der eingebetteten Programmdateien wie der Updater; ein veränderter Installer bricht ab.
- Erkennt eine vorhandene Installation und aktualisiert sie im selben Ordner. Eine neuere Version ersetzt er nie durch eine ältere, und bei einem Fehler bleiben die alten Programmdateien. Tresor, PIN und Einstellungen bleiben erhalten.
- **Deinstallieren** über Einstellungen → Apps → Aegis. Der Tresor (`%APPDATA%\Aegis`) bleibt erhalten, außer du wählst ausdrücklich „Auch meinen Tresor und die Einstellungen löschen“.

Der Installer ist nicht mit einem Code-Signing-Zertifikat signiert; Windows SmartScreen kann deshalb beim ersten Start warnen („Weitere Informationen“ → „Trotzdem ausführen“). Die Warnung bleibt auch bei einem echten Installer. Ob er echt ist, zeigt seine Signatur: siehe „Download prüfen“.

## Lizenz

© 2026 HVX. Aegis steht unter der [Apache-Lizenz 2.0](LICENSE) und kommt ohne Gewähr.

Welche freie Software in Aegis steckt und unter welchen Lizenzen, steht in der App unter Einstellungen → „Über Aegis“ → „Verwendete Bausteine“ und in [crates/aegis-licenses/texts](crates/aegis-licenses/texts). Ein Test prüft bei jedem Pull Request, dass zu jedem Baustein der Lizenztext beiliegt, und meldet fremde Vermerke in deren Quelltext. Texte dazu kommen nach `crates/aegis-licenses/tests/embedded`. Ändern sich Bausteine, erzeugt das die Liste neu:

```powershell
$env:AEGIS_WRITE_LICENSES = 1; cargo test -p aegis-licenses; Remove-Item Env:AEGIS_WRITE_LICENSES
```

## Entwickeln

```powershell
cargo test --workspace
cargo run -p aegis-app
```

## Prüfen

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check
cargo build --release --offline
```

## Updates

Beim Start fragt Aegis (wenn eingeschaltet) im Hintergrund bei GitHub nach einer neueren Version:

- **Aegis selbst hat kein Netzwerk.** `aegis.exe` enthält keinen Netzwerkcode. Nur das getrennte Programm `aegis-updater.exe` im selben Ordner redet mit GitHub (ausschließlich HTTPS über das in Windows enthaltene `curl.exe`) und lädt nur Release-Dateien von `fabianh854-sketch/Aegis`.
- Jedes Release enthält ein **signiertes Manifest** (`aegis-manifest.json` und `aegis-manifest.json.minisig`). Der Updater übernimmt Version, Sicherheitsstatus und Prüfsummen ausschließlich aus einem Manifest, dessen Signatur zum fest eingebauten öffentlichen Schlüssel passt (oder zu einem neuen, den der eingebaute Notfallschlüssel bestätigt hat). Kein Download wird ausgeführt oder installiert, bevor Signatur und Prüfsummen stimmen.
- Ältere Versionen werden nie installiert (kein Downgrade). Manifeste sind nur 7 Tage gültig; ein abgelaufenes wird nie installiert und Aegis zeigt dann „Update-Status nicht bestätigt“. Das gilt auch, wenn die neueste Version schon installiert ist: „Aktuell“ erscheint nur mit einem gültigen, nicht abgelaufenen Manifest. So fällt spätestens nach 7 Tagen auf, wenn jemand ein neueres Release versteckt.
- Ein **Sicherheitsupdate** wird rot angezeigt. Installiert wird erst nach deinem Klick auf „Jetzt aktualisieren“: Der Updater lädt und prüft die neuen Dateien, während Aegis offen und benutzbar bleibt. Danach wird der Tresor gesperrt, `aegis.exe` und `aegis-updater.exe` werden zusammen ersetzt, Aegis startet neu. Hast du das Feld mit dem Update inzwischen geschlossen, wartet Aegis damit auf deinen Klick auf „Jetzt neu starten“. Bei einem Fehler bleiben die alten Dateien. Wer Aegis währenddessen selbst öffnet, bekommt einen Hinweis statt der alten Version.
- **Langsames Internet:** Ein Download endet nicht nach einer festen kurzen Zeit, sondern erst, wenn 60 Sekunden lang fast nichts mehr ankommt. Bricht die Verbindung ab, geht er dort weiter, wo er aufgehört hat, mehrmals und mit wachsenden Pausen. Nach 4 Stunden ist Schluss, damit ein Server den Updater nicht endlos festhalten kann. Geladen wird nur, solange Aegis geöffnet ist. Signatur und Prüfsummen gelten immer für die vollständige Datei.
- **Alte Deinstallation:** Findet der Updater neben sich noch die `uninstall.exe` aus v0.3.3 bis v0.3.6 (erkannt an ihrer Prüfsumme), ersetzt er sie bei der nächsten Suche nach Updates durch den Installer der installierten Version. Das geschieht einmal und nur, wenn dessen Signatur stimmt, sie genau diese Version nennt und kein Update aussteht. Sonst fasst er `uninstall.exe` nie an.
- **Abschalten:** Einstellungen → „Beim Start nach Updates suchen“. Dann wird bei keinem Start nachgefragt. Fehlt `aegis-updater.exe`, tut Aegis nichts in dieser Richtung.

Wer v0.2.1 oder älter nutzt, installiert die aktuelle Version einmal von Hand. Der Grund steht unter „Download prüfen“.

## Release erstellen

Releases werden **lokal gebaut und signiert**, nicht in GitHub Actions. `.github/workflows/release.yml` baut und testet nur noch und hat nur Leserechte; es veröffentlicht nichts. Voraussetzungen: PowerShell 7 (`pwsh`), Rust, `git` und `gh` (angemeldet). Für dein GitHub-Konto bitte Zwei-Faktor-Anmeldung aktivieren.

1. **Einmalig:** `pwsh scripts\new-signing-key.ps1` erzeugt das Schlüsselpaar in `%USERPROFILE%\.aegis-signing\` (Passwort mit mindestens 12 Zeichen). Den ausgegebenen öffentlichen Schlüssel in `crates/aegis-update/src/keys.rs` (`TRUSTED_KEYS`) und im README unter „Download prüfen“ eintragen, beides committen. `aegis.key` zusätzlich offline sichern und nie committen. Solange `TRUSTED_KEYS` leer ist, lehnt alles ab.
2. **Pro Release:** Version in `Cargo.toml` erhöhen, committen, Tag `vX.Y.Z` auf diesen Commit setzen und pushen, dann
   `pwsh scripts\release.ps1 -Version X.Y.Z` (bei einem Sicherheitsupdate zusätzlich `-Security`).
   Das Skript bricht ab bei schmutzigem Arbeitsbaum, falschem Tag, falscher Cargo-Version oder leerem `TRUSTED_KEYS`, und wenn dem vorherigen Release Manifest oder Signatur fehlt. Es zeigt alle Commits seit dem letzten Release und verlangt die Eingabe `geprüft`, führt `cargo deny check`, die Tests und den Release-Build aus, prüft jede fertige `.exe` (Windows-Schutzfunktionen samt Control Flow Guard an, keine Ordner deines PCs enthalten), baut Manifest, Zip und Installer, fragt das Schlüsselpasswort zweimal (für das Manifest und danach für den fertigen Installer; das Skript speichert es nie) und veröffentlicht das Release mit Installer, Zip, `.sha256`, `aegis.exe`, `aegis-updater.exe`, Manifest und Signaturen.
3. **Wöchentlich:** `pwsh scripts\refresh-manifest.ps1`. Manifeste laufen nach 7 Tagen ab; wird das vergessen, meldet Aegis bei allen Nutzern „Update-Status nicht bestätigt“, auch bei denen mit der neuesten Version. Das Skript signiert das Manifest des Releases mit der höchsten Version mit neuem Gültigkeitszeitraum neu (Version, Prüfsummen und `min_secure` bleiben gleich; das Skript prüft das vor dem Hochladen).

**Hauptschlüssel verloren oder gestohlen?** Ein Notfallschlüssel auf einem USB-Stick bestätigt dann einen neuen. Einrichten mit `scripts\recovery-key.ps1`, im Notfall `scripts\change-main-key.ps1`; Anleitung: [docs/notfall-schluesselwechsel.md](docs/notfall-schluesselwechsel.md).

## Download prüfen

Öffentlicher Schlüssel (minisign, Key-ID `61B77B041B1F5258`):

```
RWRYUh8bBHu3Yf4urLMnCQHUtXhixoE04+ywzqGR977xc3XHk8Gj91cG
```

Releases bis v0.2.1 sind mit dem alten Schlüssel signiert (Key-ID `C4FE01C4EC24E778`, `RWR45yTsxAH+xHgzb35rEMu0rj9MgdWjFK9okZwflgA5TPikEYDPXK8M`). Dessen privater Teil ging verloren; deshalb erkennt eine installierte v0.2.1 oder älter v0.3.2 nicht als gültiges Update. v0.3.2 oder neuer einmal von Hand herunterladen und installieren, danach laufen Updates wieder automatisch. Ab v0.3.3 vertraut Aegis nur noch dem neuen Schlüssel.

Diesen Schlüssel nur aus dem README im Repository nehmen, nicht von der Release-Seite, damit eine Manipulation dort nicht reicht. Zum Prüfen brauchst du [minisign](https://jedisct1.github.io/minisign/).

**Installer (ab v0.3.6), vor dem ersten Start:** `aegis-vX.Y.Z-setup.exe` und `aegis-vX.Y.Z-setup.exe.minisig` in denselben Ordner laden, dann:

```powershell
minisign -Vm aegis-vX.Y.Z-setup.exe -P <öffentlicher Schlüssel>
```

Die Ausgabe muss „Signature and comment signature verified“ enthalten und unter „Trusted comment“ genau den Dateinamen mit der erwarteten Version nennen. Steht dort eine andere Version, hat jemand einen alten Installer umbenannt. Schlägt die Prüfung fehl oder fehlt die Signatur, den Installer nicht starten.

**Zip oder einzelne Programme:**

1. Manifest und Signatur herunterladen (`aegis-manifest.json`, `aegis-manifest.json.minisig`) und mit minisign prüfen:

   ```powershell
   minisign -Vm aegis-manifest.json -P <öffentlicher Schlüssel>
   ```

   Die Ausgabe muss „Signature and comment signature verified“ enthalten.
2. Die SHA-256-Prüfsummen der Programme mit den Einträgen im Manifest vergleichen:

   ```powershell
   Get-FileHash .\aegis.exe, .\aegis-updater.exe -Algorithm SHA256
   Get-Content aegis-manifest.json
   ```

   Die Werte unter `files` müssen mit den Hashes übereinstimmen (Kleinschreibung beachten: das Manifest nutzt Kleinbuchstaben, `Get-FileHash` Großbuchstaben).
3. Für die Zip gilt zusätzlich die Datei `aegis-vX.Y.Z-windows-x64.zip.sha256`; sie schützt nur vor Übertragungsfehlern, nicht vor Manipulation. Maßgeblich ist das signierte Manifest.

## Sperren und PIN

- Beim Start brauchst du dein Master-Passwort. Nach dem Sperren reicht die PIN mit 6 bis 12 Ziffern, höchstens 8 Stunden lang. Bestätige sie mit Enter.
- PIN und Master-Passwort tippst du beim Entsperren selbst ein. Einfügen ist dort gesperrt, und Aegis liest die Zwischenablage dabei nicht.
- **Automatisch sperren:** Ohne Eingabe sperrt Aegis nach 5 Minuten, auch minimiert. In den Einstellungen kannst du 1, 3, 5, 7 oder 10 Minuten wählen und mit „Übernehmen“ bestätigen. Steht in der Einstellungsdatei etwas anderes, gelten 5 Minuten. Ganz ausschalten lässt es sich nur bis zum nächsten Start.
- Nach je 5 falschen Eingaben wartest du, bei PIN und Master-Passwort getrennt gezählt: 60 Sekunden, 3, 10 und 30 Minuten, 2 und 8 Stunden, 1 Tag. Danach hilft statt der PIN nur noch das Master-Passwort; beim Master-Passwort bleibt es bei 1 Tag. Der Zähler des Master-Passworts übersteht einen Neustart.
- Auch bei offenem Tresor gelten diese Wartezeiten, wenn du das Master-Passwort änderst oder damit eine neue PIN setzt. Beide Stellen zählen zusammen und löschen nie den Tresor. Falsche Eingaben der aktuellen PIN beim Ändern zählen mit denen im Sperrbildschirm zusammen.
- Nach dem Entsperren zeigt Aegis, wie viele falsche Eingaben es vorher gab.
- **PIN vergessen?** Entsperre mit dem Master-Passwort und setze unter Einstellungen → „PIN ändern“ mit dem Master-Passwort eine neue. Lege danach eine neue Kopie des Tresors an: Ältere Backups verlangen auf einem neuen PC weiter die alte PIN.
- Ein neues Master-Passwort braucht mindestens 12 Zeichen. Leicht erratbare (häufige Wörter und Namen, Zahlenreihen, Tastaturmuster, auch mit Anhängseln wie „2026!“) lehnt Aegis beim Anlegen und Ändern ab. Gut sind vier zufällige Wörter. Bestehende Master-Passwörter gelten weiter.
- Leicht erratbare PINs (Datumsangaben, Zahlenfolgen, Wiederholungen, Tastenmuster) sind verboten.
- **Tresor löschen (standardmäßig aus):** In den Einstellungen kannst du festlegen, dass Aegis Tresor und Backup nach 5 falschen Master-Passwörtern unwiderruflich löscht. Bewahre dann eine Kopie an einem anderen Ort auf.

Wartezeiten und Löschen bremsen nur Raten in Aegis selbst. Wer die Tresordatei kopiert, umgeht beides; davor schützt ein starkes Master-Passwort und auf Wunsch die [Zusatznummer](#zusatznummer-freiwillig).

## Ältere Tresordateien und Backups

- Jedes Speichern gibt dem Tresor eine höhere Nummer; sie steht verschlüsselt in der Datei. Dein PC merkt sich die letzte Nummer getrennt davon, geschützt durch dein Windows-Konto. Eine ältere Tresordatei nimmt Aegis dann nicht an, auch nicht mit dem richtigen Master-Passwort oder der PIN.
- **Backup wiederherstellen** (Link im Sperrbildschirm, beim ersten Start „Vorhandenen Tresor importieren“): Du wählst die Datei, gibst Master-Passwort und PIN ein, siehst den Stand und bestätigst. Es gilt die PIN aus dem Backup oder deine aktuelle. Backups aus der Zeit vor den PINs haben keine. Falsche Eingaben führen zu denselben Wartezeiten wie beim Entsperren.
- Die ersetzte Datei bleibt als `vault.aegis.old` liegen, bis du das Master-Passwort änderst oder wieder ein Backup zurückholst.
- **Kein gemerkter Stand** (neuer PC, Neuinstallation von Windows): Aegis zeigt Datum und Zahl der Einträge und öffnet den Tresor erst nach Bestätigung mit der PIN. Beim ersten Start nach dem Update von v0.3.6 oder älter reicht ein Klick, damit eine vergessene PIN niemanden aussperrt.

**Grenzen:** Auf einem fremden PC fehlt der gemerkte Stand; dort schützt eine kopierte Datei nur das Master-Passwort, falls du keine Zusatznummer eingeschaltet hast. Wer in deinem Windows-Konto Dateien löschen kann, kann den Stand entfernen: Dann fragt Aegis nach, statt abzulehnen. Setzt jemand Tresor und gemerkten Stand zusammen zurück (z. B. über ein Abbild der ganzen Festplatte), fällt das nicht auf.

## Zusatznummer (freiwillig)

Standardmäßig aus. Eingeschaltet geht zusätzlich zum Master-Passwort eine zufällige Nummer mit 128 Bit in den Schlüssel ein. Sie liegt nur auf deinem PC, geschützt durch dein Windows-Konto. Wer die Tresordatei kopiert, kann sie dann auch mit dem Master-Passwort nicht öffnen. Auf deinem PC entsperrst du wie bisher.

- **Einschalten** unter Einstellungen → „Zusatznummer für den Tresor“ mit dem Master-Passwort. Aegis zeigt einen Notfallcode mit 32 Zeichen. Du schreibst ihn auf und tippst ihn einmal ganz ab; erst dann wird umgestellt. Kopieren oder als Datei speichern geht absichtlich nicht. Auch Vorleseprogramme bekommen den Code nicht: Wer eines nutzt, braucht beim Aufschreiben Hilfe.
- **Neuer PC oder neues Windows:** Du brauchst Tresordatei, Master-Passwort, PIN und Notfallcode. Danach ist die Nummer auch dort gespeichert. Dasselbe gilt, wenn Windows den Kontoschutz verliert, zum Beispiel weil ein Administrator dein Windows-Passwort zurücksetzt.
- **Ohne Notfallcode ist der Tresor dort verloren.** Niemand kann ihn wiederherstellen, auch Aegis nicht. Bewahre den Code auf Papier auf, nicht auf dem PC und nicht neben einer Kopie des Tresors.
- **Kopien von vorher** öffnen sich weiter allein mit dem Master-Passwort. Lösche sie und lege neue an.
- Den Code kannst du mit Master-Passwort und PIN noch einmal anzeigen, mit dem Master-Passwort wechseln oder die Zusatznummer ausschalten. Nach einem Wechsel brauchen ältere Kopien weiter den alten Code.
- Fehlt die Nummer oder ist der Code vertippt, zählt das nicht als falsches Master-Passwort.
- Versionen vor v0.4.5 können einen Tresor mit Zusatznummer nicht öffnen und ändern ihn nicht.
- **Mit v0.3.3 bis v0.3.6 installiert und seitdem nur über Aegis aktualisiert?** Dann ist die Deinstallation noch die alte: Sie löscht die Zusatznummer auch dann, wenn der Tresor bleibt, und er geht nur noch mit dem Notfallcode auf. Der Updater erneuert sie einmal von selbst (siehe „Updates“). Bis dahin weist Aegis beim Einschalten und nach dem Entsperren darauf hin. Von Hand geht es mit dem aktuellen Installer.

**Grenzen:** Gegen Schadsoftware, die in deinem Windows-Konto läuft, hilft die Zusatznummer nicht. Dasselbe gilt für jemanden, der die ganze Festplatte und dein Windows-Passwort hat.

## Nur ein Aegis zur Zeit

Läuft Aegis schon, holt ein weiterer Start das offene Fenster nach vorn, auch aus der Taskleiste. War es gesperrt, bleibt es gesperrt. Das gilt je Windows-Benutzer und auch dann, wenn die zweite `aegis.exe` in einem anderen Ordner liegt. Solange Aegis läuft oder aktualisiert wird, hält es `%LOCALAPPDATA%\Aegis\running.lock` offen; darin stehen nur Aufgabe und Prozessnummer. Installer und Deinstallation ändern in dieser Zeit nichts.

## Datenspeicherung

Der Vault liegt unter `%APPDATA%\Aegis\vault.aegis`.
Beim Anlegen und Speichern schreibt Aegis zuerst eine Hilfsdatei und benennt sie erst um, wenn sie vollständig ist. Geht der PC mittendrin aus, bleibt keine halbe Tresordatei zurück. Eine liegen gebliebene Hilfsdatei löscht Aegis beim nächsten Entsperren, sobald der Tresor selbst aufgegangen ist, und bei jedem Wechsel von Master-Passwort oder Zusatznummer.
Vor jedem Speichern wird die bisherige Datei als `vault.aegis.bak` gesichert.
Eine Tresordatei darf höchstens 64 MB groß sein. Größere Dateien öffnet Aegis nicht und speichert sie auch nicht.
Nach einem Wechsel des Master-Passworts oder der Zusatznummer wird auch das Backup ersetzt, damit keine Kopie mit dem alten Schlüssel bleibt.
Den letzten Stand des Tresors merkt sich `%LOCALAPPDATA%\Aegis\vault-state.dat`. Die freiwillige Zusatznummer liegt daneben in `vault-key.dat`. Beim Deinstallieren bleiben beide Dateien, solange auch der Tresor bleibt.
Falsche Master-Passwörter zählt `vault.aegis.tries`, falsche Eingaben beim Wiederherstellen und bei offenem Tresor `vault.aegis.restore.tries`; nach dem Entsperren bzw. nach der nächsten richtigen Eingabe dort wird die Datei gelöscht.
Die Einstellungen zu Updates, zum Löschen des Tresors und zur Zeit bis zum Sperren stehen in `%APPDATA%\Aegis\settings.json`, das Ergebnis der letzten Update-Prüfung in `%APPDATA%\Aegis\update.json`. Die Größe, auf die du das Fenster gezogen hast, steht in `%APPDATA%\Aegis\window.json`; so groß startet Aegis das nächste Mal.
