# Freiwillige Zusatznummer – Design

Stand: 2026-12-24 · Basis: v0.4.4 (`6399412`), enthalten ab v0.4.5

## Absicht

Wer `vault.aegis` kopiert, kann auf dem eigenen PC beliebig viele Master-Passwörter ausprobieren. Mit der
Zusatznummer nützt die Datei allein nichts mehr: In den Schlüssel gehen zusätzlich 128 Bit Zufall ein, die
nur auf dem PC des Nutzers und auf seinem Zettel stehen.

## Vorgaben

- Freiwillig, standardmäßig aus, mit deutlicher Warnung (Entscheidung Fabian).
- Der Notfallcode ist nur zum Aufschreiben da: keine Datei, kein Knopf zum Kopieren (Entscheidung Fabian).
- Er lässt sich später mit Master-Passwort und PIN noch einmal anzeigen (Entscheidung Fabian).
- Die Verschlüsselung wird an keiner Stelle schwächer. Tresore ohne Zusatznummer bleiben unverändert.
- Weder ein Absturz noch ein Vertipper darf den Tresor kosten.

## Lösung

1. **Schlüssel:** Argon2id mit denselben Parametern wie bisher. Die Nummer ist der geheime Zusatz (Parameter K
   aus RFC 9106). Ein leerer Zusatz ergäbe denselben Schlüssel wie keiner, deshalb hat die Nummer einen Typ mit
   fester Länge.
2. **Dateiformat 2:** wie Format 1, der Kopf ist um eine Kennung (20 Bit Zufall) länger. Der ganze Kopf ist
   Associated Data. Nur Tresore mit Zusatznummer haben Format 2.
3. **Notfallcode:** 32 Zeichen Crockford Base32 aus Kennung (20 Bit), Nummer (128 Bit) und Prüfsumme (12 Bit).
   Die ersten vier Zeichen sind die Kennung: So sagt Aegis, welcher Zettel zu einer Datei gehört.
4. **Ablage:** `%LOCALAPPDATA%\Aegis\vault-key.dat`, mit DPAPI für das Windows-Konto geschützt und an einen
   eigenen Zweck gebunden. Getrennt vom Tresor, damit eine Kopie des Tresorordners die Nummer nicht enthält.
   DPAPI schützt dabei einen frischen Zufallsschlüssel; mit ihm ist die Nummer verschlüsselt (XChaCha20-Poly1305).

## Umstellen

| Schritt | `vault-key.dat` | Tresor |
|---|---|---|
| vorher | bisherige Nummer (oder keine) | bisheriger Schlüssel |
| 1. neue Nummer sichern | bisherige + neue „Wechsel läuft“ | bisheriger Schlüssel |
| 2. Tresor schreiben und zur Probe öffnen | wie 1 | neuer Schlüssel |
| 3. `.bak` ersetzen, `.old` löschen | wie 1 | neuer Schlüssel |
| 4. aufräumen | nur die neue | neuer Schlüssel |

Nach jedem Schritt passt eine gespeicherte Nummer zur Datei. Nach einem Absturz entscheidet die Kennung im
Dateikopf, welche gilt; das nächste Öffnen holt Schritt 3 und 4 nach. Beim Ausschalten steht die bisherige
Nummer auf „Wechsel läuft“, bis der Tresor ohne sie geschrieben ist.

## Entscheidungen im Detail

- **Datei ohne Zusatznummer** wird abgelehnt, wenn der PC eine aktive Nummer hat. Sonst ließe sich der Schutz
  mit einer Datei von vorher umgehen. Als Backup kann der Nutzer sie zurückholen; geschrieben wird dann mit Nummer.
  Fehlt die Nummer des Tresors auf diesem PC, geht das nur ohne sie: Sie ist danach aus, und Aegis sagt das vorher.
- **Fehlende Nummer, Vertipper, falscher Zettel** stehen fest, bevor das Passwort geprüft wird, und sind nie ein
  Fehlversuch. Sonst könnte „Tresor löschen nach 5“ zuschlagen, weil Windows die Nummer verloren hat.
- **Einschalten, Wechseln, Ausschalten, Anzeigen** verlangen das Master-Passwort. Falsche zählen mit denen beim
  Ändern des Master-Passworts zusammen, falsche PINs beim Anzeigen mit denen im Sperrbildschirm. So bringt keine
  Stelle zusätzliche Versuche. Der Tresor wird dabei nie gelöscht.
- **Vorbereitetes gilt nur für das bisherige Master-Passwort.** Der neue Schlüssel steht schon fest, während der Nutzer
  den Notfallcode abschreibt. Ändert er dazwischen das Master-Passwort, wird die Vorbereitung verworfen. Sonst käme
  beim Einschalten das alte Passwort zurück.
- **Zwischenablage:** Der angezeigte Code ist nicht markierbar, aus dem Eingabefeld lässt sich nichts kopieren. Beim
  Abtippen nach dem Einschalten ist auch Einfügen gesperrt: Nur Abtippen zeigt, dass der Zettel stimmt.
- **Vorleseprogramme** und andere Programme, die Fenster auslesen, bekommen den Code nicht, beim Eintippen nur Punkte.
  Für ihre Abfragen legt Windows Kopien im Speicher von Aegis an, die niemand überschreibt; der Durchlauf auf echtem
  Windows hat sie dort nach dem Sperren gefunden. Nachteil: Beim Aufschreiben braucht Hilfe, wer den Bildschirm nicht sieht.
- **Arbeitsspeicher:** Nummer und Schlüssel liegen auf dem Heap und werden vor der Freigabe überschrieben. Argon2
  und die Prüfsumme rechnen auf einem eigenen Stack, den Windows danach freigibt. Die offene Sitzung hält die Nummer
  nicht; gebraucht wird sie nur kurz. Beim Sperren und beim Verlassen der Einstellungen ist der Code weg.
- **Ausgabe des Zufallsgenerators.** Im Durchlauf auf echtem Windows lag die frische Nummer manchmal noch fast ganz im
  Vorrat, den der Generator von Windows im Programm anlegt. Aegis kommt dort nicht zum Löschen heran. Deshalb holt
  `fill_random` jetzt 1024 Byte und leitet das Geheimnis über Blake2b daraus ab. Das gilt für allen Zufall in Aegis, auch
  für erzeugte Passwörter.
- **DPAPI bekommt die Nummer nie zu sehen**, als Vorsorge: Bleibt in den Zwischenspeichern von Windows etwas liegen, ist es
  der Zufallsschlüssel. Er nützt nur zusammen mit `vault-key.dat`, und die kann im selben Windows-Konto ohnehin jeder öffnen.
- **Neuer Tresor** nach einem gelöschten beginnt ohne Zusatznummer; eine übrig gebliebene wird gelöscht.

## Grenzen

- Schadsoftware im Windows-Konto des Nutzers kann die Nummer lesen, wie auch alles andere in Aegis.
- Kopien von vor dem Einschalten bleiben allein mit dem Master-Passwort lesbar.
- Ohne Notfallcode und ohne den bisherigen PC ist der Tresor verloren.
- Setzt ein Administrator das Windows-Passwort zurück, kann Windows den Kontoschutz verlieren. Dann hilft der Notfallcode.
- Die Prüfsumme bemerkt nicht jeden Vertipper (im Mittel rutscht einer von 4096 durch). Das zählt dann als falsches
  Master-Passwort.
