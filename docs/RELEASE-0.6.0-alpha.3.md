# e-reader 0.6.0-alpha.3 – Windows x64

Vorabversion für die gemeinsame Prüfung von Suche, Lesezeichen und Vollbild.
Die Abnahme mit aktiver und pausierter Sprachausgabe und verschiedenen
Windows-Skalierungen steht noch aus.

- **Strg+F** durchsucht die Lesefassung. **F3** und **Umschalt+F3** wechseln
  zwischen Treffern. Im Suchfeld bewegen die Pfeiltasten den Cursor.
- **Strg+B** setzt ein Lesezeichen an der ersten sichtbaren Textstelle.
  Unter **Inhalt → Lesezeichen** springt ein Doppelklick zur Stelle.
  Per Rechtsklick lassen sich Einträge umbenennen oder nach Bestätigung löschen.
- **F11** wechselt ins Vollbild. Die Maus am oberen Rand blendet die Leisten ein.
  **Esc** schließt zuerst das offene Menü oder den Dialog.

Suche und Lesezeichen sind auch über das Kontextmenü im Buch verfügbar.
Bereits belegte Tastenkürzel haben Vorrang. Freie Tasten lassen sich in den
Einstellungen zuweisen.

## Update von 0.5.0 und Rückkehr

1. Alle Instanzen schließen. Den bisherigen Programmordner samt `data`,
   `portable.flag` und gegebenenfalls `tts/languages` separat sichern.
   Ohne `portable.flag` liegt das Profil in `%APPDATA%\e-reader`.
2. Das ZIP in einen neuen, beschreibbaren Ordner entpacken. Eine **Kopie**
   des bisherigen Profils als `data` neben die neue EXE legen. `portable.flag`
   beibehalten. Bei Bedarf eigene Sprachmodelle und Stimmen übernehmen.
3. Originalexport, bearbeitete Kapitel, Lesestellen, Einstellungen und
   Ausspracheregeln mit der bisherigen Installation vergleichen.
4. Zur Rückkehr die Testfassung schließen und die bisherige EXE mit dem
   unveränderten Profil starten. Änderungen aus der Testfassung getrennt
   aufbewahren. 0.5.0 kann beim Speichern neue Lesezeichen entfernen.
