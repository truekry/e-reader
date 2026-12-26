# e-reader

Portabler Offline-Reader für Windows 10 und 11 (x64). Die lokale Bibliothek speichert Bücher, bearbeitete Lesefassungen und die letzte Leseposition. Schrift, Layout, Farbschema und Tastenkürzel lassen sich anpassen.

## Loslesen

Das Windows-ZIP unter [Releases](https://github.com/truekry/e-reader/releases) herunterladen, entpacken und `e-reader.exe` starten. Vor einem Update den Reader schließen und den Ordner `data` sichern.

Zum Vorlesen auf Deutsch oder Englisch nutzt der Reader Pocket TTS mit einem eigenen Aussprachewörterbuch. Dafür sind AVX2 und [separat installierte Stimmen und Modelle](packaging/tts/languages/README.md) erforderlich.

## Entwicklung

Unter Windows mit Rust ab 1.95 und den MSVC-Buildtools:

```powershell
cargo test --locked
cargo build --locked --release
```

[Roadmap](Roadmap_to_release.md) · [Systemvoraussetzungen](docs/SYSTEMVORAUSSETZUNGEN.md) · [Einschränkungen](docs/EINSCHRAENKUNGEN.md) · [Lizenz](LICENSE)
