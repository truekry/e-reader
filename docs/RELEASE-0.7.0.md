# e-reader 0.7.0 – Windows x64

Zwischenversion für Textinteraktion. Enthalten sind Textauswahl und Kopieren,
ein erweitertes Kontextmenü, das Zahnrad für die Einstellungen und die auf
120 Zeichen begrenzte Vorlesevorschau.

## Neu in 0.7.0

- **Textauswahl:** Mit der Maus über Zeilen und Absätze hinweg auswählen.
  Doppelklick wählt ein Wort, Dreifachklick einen Absatz.
- **Kopieren:** Bei aktiver Auswahl bietet das Kontextmenü **Kopieren** an;
  Rechtsklick in die Auswahl erhält diese, **Suche** und **Lesezeichen**
  bleiben erreichbar. `Strg+C` und der Menüeintrag kopieren denselben Klartext
  in die Zwischenablage. Absatzumbrüche bleiben erhalten, reine
  Bildschirmumbrüche nicht. `Esc` hebt die Auswahl auf.
- **Kapitel bearbeiten:** Ein Doppelklick auf den Buchtext öffnet nicht mehr den
  Editor, sondern wählt ein Wort. Der Editor öffnet über Rechtsklick →
  **Kapitel bearbeiten**; die Änderung betrifft nur den Buchtext. Ein Doppelklick
  auf ein Lesezeichen springt weiterhin zur gespeicherten Stelle.
- **Einstellungen:** Ein einheitliches Zahnradsymbol ersetzt die früheren
  **Aa**-Schaltflächen, unter anderem in der Menüleiste im Buch und in der
  schmalen Bibliotheksansicht. Tooltips und zugängliche Namen sind in DE, EN,
  FR und ES verfügbar.
- **Vorlesevorschau:** Der Testsatz unter **Einstellungen → Vorlesen → Vorschau**
  ist auf höchstens 120 Zeichen begrenzt, auch beim Einfügen. Umlaute zählen
  dabei als ein Zeichen.

## Sicherung

Vor einem Update alle Instanzen schließen und den bisherigen Programmordner
samt `data`, `portable.flag` und gegebenenfalls `tts/languages` separat sichern.
Ohne `portable.flag` liegt das Profil in `%APPDATA%\e-reader`. Die Bibliothek in
`data\library.sqlite3` und die Einstellungen in `data\state.json` liegen
unverschlüsselt vor; die Sicherung getrennt vom neuen Programmordner aufbewahren.

## Update von 0.6.0 oder 0.5.0

1. Alle Instanzen schließen und die Sicherung anlegen.
2. Das ZIP in einen neuen, beschreibbaren Ordner entpacken. Eine **Kopie** des
   bisherigen Profils als `data` neben die neue EXE legen. `portable.flag`
   beibehalten. Bei Bedarf eigene Sprachmodelle und Stimmen übernehmen.
3. Originalexport, bearbeitete Kapitel, Lesestellen, Einstellungen, Lesezeichen
   und Ausspracheregeln mit der bisherigen Installation vergleichen.

## Rückkehr zu 0.6.0 oder 0.5.0

Die 0.7.0-Fassung schließen und die bisherige EXE mit dem unveränderten Profil
starten. Änderungen aus der Testfassung getrennt aufbewahren. 0.5.0 kennt noch
keine Lesezeichen und kann beim Speichern neue Lesezeichen entfernen.
