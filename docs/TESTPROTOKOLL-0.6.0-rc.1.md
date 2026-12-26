# Prüfstand 0.6.0-rc.1 · Windows x64 · 26.12.2026

Das RC-Paket umfasst Volltextsuche, Lesezeichen, Vollbild sowie die
GUI- und Wiedergabekorrekturen der Sidebar-Kopfzeile, der responsiven
Tastenkürzel-Liste und der Satzmarkierung.

| Prüfung | Ergebnis |
|---|---|
| `cargo test --locked` | 427 bestanden, 4 regulär ignoriert (Testhilfsprozess, zwei Audiotests, Leistungstest); Lauf vor dem Wechsel auf gezielte Tests |
| `cargo fmt --all -- --check` und `cargo clippy --locked --all-targets -- -D warnings` | bestanden |
| Gezielte GUI-/App-Tests | Sidebar-Kopfzeile bei 256 pt in DE (beide Tabs und X in einer Zeile, ungekürzt, volle Accessible Names), Fokusreihenfolge, Suchpanel-Erhalt, Tastenkürzel zweispaltig ab 720 pt; Wiedergabe-Regression mit simulierter Session (`Control`, `Playing`, `SegmentStarted`, Pause): Such- und Lesezeichensprung im Kapitel bleiben trotz neuer Satzmeldung an ihrer Position |
| `million_word_search_and_chapter_load` im Release-Build | 1 Million Wörter / 100 Kapitel in 280,5 ms, ohne GUI |
| Windows-Release-ZIP | 26 Dateien, SHA-256 `6a0b0318af169719cf7275f82b1f9b09e03fdbb4960ee9b8d08148d93ac30f61` |
| `packaging/check-startup.ps1` mit `epub2_nested.epub` | 325 ms (AppData) bzw. 323 ms (portabel), Position jeweils gespeichert, beide Prozesse mit Exit-Code 0 beendet |
| `python tests/fullscreen.py` | normales und maximiertes Fenster mit identischen Grenzen wiederhergestellt |
| `windows_acceptance.py`, zweimal DE/EN/FR/ES | bestanden per UIA und Testprofil mit umbelegten Einzeltasten, ohne echte Rechtsklicks: Lesezeichen nach Neustart erhalten, Sidebar und Kapitelgrenzen stabil auch bei geöffneter Trefferliste (1 von 4) |
| Windows-Debug-QA (100 %, Deutsch, 1650 × 1200) | Tastenkürzel 2 × 780 pt; Wörterbuch 2 × 776 pt; Papierkorb 24 × 24 neben Checkbox; Vorlesekarten je 791 × 428, bei sehr langem Satz beide 653 hoch |

## Offen (reale Prüfung)

- Wiedergabe mit installierter Stimme und hörbarem Ton bei aktiver und
  pausierter Sprachausgabe; die App-Simulation ist belegt, im
  Arbeitsverzeichnis fehlen die Sprachmodelle.
- Hohe Windows-Skalierungen am realen Fenster prüfen.
