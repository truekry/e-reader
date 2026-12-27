# Prüfprotokoll · e-reader 1.0.0 · 27.12.2026

Geprüft unter Windows 10 x64, Build 19045, bei 100 % Skalierung. Die
Windows-Proben nutzten temporäre Profile und synthetische Bücher. Für die
früheren Update- und Leistungstests siehe [Prüfprotokoll des RC](TESTPROTOKOLL-1.0.0-rc.1.md).

## Änderungen seit dem RC

| Bereich | Ergebnis |
| --- | --- |
| Profilsperre | Zwei Installationen mit demselben `%APPDATA%` sowie zwei Starts derselben portablen Kopie: Der zweite Prozess zeigte den Hinweis, das zusätzlich übergebene Buch wurde nicht importiert. Das erste Fenster blieb bedienbar. Zwei getrennte portable Profile liefen gleichzeitig. |
| Freigabe der Sperre | Neustart nach regulärem Schließen und nach erzwungenem Prozessende erfolgreich. `PRAGMA integrity_check` meldete für alle drei Testdatenbanken `ok`. Auch bei blockiertem Datenpfad ließ sich das Testbuch im ersten Fenster lesen und der zweite Start wurde abgefangen. |
| Buchdetails | Windows UI Automation in DE, EN, FR und ES: gemeinsamer Editor bei 1600 × 900 und 360 × 420, Titel und Favorit gemeinsam gespeichert. Rust-Tests prüfen zusätzlich Rückkehrfokus, Verwerfen-Dialog, Speichern ohne Metadatenänderung sowie getrennte Fehler in SQLite und beim Schreiben von `state.json`. |
| Vorlesen | Mausrad, Ziehen der Scrollleiste und Tastatur unter egui geprüft. Die Ansicht folgt dem nächsten gesprochenen Satz. Nach Stopp lässt sich wieder scrollen und blättern. Tastaturprüfung in Scrollansicht, Einzel- und Doppelseite. |
| Sprachen | Vier Vorschauzeilen in jeder Oberflächensprache. FR/ES-Regeln für denselben Begriff getrennt angewendet. Die neuen YAML-Dateien wurden mit den Kyutai-Vorlagen v4.0.1 nach Anpassung der lokalen Pfade verglichen. |
| Windows | Start mit und ohne `portable.flag`, Vollbild und Rückkehr zur vorherigen Fenstergröße, Suche, Lesezeichen und Neustart bestanden. Beim Wiederherstellen wurden Abbruch, Bestätigung, vorheriges Profil und wiederhergestellte Daten geprüft. |

## Sprachprobe

Mit `french/alba`, `spanish/alba` und `english/alba` startete der Reader die
mitgelieferte Pocket-TTS-Engine jeweils mit der passenden lokalen YAML-Datei
und Stimmdatei. Bei App-Lautstärke 0 funktionierten der Wechsel von Auto-Scroll
zum Vorlesen, Pause, Fortsetzen, Stopp, Beenden des Sprachprozesses und
Speichern der Hörposition.

Die Windows-Ergebnisse stammen aus der 1.0-Vorbereitung. Nach den letzten
Änderungen an Fokus und Fehlermeldungen wurde die Profilsperre mit der unten
genannten EXE nochmals geprüft. In einer abgebrochenen Wiederholung der
Sprachprobe startete die Wiedergabe in FR und ES, die Automatisierung fand
jedoch in den nicht fokussierten Fenstern den eingeblendeten Lautstärkeregler
nicht. Die vollständige Windows-Prüfung wurde nicht erneut durchgeführt.

## Build und Paket

- `cargo test --locked`: **616 bestanden, 0 fehlgeschlagen, 4 regulär
  ignoriert** (Hilfsprozess, zwei geräteabhängige Audiotests und Leistungstest).
- `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`
  und `cargo build --locked --release` erfolgreich.
- `dist/e-reader-1.0.0-windows-x64.zip`: **18.753.734 Bytes**, 28 Dateien,
  entpackt 45.352.851 Bytes. Windows-Datei- und Produktversion `1.0.0`.
  CRC und alle Dateien mit dem Paketordner verglichen. Die EXE entspricht dem
  Release-Build. Die vier YAML-Dateien stimmen bytegenau mit den Quellen und
  den in der EXE eingebetteten Daten überein. Keine Modelle oder Profile im ZIP.
- SHA-256: `d515eed613bc68774f25a3351988bf73ef9ab41641e6981975392b35f7ea3992`

## Offene manuelle Prüfungen

- Bedienung bei hoher Windows-Skalierung auf einem realen Display.
- Fokus und Ansagen mit NVDA oder Windows-Sprachausgabe.
- Hörqualität, Satzpausen und Synchronität von Ton und Markierung.
