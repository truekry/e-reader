# Prüfprotokoll 0.7.0 · Windows x64 · 26.12.2026

Zwischenversion für Textinteraktion. Die automatisierten Tests prüfen den von
egui erzeugten Kopierbefehl (`CopyText`).

| Prüfung | Ergebnis |
|---|---|
| Gezielte Rust-Tests aus dem Windows-Workflow (Bibliothek und i18n-Integration) | lokal bestanden |
| Headless egui: Auswahl | über sichtbare Zeilen, Umlaut, Link und Absätze selektiert |
| Headless egui: Wort/Absatz | Doppelklick wählt ein Wort, Dreifachklick einen Absatz |
| Headless egui: Kontextmenü | Auswahl bleibt bei Rechtsklick; **Suche** und **Lesezeichen** bleiben erreichbar; Kapiteleditor über **Kapitel bearbeiten** |
| Headless egui: Kopieren | identischer Klartext ohne synthetische Bildschirmumbrüche über Menü, `Strg+C` und `Event::Copy`; ein Textfeld behält seine eigene Kopieraktion |
| Headless egui: Aufheben | `Esc` wirkt vor Vollbild; Auswahl beim neuen Kapitel und bei `clear` aufgehoben |
| Vorlesevorschau | Testsatz mit 120 Unicode-Zeichen per Einfügen und Tippen angenommen, keine Überschreitung |
| Einstellungen | Zahnrad in der Menüleiste und im schmalen Regal, lokalisierte Namen und Klick in DE, EN, FR und ES; breite Regal-Texttaste erhalten |

## Offen

- Echte Windows-Zwischenablage und Desktop-Prüfung (Maus, hohe DPI) nicht
  geprüft; volle Abnahme bei 1.0 RC.
- Die gezielten Filter sind kein vollständiger Testlauf.
