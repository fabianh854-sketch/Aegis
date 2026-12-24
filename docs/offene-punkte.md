# Offene Punkte

Stand: 2026-12-24, geprüft am Code von v0.4.1 samt den danach übernommenen Änderungen. Erledigtes hier löschen; der Verlauf steht in Git.

## Größere Vorhaben

- **egui/eframe aktualisieren:** Von 0.29 auf die aktuelle Version. Danach können die beiden Ausnahmen in `deny.toml` (`paste`, `ttf-parser`) voraussichtlich weg. Bringt viele Änderungen an der Oberfläche mit sich.
- **Freiwillige Zusatznummer:** Ein zweites Geheimnis auf dem PC, das mit dem Master-Passwort verknüpft wird; standardmäßig aus, mit Notfallcode. Ändert die Schlüsselableitung und braucht deshalb Format-Version 2 im Dateikopf. Der Stand liegt verschlüsselt im Inhalt und bleibt davon unberührt.
- **Code-Signing-Zertifikat:** Ohne Zertifikat warnt Windows SmartScreen beim ersten Start des Installers.
- **Kryptografie-Crates aktualisieren:** Von `argon2` (0.5) und `chacha20poly1305` (0.10) gibt es neuere Versionen (0.6 und 0.11). Vor dem Umstieg prüfen, dass bestehende Tresore unverändert aufgehen; am besten zusammen mit egui.
- **Oberfläche aufteilen:** `AegisApp` und `crates/aegis-app/src/app/tests.rs` sind sehr groß geworden. Bietet sich beim egui-Update an.

## Sicherheit und Zuverlässigkeit

- **Bekannte Lücken laufend suchen:** `cargo deny` läuft nur bei Pull Requests und vor einem Release. Dazwischen meldet niemand neue Lücken in Abhängigkeiten (wöchentlicher Lauf, Dependabot). Eine `SECURITY.md` mit Meldeweg fehlt.
- **Tresor öffnen:** Beim Wiederherstellen gilt eine Grenze von 64 MiB, beim normalen Öffnen wird die Datei ohne Größengrenze eingelesen.
- **Release:** `release.ps1` zeigt die Änderungen über den Pager von Git und bleibt bei längeren Listen stehen, bis man q drückt (`--no-pager` fehlt).

## Kleinigkeiten

- **Updater:** Gibt es beim Klick auf „Aktualisieren“ doch kein installierbares Update, startet Aegis ohne Rückmeldung neu, wenn die Prüfung beim Start ausgeschaltet ist.
- **Updater:** Liegt der Zeitpunkt eines Installationsfehlers wegen einer falsch gestellten Uhr in der Zukunft, bleibt die Meldung bei jedem Start sichtbar, bis die Uhr ihn überholt hat. Das ist Absicht: lieber einmal zu viel.
- **Release:** `release.ps1` lässt `min_secure` bestätigen, bevor die Signatur des alten Manifests geprüft ist. Geprüft wird sie danach, vor dem Signieren.
- **Signieren:** `aegis-sign` schreibt Manifest und Signatur nacheinander, nicht atomar.
- **Master-Passwort ändern:** Falsche Eingaben des aktuellen Passworts bei offenem Tresor werden nicht gezählt und haben keine Wartezeit.
- **Tresor:** Wird Aegis beim Anlegen des Tresors hart beendet, kann eine unvollständige Datei liegen bleiben.
- **Tests:** Kein Test hält ausdrücklich fest, dass alte minisign-Signaturen (ohne Vorab-Hash) abgelehnt werden.
