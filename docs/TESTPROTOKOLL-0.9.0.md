# Prüfprotokoll 0.9.0 · Windows x64 · 27.12.2026

Zwischenversion für den Lesekomfort. Die Prüfungen liefen headless in egui und
in Rust-Tests. Die gezielten Rust-Tests des Windows-Workflows (Bibliothek,
`i18n_settings` und `reader_pipeline`) bestanden lokal.

| Prüfung | Ergebnis |
|---|---|
| Headless Reader: Scrollen und Blättern | Einzel- und Doppelseite mit Tasten, Rad und Rand; Erhalt der Lesestelle bei Wechsel von Modus, Schrift und Breite; Auto-Scroll mit Tempo und Kapitelgrenzen; Markierung/Auswahl samt Silbentrennung und Klartext; Bildzoom und Fußnote |
| Headless App | Verlauf zurück/vor/letzte reguläre Stelle; gewichtete Kapitel bei stark ungleichen Längen; Sprung zu einem Prozentwert, Rückrechnung und Buchende, Restzeit und Tempo; Buchprofilwechsel mit zwei Büchern; Löschung und Buchstimmen |
| Headless egui: Oberfläche | Darstellung (Sepia, Eigenfarben, Schrift, Abstand, Modi) bei 400 px; Navigationstastenkürzel schmal und breit; i18n-Schlüssel in DE, EN, FR und ES |
| EPUB-Darstellung und Bearbeitung | Tabellen und Inline-CSS; lokales SVG und Grenzen; gültige und defekte eingebettete Fonts samt Fallback; Tests bearbeiteter Fassungen |

## Offen

- Desktop- und Vollabnahme bei 1.0 RC stehen aus.
