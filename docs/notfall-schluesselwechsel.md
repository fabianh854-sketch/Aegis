# Notfall: Hauptschlüssel verloren oder gestohlen

Jedes Update von Aegis ist mit dem **Hauptschlüssel** signiert (`%USERPROFILE%\.aegis-signing\aegis.key` auf dem PC). Der **Notfallschlüssel** liegt nur auf einem USB-Stick, verschlüsselt mit mindestens 6 Wörtern. Er kann genau eine Sache: einen neuen Hauptschlüssel bestätigen. Updates signieren kann er nicht.

Der Schutz gilt für alle, die eine Version mit eingetragenem Notfallschlüssel installiert haben. Ältere Versionen müssten von Hand neu installiert werden.

## Vorbereitung (einmalig)

1. USB-Stick einstecken und `pwsh scripts\recovery-key.ps1` ausführen. Sind mehrere USB-Laufwerke angeschlossen, zusätzlich `-Drive E:` angeben.
2. Die ausgegebene Zeile, die mit `RW` beginnt, ist der öffentliche Teil. Sie kommt in `RECOVERY_KEYS` in `crates/aegis-update/src/keys.rs`, dann folgt ein normales Release.
3. Stick wegschließen, den Zettel mit den Wörtern an einem anderen Ort aufbewahren. Eine Kopie des Ordners `aegis-notfall` auf einem zweiten Stick schützt davor, dass der erste kaputtgeht.
4. Etwa zweimal im Jahr prüfen: `pwsh scripts\recovery-key.ps1 -Check`.

Stick und Wörter nie zusammen aufbewahren, nie fotografieren, nie verschicken. Wer beides hat, kann Aegis-Nutzern einen eigenen Hauptschlüssel unterschieben, sobald er auch das GitHub-Konto hat.

## Wenn der Schlüssel gestohlen ist: zuerst GitHub sichern

Der Dieb kann mit dem Schlüssel allein nichts verteilen, er braucht auch das GitHub-Konto. Deshalb zuerst:

1. Von einem sauberen Gerät aus das GitHub-Passwort ändern, die Zwei-Faktor-Anmeldung prüfen und alle anderen Sitzungen, Zugriffstoken und SSH-Schlüssel entfernen.
2. Unbekannte Releases und Tags löschen, unbekannte Commits in `main` suchen (`git log`).
3. Ist der PC selbst befallen, erst neu aufsetzen. Notfallwörter nie auf einem befallenen PC eingeben.

Ist der Schlüssel nur verloren (z. B. Festplatte defekt), entfällt dieser Abschnitt.

## Schlüssel wechseln (verloren und gestohlen)

1. Aktuellen Stand holen: `git switch main`, dann `git pull`.
2. Stick einstecken und `pwsh scripts\change-main-key.ps1` ausführen. Das Skript fragt nach den Notfallwörtern und einem neuen Passwort. Es erzeugt den neuen Hauptschlüssel, legt den alten als `aegis-alt-1.key` beiseite, signiert den Wechsel mit dem Notfallschlüssel und trägt alles ein.
3. Stick abziehen. Den neuen `aegis.key` offline sichern, das neue Passwort getrennt davon.
4. Version in `Cargo.toml` erhöhen, `cargo check` ausführen, alles committen (auch den Ordner `crates/aegis-update/keys`) und nach `main` bringen.
5. Tag setzen und pushen, dann `pwsh scripts\release.ps1 -Version X.Y.Z -Security`. Am Ende bietet das Skript an, den alten Schlüssel zu löschen.

Bricht Schritt 2 ab, die Änderungen mit `git checkout -- .` verwerfen und neu anfangen.

Bis das Notfall-Update veröffentlicht ist, lässt sich das Manifest nicht erneuern. Nach spätestens 7 Tagen zeigt Aegis dann „Update-Status nicht bestätigt“. Mit dem Notfall-Update verschwindet das.

## So funktioniert es

- Der Notfallschlüssel signiert `aegis-key.json`: den neuen Hauptschlüssel und eine laufende Nummer. Die Datei liegt ab dann jedem Release bei und läuft nicht ab.
- Der Updater sucht sie bei jeder Prüfung. Ist die Nummer höher als die eingebaute (`MAIN_KEY_SERIAL`), gilt sofort nur noch der neue Hauptschlüssel. Der alte ist damit schon gesperrt, bevor das Update installiert ist.
- Auch wer erst Monate später aktualisiert, kommt direkt auf die neueste Version. Der Stick wird dafür nicht noch einmal gebraucht.
- Alte Wechsel lassen sich nicht erneut einspielen, weil ihre Nummer nicht höher ist.

**Grenze:** Hat ein Dieb den Schlüssel und das GitHub-Konto, kann er die Datei aus den Releases entfernen. Wer das Notfall-Update dann noch nicht installiert hat, bleibt gefährdet.

## Regeln für später

- Den Hauptschlüssel immer mit `change-main-key.ps1` wechseln, nie von Hand in `keys.rs`. Sonst finden ältere Versionen den neuen Schlüssel nicht.
- Ist der Stick verloren oder sind die Wörter bekannt geworden: mit `recovery-key.ps1` einen neuen Notfallschlüssel erzeugen, in `RECOVERY_KEYS` den alten ersetzen und ein Release mit `-Security` veröffentlichen.
