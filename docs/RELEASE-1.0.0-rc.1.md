# e-reader 1.0.0-rc.1 – Windows x64 (Vorabversion)

Vorabversion auf dem Weg zu 1.0.0, **keine stabile 1.0-Freigabe**. Enthalten
sind die Funktionen aus 0.10.0 sowie die folgenden Änderungen. Das Release-ZIP
enthält weiterhin **keine Sprachmodelle und Stimmen**; diese werden separat
unter `tts\languages` installiert.

**Noch offen:** Hörtests mit Screenreader und Vorlesestimmen sowie die
Bedienung bei echter hoher Windows-Skalierung.

## Neu in 1.0.0-rc.1

- **Auto-Scroll im Kapitel:** Oben in der Scrollansicht ein- und ausschalten.
  Der Regler unten rechts und Strg+Auf/Ab steuern dann das Tempo (10–300 px/s).
  Vorlesen beendet Auto-Scroll und schaltet den Regler auf Lautstärke zurück.
- **Kapitelwechsel:** Unter **Einstellungen → Typografie** lässt sich der
  automatische Wechsel für Scrollen, Blättern und Vorlesen abschalten.
  Die Kapitelknöpfe und Alt+Links/Rechts bleiben verfügbar.
- **Lesestelle:** Beim wiederholten Wechsel zwischen Scrollen, Einzel- und
  Doppelseite sowie bei Schrift- und Fensteränderungen bleibt die Zielstelle
  sichtbar.
- **Oberfläche:** Auswahlrahmen wie bei „Inhalt“, mittiger Zurücksetzen-Knopf,
  zwei Spalten für Darstellung, Typografie und Ausspracheeinträge bei genügend
  Platz. Die Boxen in den Einstellungen sind zeilenweise ausgerichtet,
  auch wenn lange Beschriftungen bei den Tastenkürzeln umbrechen. Das Regal
  zeigt ein Zahnrad und eigene Knöpfe für Statistik und Sicherungen. Suche,
  Sortierung und Filter stehen in breiten Fenstern in einer Zeile.
  Autorennamen lassen sich über die Suche finden; der separate
  Autorfilter und die Autorensortierung entfallen.
- **Am Kapitelende stoppen:** Das Zeitmenü des Einschlaftimers bietet
  zusätzlich **Am Kapitelende stoppen** anstelle einer Minutenwahl. Die aktive
  Wahl wird am Zeitsymbol gekennzeichnet und lässt sich im selben Menü
  abbrechen. Die Kapitelwahl pausiert nur vor dem automatischen Kapitelwechsel:
  Erreicht das Vorlesen das Kapitelende, pausiert es vor dem Wechsel, ohne das
  nächste Kapitel zu laden; **Fortsetzen** beginnt einmalig im nächsten lesbaren
  Kapitel. Danach gilt wieder die normale Fortsetzung. Bei Auswahlwiedergabe,
  am Buchende und bei manuellem Kapitelwechsel stoppt das Vorlesen wie bisher.
  Die normalen Zeiten (5, 10, 15, 30, 60 Minuten) bleiben erhalten und ersetzen
  die Kapitelende-Wahl wechselseitig; Abbrechen, Stopp, manueller
  Kapitelwechsel, Sprung und Fehler heben die Kapitelende-Pause auf. Im
  360×420-Fenster bei aktiver Wiedergabe erscheint der aktive Kapiteltimer als
  kompaktes Symbol mit lokalisiertem Tooltip und AccessKit-Namen statt des
  Kurzlabels; Kapitelwechsel gehen dort per Alt+Links/Rechts oder Inhalt, ab
  ausreichender Breite erscheinen die Pfeile wieder.
- **Satzgrenzen und Auswahl:** Isolierte Anführungszeichen in `" ...`-Folgen
  und Ellipsen werden nicht mehr gesprochen; benachbarte Sätze behalten ihre
  Positionen und Pausen. Das gilt auch für eine auf reine Satzzeichen
  angeschnittene Auswahl; normale Auswahl und direkte Rede bleiben erhalten.
- **Bibliothek und Regal per Tastatur:** Die fokussierte Buchkarte öffnet mit
  Enter oder Leertaste. Umschalt+F10 oder die Menütaste öffnet bei fokussierter
  Buchkarte dasselbe Kontextmenü wie der Rechtsklick; Pfeile, Enter, Esc und ein
  sichtbarer Fokus führen durch Karten, Menüs und Dialoge. Sortierung und Filter
  sind auch per Tastatur bedienbar.
- **Suche und Lesezeichen per Tastatur:** In der Suche führt Tab zur
  Ergebnisliste (Öffnen mit Enter); Treffer sind per Tab fokussierbar und werden
  mit Enter geöffnet. Unter Inhalt → Lesezeichen sind Umbenennen und Löschen pro
  Zeile als fokussierbare Symbole erreichbar: Tab bzw. Umschalt+Tab zum Symbol,
  Enter, Name bestätigen bzw. Löschung bestätigen, Esc bricht ab; der
  Rechtsklick bleibt.
- **Lesetext und Bedienhilfen:** Der Lesetext ist über Tab erreichbar; Links,
  Fußnoten und Bilder lassen sich per Tab fokussieren und mit Enter auslösen,
  der Bildzoom schließt per Esc. Beim Kapitelwechsel behält der Lesetext
  den Tastaturfokus auch bei längeren Ladezeiten. Umschalt+F10 oder die Menütaste öffnet bei
  fokussierter Lesefläche dasselbe Kontextmenü wie ein Rechtsklick.
- **Auswahl und Kopieren per Tastatur:** Strg+A wählt den Lesetext des
  Kapitels, Strg+C kopiert die Auswahl. Umschalt+Links/Rechts wählt einzelne
  Zeichen (auch kombinierte), Strg+Umschalt+Links/Rechts Wörter,
  Umschalt+Auf/Ab zeilenweise, Umschalt+Pos1/Ende absatzweise und
  Strg+Umschalt+Pos1/Ende bis Kapitelanfang bzw. -ende. **Auswahl vorlesen**
  steht im Kontextmenü.
- **Escape und Verlauf:** Escape schließt zuerst das oberste Menü (z. B. eine
  Auswahl in den Einstellungen), dann die Einstellungen und kehrt danach zum
  Dokument zurück. Alt+Umschalt+Pfeile folgen weiter dem Verlauf.

## Sichern und Wiederherstellen

Die ausführlichen Schritte stehen in `README.md` im
ZIP und in [docs/EINSCHRAENKUNGEN.md](https://github.com/truekry/e-reader/blob/v1.0.0-rc.1/docs/EINSCHRAENKUNGEN.md).

1. Vorher alle anderen Instanzen schließen und freien Platz prüfen; die App
   prüft ihn nicht vorab. Eine Sicherung braucht im Zielordner etwa den
   doppelten Platz des Profils, eine Wiederherstellung neben dem Datenordner
   Platz für die entpackten Dateien und das bisherige Profil. Sicherungen
   außerhalb des Profilordners aufbewahren, am besten auf einem anderen
   Laufwerk.
2. **Bibliothek sichern** schreibt `e-reader-backup-<PID>-<…>.zip` mit
   `library.sqlite3`, `state.json` und – falls vorhanden – `pronunciation.json`.
   Sprachmodelle und Stimmen unter `tts\languages` sowie fremde Dateien sind
   **nicht** enthalten.
3. **Sicherung wiederherstellen** geht nur vom Regal (Buch, Kapiteleditor
   und laufenden Öffnungsvorgang vorher schließen), fragt nach Bestätigung und
   ersetzt das aktuelle Profil vollständig. Das ZIP wird vorher vollständig
   geprüft; die bisherigen Profildateien wandern als
   `e-reader-previous-<…>` neben den Datenordner, fremde Dateien und `tts`
   bleiben unangetastet. Meldet die App einen unvollständigen Rücktausch, ist
   das Profil gesperrt: zuerst den Datenordner, den genannten
   `e-reader-previous-<…>`-Ordner und etwaige `e-reader-restore-<…>`-Ordner
   separat sichern und prüfen, nichts blind überschreiben.
4. **Manuelle Rückkehr:** App schließen, die aktuellen `library.sqlite3`,
   `state.json` und gegebenenfalls `pronunciation.json` beiseitelegen und die
   gleichnamigen Dateien aus `e-reader-previous-<…>` zurückkopieren; fremde
   Dateien und Sprachmodelle bleiben an ihrem Platz. Danach starten und den
   vorherigen Ordner erst löschen, wenn die Rückkehr geprüft ist. Bei
   gemeldetem unvollständigem Rücktausch nicht blind zurückkopieren.

## Update ab 0.5.0

1. Alle Instanzen schließen und die bisherige Version samt Profil für die
   Rückkehr aufbewahren. 0.5.0–0.9.0 haben noch kein Sicherungsmenü: dort den bisherigen
   Programmordner samt `data`, `portable.flag` und gegebenenfalls
   `tts\languages` getrennt sichern. Bei 0.10.0 kann zusätzlich **⋯ → Bibliothek
   sichern** genutzt werden.
2. Das ZIP in einen neuen, beschreibbaren Ordner entpacken. Eine **Kopie** des
   bisherigen Profils als `data` neben die neue EXE legen und `portable.flag`
   beibehalten; das bisherige Profil nicht überschreiben. Eigene Sprachmodelle
   und Stimmen unter `tts\languages` sind nicht im ZIP enthalten und werden bei
   Bedarf separat übernommen.
3. Originalexport, bearbeitete Kapitel, Lesestellen, Einstellungen,
   Lesezeichen, Ausspracheregeln, Stimmwahl und Leseprofile mit der bisherigen
   Installation vergleichen. Ein Profil aus 0.10.0 kann ohne Umbau übernommen
   werden. Für die Wiederherstellung in 1.0.0-rc.1 darf ein ZIP nur
   `library.sqlite3`, `state.json` und gegebenenfalls `pronunciation.json`
   enthalten; weitere Einträge werden abgelehnt.

## Rückkehr zu 0.5.0–0.10.0

Die 1.0.0-rc.1 schließen und die aufbewahrte frühere Version (0.5.0–0.10.0)
mit dem unveränderten oder aus der Sicherung bzw. (nach erfolgreicher Wiederherstellung) aus
`e-reader-previous-<…>` zurückkopierten Profil starten; Änderungen aus der
Vorabversion getrennt aufbewahren. Vor der Rückkehr das Profil einschließlich
`data` sichern. 0.5.0–0.9.0 kennen die 0.10-Angaben in `state.json` nicht
(Favoriten, Organisation, Sammlungen, Lesestatus und Statistik) und können sie
beim Speichern entfernen; die Tabelle `book_language` in `library.sqlite3`
bleibt ungenutzt. 0.5.0 kennt zusätzlich keine Lesezeichen und Leseprofile;
ältere Fassungen können neue Angaben entsprechend verwerfen.
`pronunciation.json` und eigene Sprachmodelle bleiben von der Rückkehr
unberührt.
