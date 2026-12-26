# e-reader 0.6.0 – Windows x64

Zwischenversion für Lesen und Navigation. Enthalten sind Volltextsuche,
Lesezeichen und Vollbild. Die fünf Layoutkorrekturen stammen seit
0.6.0-alpha.3 und waren bereits im RC enthalten; das
[RC-Prüfprotokoll](https://github.com/truekry/e-reader/blob/v0.6.0-rc.1/docs/TESTPROTOKOLL-0.6.0-rc.1.md)
dokumentiert den damaligen Stand, die Wiedergabe ist inzwischen geprüft. Die
vollständige Abnahme folgt bei 1.0 RC.

## Neu in 0.6.0

- **Volltextsuche:** `Strg+F` oder Rechtsklick → Suche durchsucht die
  Lesefassung, optional nur das Kapitel, mit ganzen Wörtern und
  Groß-/Kleinschreibung. `F3` / `Umschalt+F3` wechseln über Kapitelgrenzen,
  Pfeiltasten bleiben im Eingabefeld. Trefferzähler und ausklappbare Liste.
- **Lesezeichen:** `Strg+B` oder Rechtsklick → Lesezeichen setzt an der ersten
  sichtbaren Stelle ein Lesezeichen, optional benannt. Unter Inhalt →
  Lesezeichen springt Doppelklick zur Stelle; Rechtsklick öffnet Springen,
  Umbenennen und Löschen mit Bestätigung. Pro Buch gespeichert.
- **Vollbild:** `F11` oder Knopf wechselt zwischen Vollbild und vorheriger
  Ansicht; Leisten blenden am oberen Rand ein, `Esc` schließt zuerst Menü oder
  Dialog.
- **Verbesserungen seit 0.5.0:** Die Tabs Inhaltsverzeichnis und Lesezeichen
  teilen sich die Kopfzeile mit dem Schließen-Knopf; der Suchdialog schwebt und
  weicht dem aktiven Treffer aus; Tastenkürzel und Wörterbuch stehen bei
  ausreichender Breite jeweils in zwei Spalten, der Papierkorb steht mit
  Tooltip neben der Checkbox; die Vorlesekarten sind gleich breit und gleich
  hoch und stapeln auf schmalen Fenstern.

## Update von 0.5.0 oder Vorabversionen und Rückkehr

1. Alle Instanzen schließen. Den bisherigen Programmordner samt `data`,
   `portable.flag` und gegebenenfalls `tts/languages` separat sichern. Ohne
   `portable.flag` liegt das Profil in `%APPDATA%\e-reader`.
2. Das ZIP in einen neuen, beschreibbaren Ordner entpacken. Eine **Kopie** des
   bisherigen Profils als `data` neben die neue EXE legen. `portable.flag`
   beibehalten. Bei Bedarf eigene Sprachmodelle und Stimmen übernehmen.
3. Originalexport, bearbeitete Kapitel, Lesestellen, Einstellungen,
   Lesezeichen und Ausspracheregeln mit der bisherigen Installation vergleichen.
4. Zur Rückkehr die Testfassung schließen und die bisherige EXE mit dem
   unveränderten Profil starten. Änderungen aus der Testfassung getrennt
   aufbewahren. 0.5.0 kann beim Speichern neue Lesezeichen entfernen.

## Restprüfungen

- **Wiedergabe:** Mit der mitgelieferten Engine und dem verifizierten Modell
  `english`/`alba` stumm bei App-Lautstärke 0 abgenommen: Such- und
  Lesezeichensprung jeweils während aktiver und pausierter Wiedergabe sowie
  Fortsetzen stabil (12 bzw. 15 s). Kein Hörtest.
- **Sprachen:** Gezielter Windows-UIA-Test für Suche und Lesezeichen nach
  Neustart in DE, EN, FR und ES zweimal bestanden; F11 normal und maximiert
  bestanden.
- **Skalierung:** 100–200 % in egui simuliert; beide realen Monitore laufen mit
  100 %, keine Änderung an Windows.
- **Offen für 1.0 RC:** Vollständige Maus- und Tastaturabnahme bei echter hoher
  DPI für alle vier Sprachen, einschließlich schmalem Fenster und Vollbild.
