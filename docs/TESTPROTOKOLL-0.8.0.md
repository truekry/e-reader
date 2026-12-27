# Prüfprotokoll 0.8.0 · Windows x64 · 27.12.2026

Zwischenversion für das Vorlesen. Die Prüfungen liefen headless in egui und in
isolierten Rust-Tests; die drei Tests mit echter Pocket TTS waren temporär und
keine CI-Tests. Gezielte Rust-Tests aus dem Windows-Workflow sind lokal
bestanden, ebenso `cargo fmt --all -- --check` und
`cargo clippy --locked --all-targets -- -D warnings`.

| Prüfung | Ergebnis |
|---|---|
| Headless egui: Einschlaftimer | Popup per Tastatur bedient, Abbruch funktioniert |
| Headless egui: Satzknöpfe | Playing und Paused, Breiten 360–1000 in DE, EN, FR und ES; schmale Pausenregler nach Korrektur |
| Vorlesevorschau | auf 120 Zeichen begrenzt |
| Headless egui: Auswahl | inklusive Umlaute und Links; Kapitel- und Auswahlsätze |
| Isolierte Tempo-Rusttests | Einzeltöne 220/440 Hz bei 0,5–2×; 1× bitgleich; Ausgaben höchstens 2400 Frames |
| Echte Pocket TTS (lokal `english`/`alba`, WinMM) | stumm bei Lautstärke 0 ohne Fenster, 3 gezielte Tests bestanden: Startindex 1 ergibt Ereignisse 1 und 2; ab Satzindex 1 (zweiter Satz) bis Ende 6,750 s bei 1×, 3,450 s bei 2×; keine Ereignisse in 1,2 s Pause, danach fortgesetzt |
| Headless ReaderApp mit echtem Worker | zwei automatische Übergänge (1→2→3); Timerfrist über versetzten Zeitwert ausgelöst, 1,410 s ohne Fortschritt, danach fortgesetzt; normaler Drop und Öffnen in frischer ReaderApp mit Storage setzt in Kapitel 3, Satz 2 fort; Auswahl gibt nur 2 von 5 Sätzen wieder, danach Idle im gleichen Kapitel |
| Headless Regressionstest `stop_keeps_last_heard_sentence_and_resume_survives_storage_roundtrip` | nach Korrektur bestanden: auch bei mehreren Renderframes, mehrfachem Speichern, Schließen und Neustart bleibt der zuletzt gehörte Satz erhalten; manuelle Sprünge haben Vorrang |

## Offen

- Hörqualität, Bildschirm-Lautsprecher-Synchronität, Desktop-Prüfung und
  Vollabnahme bei 1.0 RC stehen aus.
