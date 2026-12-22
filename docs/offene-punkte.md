# Offene Punkte

Stand: 2026-12-22, geprüft am Code von v0.3.4. Erledigtes hier löschen; der Verlauf steht in Git.

## Größere Vorhaben

- **Notfallschlüssel eintragen:** Werkzeuge und Anleitung sind da (`docs/notfall-schluesselwechsel.md`). Es fehlt der öffentliche Teil des echten Notfallschlüssels in `RECOVERY_KEYS` (`crates/aegis-update/src/keys.rs`) und das Release damit.
- **egui/eframe aktualisieren:** Von 0.29 auf die aktuelle Version. Danach können die beiden Ausnahmen in `deny.toml` (`paste`, `ttf-parser`) voraussichtlich weg. Bringt viele Änderungen an der Oberfläche mit sich.
- **Nur eine Instanz zulassen:** Ein zweites laufendes Aegis hindert den Updater nicht am Ersetzen, weil Windows das Umbenennen laufender Programme erlaubt.
- **Code-Signing-Zertifikat:** Ohne Zertifikat warnt Windows SmartScreen beim ersten Start des Installers.

## Kleinigkeiten

- **Updater:** Gibt es beim Klick auf „Aktualisieren“ doch kein installierbares Update, startet Aegis ohne Rückmeldung neu, wenn die Prüfung beim Start ausgeschaltet ist.
- **Updater:** Liegt der Zeitpunkt eines Installationsfehlers wegen einer falsch gestellten Uhr in der Zukunft, bleibt die Meldung bei jedem Start sichtbar, bis die Uhr ihn überholt hat. Das ist Absicht: lieber einmal zu viel.
- **Release:** `release.ps1` lässt `min_secure` bestätigen, bevor die Signatur des alten Manifests geprüft ist. Geprüft wird sie danach, vor dem Signieren.
- **Signieren:** `aegis-sign` schreibt Manifest und Signatur nacheinander, nicht atomar.
- **Tresor:** Wird Aegis beim Anlegen des Tresors hart beendet, kann eine unvollständige Datei liegen bleiben.
- **Tests:** Kein Test hält ausdrücklich fest, dass alte minisign-Signaturen (ohne Vorab-Hash) abgelehnt werden.
