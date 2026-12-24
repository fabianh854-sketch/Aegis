# Offene Punkte

Stand: 2026-12-24, geprüft am Code von v0.4.2. Erledigtes hier löschen; der Verlauf steht in Git.

## Größere Vorhaben

- **egui/eframe aktualisieren:** Von 0.29 auf die aktuelle Version. Danach können die beiden Ausnahmen in `deny.toml` (`paste`, `ttf-parser`) voraussichtlich weg. Bringt viele Änderungen an der Oberfläche mit sich.
- **Code-Signing-Zertifikat:** Ohne Zertifikat warnt Windows SmartScreen beim ersten Start des Installers.
- **Kryptografie-Crates aktualisieren:** Von `argon2` (0.5) und `chacha20poly1305` (0.10) gibt es neuere Versionen (0.6 und 0.11). Vor dem Umstieg prüfen, dass bestehende Tresore unverändert aufgehen; am besten zusammen mit egui.
- **Oberfläche aufteilen:** `AegisApp` und `crates/aegis-app/src/app/tests.rs` sind sehr groß geworden. Bietet sich beim egui-Update an.

## Kleinigkeiten

- **Updater:** Liegt der Zeitpunkt eines Installationsfehlers wegen einer falsch gestellten Uhr in der Zukunft, bleibt die Meldung bei jedem Start sichtbar, bis die Uhr ihn überholt hat. Das ist Absicht: lieber einmal zu viel.
- **Release:** `release.ps1` lässt `min_secure` bestätigen, bevor die Signatur des alten Manifests geprüft ist. Geprüft wird sie danach, vor dem Signieren.
