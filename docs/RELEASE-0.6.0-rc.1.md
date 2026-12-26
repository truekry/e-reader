# e-reader 0.6.0-rc.1 – Windows x64

Freigabekandidat für die gemeinsame Prüfung von Suche, Lesezeichen und Vollbild.
Die reale Prüfung mit aktiver und pausierter Sprachausgabe sowie verschiedenen
Windows-Skalierungen steht noch aus.

## Korrekturen seit 0.6.0-alpha.3

- **Seitenleiste:** Inhalts- und Lesezeichen-Tabs teilen sich die Kopfzeile mit
  dem Schließen-Knopf. Auf schmalen Fenstern kürzen die Beschriftungen mit
  Auslassung; die Suche erhält beide Panels.
- **Suche:** Der Trefferdialog verschiebt die Lesefläche nicht mehr und weicht
  dem aktiven Treffer aus.
- **Tastenkürzel:** Die Befehle stehen bei ausreichender Breite in zwei Spalten.
- **Wörterbuch:** Bei ausreichender Breite stehen zwei Einträge pro Reihe.
  Löschen ist als Mülleimer mit Tooltip in derselben Zeile wie die Checkbox.
- **Vorlesen:** Stimme und Vorschau stehen als gleich breite, gleich hohe Karten
  nebeneinander und stapeln auf schmalen Fenstern.

## Offen vor der Freigabe

- Reale Prüfung mit installierter Stimme bei aktiver und pausierter Wiedergabe.
- Vollständiger Maus- und Tastaturdurchlauf in DE, EN, FR und ES bei echten
  Windows-Skalierungen, auch im Vollbild.

## Update von 0.6.0-alpha.3 oder 0.5.0 und Rückkehr

1. Alle Instanzen schließen. Den bisherigen Programmordner samt `data`,
   `portable.flag` und gegebenenfalls `tts/languages` separat sichern.
   Ohne `portable.flag` liegt das Profil in `%APPDATA%\e-reader`.
2. Das ZIP in einen neuen, beschreibbaren Ordner entpacken. Eine **Kopie**
   des bisherigen Profils als `data` neben die neue EXE legen. `portable.flag`
   beibehalten. Bei Bedarf eigene Sprachmodelle und Stimmen übernehmen.
3. Originalexport, bearbeitete Kapitel, Lesestellen, Einstellungen, Lesezeichen
   und Ausspracheregeln mit der bisherigen Installation vergleichen.
4. Zur Rückkehr die Testfassung schließen und die bisherige EXE mit dem
   unveränderten Profil starten. Änderungen aus der Testfassung getrennt
   aufbewahren. 0.5.0 kann beim Speichern neue Lesezeichen entfernen.
