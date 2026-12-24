# Ältere Tresordateien ablehnen – Design

Stand: 2026-12-22 · Basis: v0.3.6 (`2ea09fb`)

## Absicht

Spielt jemand eine ältere Kopie von `vault.aegis` zurück, öffnete Aegis sie ohne Hinweis. Jetzt lehnt
Aegis sie ab. Ein Backup holt der Nutzer nur bewusst zurück, mit Master-Passwort und PIN.

## Vorgaben

- Die Verschlüsselung (Argon2id, XChaCha20-Poly1305) und das Dateiformat v1 bleiben unverändert.
- Niemand verliert durch das Update den Zugang zu seinem Tresor.
- Nutzer müssen keinen zusätzlichen Code sichern.
- Ein Backup verlangt überall PIN und Master-Passwort, auch auf einem neuen PC (Entscheidung Fabian).

## Lösung

1. **Stand im Tresor:** zufällige Kennung, Nummer, Zeitpunkt. Liegt im verschlüsselten Inhalt, nicht im Kopf.
   v0.3.6 überliest das Feld.
2. **Gemerkter Stand:** `%LOCALAPPDATA%\Aegis\vault-state.dat`, mit DPAPI für das Windows-Konto geschützt.
   Eigener Ordner, damit ein zurückkopierter Ordner `%APPDATA%\Aegis` ihn nicht mitbringt.
3. **Prüfung** in `Session::admit`, durch die jeder Weg zu einer offenen Sitzung führt (Master-Passwort und PIN).

| Datei gegenüber dem gemerkten Stand | Folge |
|---|---|
| gleich oder höher | öffnen; höheren Stand merken |
| niedriger oder ohne Stand | ablehnen |
| andere Kennung | ablehnen |
| kein lesbarer gemerkter Stand | Rückfrage mit Datum; PIN nötig, wenn die Datei einen Stand hat |

## Entscheidungen im Detail

- **Reihenfolge:** erst der Tresor, dann der gemerkte Stand. Nach einem Absturz dazwischen ist die Datei
  neuer als gemerkt und wird angenommen. Andersherum wäre der Nutzer ausgesperrt.
- **Stand lässt sich nicht schreiben:** Der Tresor bleibt benutzbar, Aegis warnt.
- **Zwei Fenster:** Hat das andere inzwischen gespeichert, lehnt dieses das Speichern ab, statt mit altem
  Inhalt zu überschreiben.
- **Wiederherstellen** vergibt eine Nummer über allem, was der PC kennt. Danach gelten Backup und ersetzte
  Datei als veraltet. Die ersetzte Datei bleibt als `vault.aegis.old`; `.bak` bleibt unberührt.
- **Raten:** Hat das Backup dasselbe Salz wie der Tresor, zählen falsche Master-Passwörter beim Tresor mit,
  einschließlich „Löschen nach 5“. Fehler an anderen Backups und falsche PINs haben einen eigenen Zähler mit
  denselben Wartezeiten und löschen nie den Tresor.
- **Beschädigtes Backup:** Öffnet es sich nicht, prüft Aegis bei gleichem Salz, ob das Passwort den Tresor oder
  seine Sicherung öffnet. Dann war es richtig und zählt nicht. Bei anderem Salz unterbleibt das: Sonst ließe
  sich das Passwort des Tresors dort raten, ohne dass es bei ihm zählt.
- **Dateien bis v0.3.6** haben keinen Stand: nach dem Update einmal bestätigen, ohne PIN.

## Grenzen

- Fremder PC: kein gemerkter Stand, dort schützt nur das Master-Passwort.
- Wer im Windows-Konto Dateien löschen kann, macht aus der Ablehnung eine Rückfrage. Mit einer Datei bis
  v0.3.6 entfällt dabei auch die PIN.
- Tresor und gemerkter Stand gemeinsam zurückgesetzt: wird nicht erkannt.
