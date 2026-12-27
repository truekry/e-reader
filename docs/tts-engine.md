# Pocket TTS für e-reader

Die technische Prüfung von Pocket TTS v4.0.1 stammt aus Version 0.5.
Die Dateiliste enthält auch die für 1.0.0 ergänzten Konfigurationen.
[Stimmen installieren](../packaging/tts/languages/README.md) ·
[Modelltests DE/EN](VOICE-ABNAHME.md) · [Prüfung 1.0.0](TESTPROTOKOLL-1.0.0.md)

## 1. Bereitgestellte Dateien

Beim Paketbau werden diese Dateien nach `tts/` neben `e-reader.exe` kopiert.

| Datei | Größe | SHA-256 |
|---|---:|---|
| `packaging/tts/pocket-tts.exe` | 22.080.000 Bytes | `813cabfc2f8fc7a4e5310deda6025426b3164610dd9f3c3098a6078e5cc1895a` |
| `packaging/tts/LICENSE-pocket-tts.txt` | 1.046 Bytes | `36516aefdc84c5d5a1e7485425913a22dbda69eb1930c5e84d6ae4972b5194b9` |
| `packaging/tts/config/english.yaml` | 1.638 Bytes | `17eaeb84f08d653cc9c8027da24155ad098542a0045fd84cd98c4b6dac6a0459` |
| `packaging/tts/config/german.yaml` | 1.563 Bytes | `60026fdb6ebe1ced7046aae6ada41cec6f2aa0dd7f2a2a97f714e6947a9f106e` |
| `packaging/tts/config/french.yaml` | 1.318 Bytes | `2f6b20f484c77dcb277cdd68025ec53666cf48741fa673e90c4570768f5deb1a` |
| `packaging/tts/config/spanish.yaml` | 1.308 Bytes | `8d5ee835405f0c33f3b459a61070a221ec3f884dcc6b2caf42266d92d4238852` |

- Modelle, Tokenizer, Stimm-Embeddings und Referenzaudios sind im Paket nicht enthalten.
- `LICENSE-pocket-tts.txt` ist die unveränderte `LICENSE` aus dem Release-Archiv (umbenannt). Der Text ist die MIT-Erlaubnis ohne Copyright-Zeile; auch die Quelldatei `LICENSE` im Tag v4.0.1 enthält keine Copyright-Zeile.
- Die Engine ist nicht digital signiert und hat keine Versionsressourcen (`FileVersion`/`ProductVersion` leer). `pocket-tts.exe --version` meldet `pocket-tts 3.3.0` im Release v4.0.1.

## 2. Offizielle Quelle und Hashprüfung

| Angabe | Wert |
|---|---|
| Release | <https://github.com/kyutai-labs/pocket-tts/releases/tag/v4.0.1> (veröffentlicht 2026-10-21T13:14:05Z) |
| Tag/Commit | `v4.0.1` → `a922b912dfa366975294afb568d815b305acde5d` |
| Archiv | `pocket-tts-3.3.0-x86_64-pc-windows-msvc.zip`, 7.914.990 Bytes |
| Geforderte Archiv-SHA-256 | `98753041f2e65744b989776f87bccb93f1f574a08afe1890c5427ec94cd6309c` |
| Gemessene Archiv-SHA-256 | `98753041f2e65744b989776f87bccb93f1f574a08afe1890c5427ec94cd6309c` |
| Abgleich | stimmt mit Vorgabe, GitHub-Release-Digest und `SHA256SUMS` des Releases überein |
| Archivinhalt | `pocket-tts-3.3.0-x86_64-pc-windows-msvc/LICENSE` und `pocket-tts.exe` |
| PE-Architektur | x86-64 (`machine = 0x8664`) |
| Quellarchiv | `https://codeload.github.com/kyutai-labs/pocket-tts/zip/refs/tags/v4.0.1`, 986.416 Bytes, SHA-256 `1fe8b71cf0c21ddeb0573249bb77a65aff79ebcd406369fd05edc2fadfff2f1a` |

Die Archiv-SHA-256 wurde **vor dem Entpacken und vor jedem Start** der EXE geprüft. Das Quellarchiv wurde nur in ein temporäres Verzeichnis entpackt; daraus wurden keine Dateien ins Projekt kopiert.

### Durchgeführte Tests

Im Arbeitsverzeichnis `packaging/tts` wurde die bereitgestellte EXE ohne Modelldateien aufgerufen:

| Aufruf | Ergebnis |
|---|---|
| `pocket-tts.exe --help` | Exitcode 0, Unterbefehle `serve`, `generate`, `export-voice` |
| `pocket-tts.exe --version` | Exitcode 0, `pocket-tts 3.3.0` |
| `pocket-tts.exe serve --help` | Exitcode 0, `--host`, `--port`, `--config`, `--default-voice`, `--language`, `--quantize`, `--reload` vorhanden |
| `pocket-tts.exe generate --help` | Exitcode 0 |
| `pocket-tts.exe export-voice --help` | Exitcode 0 |

CPU des Testrechners: Intel Core i7-8700K (6 Kerne/12 Threads); AVX2-Abfrage (`IsProcessorFeaturePresent(40)`) ergab `True`. Diese Hilfe-Aufrufe belegen nur, dass die EXE auf diesem Rechner startet; sie belegen keine Modellinferenz und keine AVX2-Ausführung auf einem Rechner ohne AVX2.

## 3. Lokale Konfigurationen

Die vier Dateien in `packaging/tts/config/` basieren auf den [offiziellen Konfigurationen von Kyutai v4.0.1](https://github.com/kyutai-labs/pocket-tts/tree/v4.0.1/pocket_tts/config). Geändert wurden nur:

- `weights_path` → lokaler Pfad `languages/<sprache>/model.safetensors` (ohne `hf://` und ohne Revisionsangabe),
- `weights_path_without_voice_cloning` → entfernt (keine Remote-Fallback-Referenz),
- `flow_lm.lookup_table.tokenizer_path` → lokaler Pfad `languages/<sprache>/tokenizer.json` (ohne `hf://`).

Alle übrigen Werte sind unverändert. Mit PyYAML wurde geprüft, dass die geparste lokale Struktur exakt der offiziellen Struktur mit diesen Ersetzungen entspricht. In den Nicht-Kommentarzeilen kommen weder `hf://` noch `http://` oder `https://` vor.

Erwartete Laufzeitstruktur (die Engine erwartet die Pfade relativ zum **Arbeitsverzeichnis** `tts/`):

```text
tts/                                  Arbeitsverzeichnis der Engine
  pocket-tts.exe
  LICENSE-pocket-tts.txt
  config/
    english.yaml
    german.yaml
    french.yaml
    spanish.yaml
  languages/                          nur README.md im ZIP
    english/
      model.safetensors
      tokenizer.json
      embeddings/
        <stimme>.safetensors
    german/
      model.safetensors
      tokenizer.json
      embeddings/
        <stimme>.safetensors
    french/                           gleiche Struktur
    spanish/                          gleiche Struktur
```

Der [Reader](../src/tts/server.rs) setzt das Arbeitsverzeichnis des
Sprachprozesses auf `tts/`. Von dort aus löst die Engine die relativen Pfade
zum Modell und zum Tokenizer auf. Die Argumente `--config` und
`--default-voice` enthalten absolute lokale Pfade.

Quellen der YAMLs:
- <https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/pocket_tts/config/english.yaml>
- <https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/pocket_tts/config/german.yaml>
- <https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/pocket_tts/config/french.yaml>
- <https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/pocket_tts/config/spanish.yaml>

## 4. Befunde aus den Rust-Quellen (Tag v4.0.1)

Die Quellen wurden aus `rust/src/` des Tags v4.0.1 gelesen. Die Aussagen in diesem Abschnitt sind, soweit nicht anders vermerkt, **Quelltextbefunde**, keine Messungen an einem laufenden Modellserver. Die externen Crate-Abhängigkeiten (insbesondere `xn-ptts`/`xn`) liegen nicht im Quellarchiv und wurden nicht separat geprüft.

### 4.1 CLI und Start

- `serve` unterstützt `--host` (Standard `localhost`), `--port` (Standard `8000`), `--config`, `--default-voice`, `--language`, `--quantize` und `--reload` (letzteres wird nur akzeptiert und ignoriert). Quelle: `rust/src/main.rs` Zeilen 58–82.
- `--config` und `--language` sind gemeinsam unzulässig; `Config::load` bricht dann ab (`rust/src/config.rs` Zeilen 248–251).
- Der binäre Start ist CPU-only; `generate` lehnt `--device` ungleich `cpu` ab und unterstützt `--checkpoint` nicht (`rust/src/main.rs` Zeilen 217–227). Standardmäßig werden bis zu 4 Threads für Tensoroperationen genutzt; `RAYON_NUM_THREADS` überschreibt das (`main.rs` Zeilen 153–163, `rust/README.md`).
- Reihenfolge bei `serve`: Modell laden → `--default-voice` (oder Ersatzwahl) vollständig auflösen → erst danach bindet der Server den Port. `/health` ist also erst erreichbar, wenn Modell und Standardstimme geladen sind; ein Portkonflikt wird erst nach dieser Last festgestellt (`main.rs` Zeilen 289–308, `server.rs` Zeilen 68–77).
- **Wichtig:** Ohne `--default-voice` wählt `serve --config` die Alba-Referenzaudio-URL aus `defaults.rs` (`custom_weights = true`), nicht eine lokale Stimmdatei. Der Reader muss daher immer explizit eine lokale `.safetensors`-Stimmdatei als `--default-voice` übergeben (`main.rs` Zeilen 299–304, `defaults.rs` Zeilen 173–187).

### 4.2 Pfadauflösung

- `download_if_necessary` gibt lokale Pfade unverändert als `PathBuf` zurück; nur `http://`/`https://` und `hf://` lösen Download-Logik aus (`rust/src/download.rs` Zeilen 9–19).
- `Config::load` prüft bei `--config` nur die Endung `.yaml`/`.yml`, lässt `download_if_necessary` laufen und liest die Datei dann lokal (`config.rs` Zeilen 264–288).
- `weights_path`, `mimi.weights_path`, `flow_lm.weights_path` werden über `download_if_necessary` aufgelöst und anschließend lokal geöffnet (`model.rs` Zeilen 136–171, `weights.rs` Zeilen 186–247). Für lokale Pfade gibt es keinen Download-Fallback; fehlende Dateien enden als Datei-/Ladefehler.
- Der Tokenizer wird über `download_if_necessary(tokenizer_path)` geladen; bei `.json` wird `tokenizers::Tokenizer::from_file` genutzt, sonst SentencePiece (`tokenizer.rs` Zeilen 13–40).
- Eine Stimmdatei wird nur dann als vorbereiteter Stimmzustand importiert, wenn sie auf `.safetensors` endet (`model.rs` Zeilen 238–241, 565–578). Der Import prüft Tensor `transformer.layers.<i>.self_attn/cache` und deren Form gegen die Modellkonfiguration (`model.rs` Zeilen 306–365). Eine Sprach-/Modell-Unverträglichkeit würde dort mit einem Ladefehler auffallen; das wurde nicht praktisch getestet.
- Alle relativen Dateipfade werden zur Laufzeit gegen das Arbeitsverzeichnis aufgelöst. Daraus folgt die Bindung an `CWD = tts/` aus Abschnitt 3.

### 4.3 Offline-Verhalten

- Netzwerkzugriffe sind im Rust-Quelltext ausschließlich an die URL-Präfixe `http://`, `https://` und `hf://` in `download_if_necessary` gebunden (`download.rs` Zeilen 9–18). `hf://` nutzt `hf_hub::HFClientSync` (HF-Cache; laut Kommentar werden `HF_TOKEN`, `HF_ENDPOINT`, `HF_HOME` und ein gespeicherter Login berücksichtigt). `http(s)://` nutzt `reqwest` und einen eigenen Cache unter `~/.cache/pocket_tts` (auf Windows im Benutzerprofil), nicht den HF-Cache (`download.rs` Zeilen 36–77).
- Mit lokalem `--config`, `weights_path`, Tokenizer und `--default-voice` führt der Quellpfad zu keinem `http(s)://`- oder `hf://`-Download. Die [Windows-Probe](VOICE-ABNAHME.md) beschreibt den Lauf mit leeren Caches und die Grenzen der Netzwerkmessung.
- `--language` ist für den Offline-Betrieb ungeeignet: Die eingebetteten Original-YAMLs enthalten `hf://`-Verweise (`build.rs` Zeilen 29–42, Original-YAMLs). Der Reader muss `--config` mit den lokalen YAMLs verwenden.
- Das HTTP-Feld `voice_url` kann ebenfalls Netzwerkzugriffe auslösen: Erlaubt sind nur `http://`, `https://`, `hf://` oder eingebaute Stimmnamen; ein lokaler Dateipfad wird mit HTTP 400 abgelehnt (`server.rs` Zeilen 189–205). Der Reader muss `voice_url` weglassen und die Standardstimme des Prozesses verwenden.
- Der Reader setzt zusätzlich `HF_HUB_OFFLINE=1` für den gestarteten Sprachprozess.

### 4.4 HTTP-Schnittstelle und WAV-Stream

Endpunkte (`server.rs` Zeilen 61–66):

| Methode/Pfad | Verhalten (aus Quelle) |
|---|---|
| `GET /health` | HTTP 200, JSON `{"status":"healthy"}`; erst nach erfolgreichem Laden von Modell und Standardstimme erreichbar |
| `POST /tts` | Formularfelder `text` (Pflicht), optional `voice_url`, optional `voice_wav` (Multipart); leerer Text → 400, fehlender Text → 422, `voice_url` zusammen mit `voice_wav` → 400 |
| `GET /` | eingebettete HTML-Seite für manuelle Tests; für den Reader nicht nötig |

Ablauf von `POST /tts` (`server.rs` Zeilen 116–276):

- `application/x-www-form-urlencoded` wird als `axum::Form<Vec<(String, String)>>` gelesen; `multipart/form-data` wird ebenfalls unterstützt. Für den Reader ist UTF-8-urlencoded mit dem Feld `text` vorgesehen.
- Die Antwort trägt `Content-Type: audio/wav` und `Content-Disposition: attachment; filename=generated_speech.wav`. Ein `Content-Length` wird nicht gesetzt; die Windows-Probe bestätigte `Transfer-Encoding: chunked`.
- Der WAV-Header wird sofort als 44-Byte-Header geschrieben: PCM, mono, 16 Bit, Abtastrate aus der Modellkonfiguration (für Englisch und Deutsch `24000`). Die Audioausgabe erfolgt in PCM-Chunks, sobald sie dekodiert sind.
- Weil der HTTP-Ausgabestrom nicht seekbar ist, setzt der Header für `RIFF`-Größe und `data`-Größe feste Fantasiewerte: `data` = **2.000.000.000 Bytes** (1.000.000.000 Frames à 2 Bytes), `RIFF` = 36 + 2.000.000.000 Bytes. Am Ende wird der Header **nicht** korrigiert. Ein Client darf diese Längenfelder nicht zum Bestimmen des Stream-Endes verwenden, sondern muss bis zum Stream-Ende lesen und die tatsächlich empfangenen PCM-Bytes auswerten. Quelle: `rust/src/audio.rs` Zeilen 159–251 (Test Zeilen 314–326).
- Bei `finalize()` werden nach dem erzeugten Audio immer **200 ms Stille** angehängt (bei 24 kHz: 4.800 Frames = 9.600 Bytes). Bei satzweisen Anfragen enthält also jede Antwort diesen angehängten Stillblock.
- `FIRST_CHUNK_LENGTH_SECONDS` ist standardmäßig `0.0`; dann wird der erste PCM-Chunk sofort geschrieben. Der Reader sollte diese Variable nicht setzen (`audio.rs` Zeilen 120–126, 217–238).
- Schlägt die Generierung erst nach dem Senden der HTTP-Header fehl, kann kein HTTP-Fehlerstatus mehr gesendet werden; der Server protokolliert den Fehler und der Body-Strom bricht ab. Der Client muss einen vorzeitigen Abbruch/Streamfehler erkennen. Trennt der Client die Verbindung, setzt der Server `stop` und beendet die Generierung (`server.rs` Zeilen 235–299).
- Die Generierung ist pro Serverprozess über ein `Mutex` serialisiert; parallele `/tts`-Anfragen warten aufeinander (`server.rs` Zeilen 27–28, 236–237).

### 4.5 AVX2

- `rust/.cargo/config.toml` setzt für `x86_64` das Rust-Flag `-C target-cpu=x86-64-v3`; der Kommentar nennt AVX2 und FMA als Baseline (Intel Haswell / AMD Zen aufwärts).
- Der Release-Workflow `.github/workflows/rust-release.yml` baut `x86_64-pc-windows-msvc` ausdrücklich mit `-C target-cpu=x86-64-v3 -C target-feature=+crt-static`; `rust/README.md` Zeilen 14–15 sagt dasselbe.
- Es gibt im Quelltext keinen Laufzeit-Fallback auf ältere x86-64-Befehlssätze. Die EXE setzt AVX2 also voraus. `--help` auf dem Testrechner (i7-8700K, AVX2 vorhanden) belegt nur die Startbarkeit dort, nicht die Ausführung auf einem Rechner ohne AVX2.
- Der [Stimmenscan](../src/tts/voices.rs) deaktiviert das Vorlesen, wenn AVX2 fehlt.

## 5. Integrität und Grenzen

Der Reader prüft die SHA-256-Summe der Engine und vergleicht die vier
YAML-Dateien bytegenau mit den eingebetteten Konfigurationen. Bei selbst
installierten Modellen, Tokenizern und Stimmen kann er die Herkunft und
Revision nicht bestätigen. Verwende zusammengehörige Dateien aus der
[getesteten Modellrevision](../packaging/tts/languages/README.md).
Der Sprachdienst ist während des Vorlesens für andere Programme auf
demselben Rechner über `127.0.0.1` erreichbar.

## 6. Quellen

- Release v4.0.1: <https://github.com/kyutai-labs/pocket-tts/releases/tag/v4.0.1>
- Windows-Archiv: <https://github.com/kyutai-labs/pocket-tts/releases/download/v4.0.1/pocket-tts-3.3.0-x86_64-pc-windows-msvc.zip>
- `SHA256SUMS`: <https://github.com/kyutai-labs/pocket-tts/releases/download/v4.0.1/SHA256SUMS>
- Quellstand v4.0.1: <https://github.com/kyutai-labs/pocket-tts/tree/v4.0.1>
- Rust-CLI: <https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/main.rs>
- HTTP-Server: <https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/server.rs>
- Konfiguration/Pfadlogik: <https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/config.rs>
- Downloadlogik/Cache: <https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/download.rs>
- Modell-/Stimmladen: <https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/model.rs>
- Gewichte/Tokenizer: <https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/weights.rs>, <https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/tokenizer.rs>
- WAV/Streaming: <https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/audio.rs>
- Standardstimmen/Texte: <https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/defaults.rs>
- AVX2-Buildflags: <https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/.cargo/config.toml>, <https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/.github/workflows/rust-release.yml>
