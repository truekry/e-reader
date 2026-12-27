# Prüfprotokoll 0.10.0 · Windows x64 · 27.12.2026

Zwischenversion für die Bibliothek. Die Prüfungen liefen headless in egui und
in Rust-Tests im gemeinsamen Projekt. Die gezielten Tests des Windows-Workflows
(`--lib` und `--test i18n_settings`) bestanden lokal.

| Prüfung | Ergebnis |
|---|---|
| Sicherung und Wiederherstellung | Echte SQLite-Bibliothek mit zwei importierten EPUB-Testbüchern samt Originalen, Bearbeitung, Metadaten, Sprache, Buchreihe mit Band 2/10, Favorit, Schlagwörtern, Genre, Sammlung, Lesestatus, Fortschritt und Statistik, 0.9-Leseprofil, Leseposition, Hörposition, Stimme, Lesezeichen und Aussprachewörterbuch; Sicherung in ein frisches Profil eingespielt, danach Vergleich von Zustand, Originalexporten und Daten |
| Regal | Reihenfolge und kombinierte Filter gesondert in Regaltests geprüft |
| Headless egui: Oberfläche | Regal bis 360 × 420 px, Statistik, Menü und Organisation; Zugriff über egui/AccessKit in DE, EN, FR und ES |
| Migration und Grenzen | Daten aus 0.9 übernommen; mehr als 40 Sammlungen über Bücher; Lesepausen bei Inaktivität und Lesestatistik; defekte Sicherung, SQLite-Begleitdateien, Rücknahme, geschütztes Vorprofil und Save/Drop beim Datenschutz: Nach einem fehlgeschlagenen Rücktausch bleiben die vorherigen Dateien geschützt. Automatisches Speichern und Beenden überschreiben das gesperrte Profil nicht; neue Meldungen für Sicherung/Restore und Platzhalter in allen vier Katalogen |

## Offen

- Native Windows-Dialoge stehen aus.
- Desktop- und Vollabnahme bei 1.0 RC stehen aus.
