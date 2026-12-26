# Prüfstand 0.6.0-alpha.3 · Windows x64 · 26.12.2026

Die Vorabversion umfasst Volltextsuche, Lesezeichen und Vollbild. Der
Doppelklick auf Buchtext öffnet wie in 0.5.0 den Kapiteleditor.

| Prüfung | Ergebnis |
|---|---|
| `cargo test --locked` | 417 bestanden, 4 standardmäßig ignoriert (Testhilfsprozess, zwei Audiotests, Leistungstest) |
| `cargo fmt --all -- --check` und `cargo clippy --locked --all-targets -- -D warnings` | bestanden |
| `million_word_search_and_chapter_load` im Release-Build, separat | 100 Treffer in 100 Kapiteln mit einer Million Wörtern in 284 ms, ohne GUI |
| `packaging/check-startup.ps1` mit `the-stars-revolt.epub` | Fenster nach 396 ms (AppData) bzw. 293 ms (portabel), Position gespeichert, beide Prozesse mit Code 0 beendet |
| `python tests/fullscreen.py dist/e-reader-0.6.0-alpha.3-windows-x64/e-reader.exe` | normales und maximiertes Fenster nach F11/Esc bzw. F11/F11 mit identischen Grenzen wiederhergestellt |
| Upgrade einer Kopie des portablen 0.5.0-Testprofils | Original und synthetisch geänderte EPUB-Fassung bytegleich erhalten; Position, eingestellte Lautstärke und Ausspracheeintrag erhalten |
| egui-Eingabetests DE/EN/FR/ES | Suche mit Kapitelwechsel in beide Richtungen, Fokusrückgabe, Lesezeichen, Esc-Reihenfolge bei simulierten Skalierungen von 100 bis 200 % bestanden |

## Vor der Freigabe offen

- Vollständiger Maus- und Tastaturdurchlauf in allen vier Sprachen bei
  unterschiedlichen echten Windows-Skalierungen, auch im Vollbild.
- Lesezeichen nach Änderungen und Neustart im realen Lesefenster prüfen.
- Suche und Lesezeichen bei aktiver und pausierter Wiedergabe mit installierter
  Stimme prüfen. Der automatische Test der Satzmarkierung und des manuellen
  Sprungs lief ohne Audio. Im Arbeitsverzeichnis fehlen die Sprachmodelle.
