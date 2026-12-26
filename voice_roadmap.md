# e-reader 0.5 – Vorlesen mit Pocket TTS und neue Einstellungen

Stand: 26.12.2026 · Ausgangsversion: 0.4.1 · Status: geprüfter Umsetzungsplan, noch keine Implementierung

Diese Roadmap ersetzt `add_voice.md` als Arbeitsgrundlage. **0.5 ist erst fertig, wenn die Sprachausgabe, das Wörterbuch, die neue Einstellungsseite und die Farbwahl gemeinsam abgenommen sind.** Der Reader bleibt ohne installierte Stimmen vollständig zum Lesen nutzbar.

## 1. Was sich gegenüber dem bisherigen Plan ändert

| Bisher | Entscheidung für 0.5 |
|---|---|
| Feste deutsche Stimme, weitere Sprachen später | Alle lokal erkannten, unterstützten Kombinationen aus Sprache und Stimme stehen ab 0.5 zur Auswahl. Deutsch und Englisch sind Pflichtfälle für die Abnahme. |
| Eigene Sprachpakete mit `pack.json`, Downloadskript und Vollpaket | Nutzer kopieren die Originaldateien selbst. Kein Modell, Tokenizer, Stimm-Embedding oder Referenzaudio in irgendeinem Reader-Paket. Kein automatischer Download. |
| Buchtext direkt an die Engine | Zuerst Satz und Position im Original bestimmen, dann das Aussprachewörterbuch auf eine Kopie anwenden. |
| Satzmarkierung in fester Akzentfarbe | Die Wiedergabeposition steuert die Markierung. Die bisher grün-türkise Hervorhebungsfarbe ist frei wählbar. |
| Keine neuen Einstellungen | Horizontale Navigation über die Fensterbreite, Stimmenwahl, Wörterbuch und Farbauswahl. Bestehende Lesestände bleiben erhalten. |
| Fester Zeitansatz mit fünf parallel arbeitenden Personen | Reihenfolge nach technischen Abhängigkeiten. Aufwand für Audio und Offline-Betrieb nach dem ersten Windows-Test neu bewerten. |

Beibehalten werden die lokale CPU-Ausgabe über den separaten Rust-Prozess `pocket-tts.exe`, Start an der sichtbaren Lesestelle, Pause, Fortsetzen und Stopp. Am Kapitelende endet die Sitzung. Automatischer Kapitelwechsel, Wortmarkierung, Stimmklonen, Tempoänderung und Audioexport gehören nicht zu 0.5.

## 2. Ergebnis der technischen Prüfung

- **Engine:** Der [Release v4.0.1](https://github.com/kyutai-labs/pocket-tts/releases/tag/v4.0.1) listet für Windows `pocket-tts-3.3.0-x86_64-pc-windows-msvc.zip`. Die abweichende Versionsnummer im Dateinamen ist korrekt. Für genau dieses Archiv AVX2 voraussetzen. Die [aktuelle README](https://github.com/kyutai-labs/pocket-tts#standalone-binaries-without-python) beschreibt auch `-v2`-Archive; im geprüften Release ist kein solches Windows-Archiv gelistet.
- **Lokaler Betrieb:** [CLI](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/main.rs) und [Server](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/server.rs) unterstützen `serve`, `--config`, `--default-voice`, `GET /health` und `POST /tts` mit Formularfeld `text`. Eine lokale Stimmdatei beim Start als `--default-voice` übergeben. Das HTTP-Feld `voice_url` akzeptiert keine beliebigen lokalen Dateipfade.
- **Modell und Stimme:** Im [öffentlichen Verzeichnis ohne Voice-Cloning](https://huggingface.co/kyutai/pocket-tts-without-voice-cloning/tree/main/languages) liegen etwa `alba.safetensors` und `juergen.safetensors` jeweils unter `english/embeddings/` **und** `german/embeddings/`. Der Name allein verrät die Modellsprache nicht. Die [Kyutai-Zuordnung](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/defaults.rs) unterscheidet zudem Ausgangsaufnahme und vorbereiteten Stimmzustand. Die alte Lizenzfrage zur Weitergabe einer festen Stimme entfällt, da keine Stimme verteilt wird.
- **Offline-Risiko:** Die [deutsche Originalkonfiguration](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/pocket_tts/config/german.yaml) enthält `hf://`-Verweise. Unveränderte YAML-Dateien oder ein bereits gefüllter Cache können einen erfolgreichen Offline-Test vortäuschen. Lokale Pfade und einen Test mit leerem Cache verbindlich machen.
- **Reader:** `src/ui/settings.rs` begrenzt die Seite auf 1080 Punkte und schaltet ab 700 Punkten auf eine 228 Punkte breite Seitenleiste. Die horizontale Kategorienwahl existiert bereits in `narrow_controls`. `src/platform/palette.rs` definiert Akzent, Vordergrund und Auswahl pro Theme. `ReaderView` besitzt `visible_anchor()` und Zeichenbereiche für das Layout.
- **Datenbestand:** `src/settings/mod.rs` verwirft bei abweichender `SETTINGS_VERSION` den bisherigen Zustand beim Laden. Deshalb bleibt die Datenversion **1**, unabhängig von der Programmversion.

Geprüft wurden Quelltext, Release-Liste und Modellverzeichnis. Ob die konkrete Windows-EXE die lokalen Gewichte mit der angepassten Konfiguration vollständig offline lädt, wie schnell sie spricht und wie genau die Markierung folgt, muss Schritt 1 praktisch belegen.

## 3. Modelle manuell installieren und automatisch erkennen

### Ordner neben `e-reader.exe`

```text
tts/
  pocket-tts.exe                         mitgelieferte Engine
  LICENSE-pocket-tts.txt                 Lizenz der Engine
  config/                                geprüfte lokale Konfigurationen
    english.yaml
    german.yaml
  languages/                             bei Auslieferung leer bzw. nur Anleitung
    english/                             ab hier Beispiel für Nutzerdateien
      model.safetensors
      tokenizer.json
      embeddings/
        alba.safetensors
        anna.safetensors
    german/
      model.safetensors
      tokenizer.json
      embeddings/
        juergen.safetensors
```

1. In **Einstellungen → Vorlesen** neben Zielpfad und Kopieranleitung den Link [Verfügbare Sprachen und Stimmen bei Pocket TTS](https://huggingface.co/kyutai/pocket-tts-without-voice-cloning/tree/main/languages) anzeigen, auch ohne installierte Modelle. Hinweis: „Sprache auswählen und für die Stimmen den Unterordner `embeddings` öffnen.“ Erst ein Klick öffnet die offizielle Übersicht im Standardbrowser. Bei fehlendem lokalem Ordner erklären, wie er anzulegen ist.
2. Der Nutzer lädt aus dem verlinkten Kyutai-Verzeichnis für eine Modellvariante einmal Modell und Tokenizer sowie mindestens eine passende Stimme aus deren `embeddings/` herunter. Ordnernamen beibehalten. Weitere Stimmen desselben Modells benötigen nur die zusätzliche Stimmdatei. Die Dokumentation nennt pro getesteter Variante kompatible Revisionen und Dateinamen.
3. Beim Programmstart `tts/languages/` relativ zur EXE im Hintergrund einlesen. Nur Verzeichnisse mit passender, vom Reader bereitgestellter Konfiguration berücksichtigen. Keine Gewichte in den RAM laden, keinen Server starten. **Erneut einlesen** aktualisiert die Liste nach dem Kopieren auch ohne Neustart.
4. Pro Variante Modell und passenden Tokenizer prüfen, pro Stimme Dateityp, Lesbarkeit, plausible Größe und begrenzten Safetensors-Header prüfen. Leere Dateien, Git-LFS-Zeiger, unvollständige Downloads und Pfade außerhalb des Stammordners ablehnen. Keine fremden Programme oder YAML-Dateien aus Nutzerordnern ausführen bzw. laden. Vollständige Kompatibilität erst beim Laden feststellen.
5. Aus Modellordner und Dateistamm eine stabile ID bilden, etwa `english/alba`. Im Dropdown **Sprache · Stimme** alphabetisch anzeigen: `Deutsch · juergen`, `Englisch · alba`, `Englisch · anna`. Bei mehreren Modellvarianten zusätzlich die Variante zeigen. Die Sprache der Oberfläche bleibt unabhängig.
6. Zuletzt gewählte ID wiederherstellen. Bei Erststart mit genau einem Treffer diesen vorauswählen, sonst Auswahl anbieten. Fehlt eine früher gewählte Stimme, keinen stillen Wechsel vornehmen. Ungültige Ordner mit konkretem Grund separat aufführen; gültige Stimmen bleiben benutzbar. Ohne Auswahl ist „Vorlesen“ mit erklärendem Hinweis deaktiviert.

**Unterstützungsgrenze:** Jede freigegebene Modellvariante erhält eine geprüfte Konfiguration und Sprachzuordnung. Zuerst `english` und `german` prüfen, anschließend die weiteren offiziellen Standardvarianten mit demselben Verfahren aufnehmen. Die Liste ergibt sich aus den lokal vorhandenen Dateien und den freigegebenen Konfigurationen. Lose `.safetensors` ohne Modellzuordnung, WAV/MP3 und unbekannte Varianten nicht erraten. Bei falsch einsortierten, technisch kompatiblen Dateien lässt sich die tatsächliche Herkunft nicht sicher erkennen.

## 4. Einstellungen und Highlight-Farbe

### Gemeinsame horizontale Menüleiste

```text
← Zurück   Erscheinungsbild | Typografie | Tastenkürzel | Vorlesen | Wörterbuch    Zurücksetzen
─────────────────────────────────────────────────────────────────────────────────────────────
            Inhalt des aktiven Bereichs über die verfügbare Breite
```

- In `src/ui/header.rs` und `src/ui/settings.rs` dieselbe horizontale Kopfzeilenstruktur mit `Panel::top`, Abständen, Fokus und Schaltflächen verwenden. Die vorhandene `SettingsTab`-Auswahl aus `narrow_controls` auf alle Breiten erweitern. Keine doppelte Kopfzeile. `PAGE_MAX_WIDTH`, Zentrierung und breite Seitennavigation entfernen.
- Unter der festen Leiste nutzt der Inhalt die verfügbare Breite und Höhe mit normalen Außenabständen. Im Vollbild z. B. Theme und Farbvorschau nebeneinander, bei „Vorlesen“ links die Auswahl und rechts Installationsstatus, beim Wörterbuch eine breite Liste mit Bearbeitung daneben. Bei wenig Platz Bereiche stapeln und Reiter umbrechen. Nur der Inhalt scrollt vertikal.
- Zurück, Zurücksetzen, Scrollposition pro Reiter, Tastenkürzel-Erfassung und Rückkehr ins zuvor geöffnete Buch oder Regal erhalten. Tastaturfokus sichtbar halten; bei Texteingabe keine Lesekürzel auslösen. Alle neuen Texte und zugänglichen Namen in `assets/i18n/{de,en,fr,es}.json` ergänzen.

### Erscheinungsbild → Highlight-Farbe

Eine gemeinsame Farbe für **bestehende UI-Akzente und Auswahlflächen sowie den vorgelesenen Satz** vorsehen. So lässt sich das bisherige Grün auch ohne TTS ändern. Farbwähler, direkte Hex-Eingabe, Live-Vorschau mit Beispielsatz und „Theme-Standard“ anbieten.

- Ohne eigene Wahl bleiben die bisherigen Werte für Hell, Dunkel und OLED exakt erhalten. Sonst RGB speichern und in `Palette` die passende Vordergrundfarbe sowie abgetönte Auswahl- und Satzflächen ableiten. Fehler- und Warnfarben bleiben eigenständig.
- Bei sehr hellen, dunklen oder hintergrundgleichen Farben die Deckkraft bzw. Helligkeit für die Darstellung anpassen. Textkontrast mindestens 4,5:1, erkennbare Fokusmarkierung und bei Bedarf eine zusätzliche Kontur am Satz. Gewählten RGB-Wert beim Themewechsel erhalten.
- Palette bei Start, Farb- und Themewechsel in `src/app.rs` konsistent anwenden, einschließlich egui-Widgetfarben und Regal. Änderungen sofort anzeigen, ohne die Leseposition zu verschieben.

## 5. Phonetisches Wörterbuch

Vorbild: [RealTTS-Portable – `pronunciation.py`](https://github.com/truekry/RealTTS-Portable/blob/main/app/core/pronunciation.py). Das Wörterbuch arbeitet mit einer vom Nutzer eingegebenen **Sprechweise in normaler Schreibschrift**. Es setzt keine IPA- oder SSML-Unterstützung der Engine voraus.

**Bei einer Neuinstallation ist das Wörterbuch leer.** Nur vom Nutzer angelegte Regeln werden angewendet. `Pegasi → pegasee` dient ausschließlich als Beispiel für die Dokumentation und die Tests.

| Sprache | Wort oder Phrase | Sprechweise | Groß-/Kleinschreibung beachten |
|---|---|---|---|
| Englisch | Pegasi | pegasee | Nein |

**Einstellungen → Wörterbuch:** Einträge hinzufügen, bearbeiten, löschen und anhand eines Testsatzes als Text vorprüfen, auch ohne installierte Stimme. Sprache pro Eintrag oder „Alle Sprachen“ wählen.

```text
Im Buch und in der Markierung: Two Pegasi fly. Pegasus stays.
An die englische Stimme:       Two pegasee fly. Pegasus stays.
An die deutsche Stimme:        Two Pegasi fly. Pegasus stays.
```

**Regeln für die Umsetzung:**

1. Pro Sitzung die für die gewählte Modellsprache geltenden Regeln einmal vorbereiten. Leere Felder und widersprüchliche Dubletten im selben Sprachbereich mit Hinweis ablehnen. Wie im Vorbild maximal 200 Zeichen für den Suchtext und 500 für die Sprechweise.
2. Von links nach rechts ganze Wörter oder wörtliche Phrasen an Unicode-Wortgrenzen erkennen. Keine regulären Ausdrücke aus Nutzereingaben. Am selben Anfang gewinnt der längste Treffer, bei Gleichstand die sprachspezifische Regel. Groß-/Kleinschreibung standardmäßig ignorieren. Satzzeichen außerhalb des Treffers erhalten.
3. Jede Fundstelle genau einmal ersetzen. Ersetzungen nie erneut durchsuchen. `Pegasi` trifft weder `Pegasus` noch `SuperPegasi`. Phrasen gelten innerhalb eines Originalsatzes. Abkürzungen mit Punkten bei der Satzzerlegung berücksichtigen.
4. Die Vorschau und die tatsächliche Synthese verwenden dieselbe Funktion. Die Schreibweise beeinflusst die Aussprache je nach Stimme unterschiedlich; `pegasee` zusätzlich mit einer englischen Stimme anhören.
5. Das Wörterbuch separat als `pronunciation.json` im bestehenden Datenverzeichnis sicher speichern. Bei Lesefehlern Originaldatei schützen und Fehler anzeigen. Zurücksetzen der Anzeigeeinstellungen oder Entfernen einer Stimme löscht keine Einträge. Ein Austausch mit RealTTS per JSON-Import/Export ist für 0.5 nicht erforderlich.

## 6. Vom sichtbaren Satz zur hörbaren Ausgabe

```text
ReaderView → Originalsatz + Satz-ID + Zeichenbereich
           → Wörterbuch → Sprechtext → Pocket TTS → PCM mit Satz-ID
           → Audio-Wiedergabeposition → Satz-ID → Markierung im Original
```

### Text und Position

- `ReaderView::visible_anchor()` liefert Block und Zeichenposition. Mit dem vollständigen Satz beginnen, der den Anker enthält; bei Bild oder Leerraum den nächsten lesbaren Satz wählen. Überschriften, Absätze, Listen und Zitate einbeziehen. Ohne folgenden Text einen Hinweis geben.
- Originalbereiche als `(block, start, end)` mit exklusivem Ende in Unicode-Skalarwerten von `Block.plain_text` festhalten. Keine UTF-8-Bytepositionen oder Längen aus der Aussprachekopie verwenden. Satzenden mit Anführungszeichen, Abkürzungen, Dezimalzahlen und Auslassungspunkten testen.
- Erst nach der Zuordnung die Aussprachekopie erzeugen. Muss ein langer Sprechtext aufgeteilt werden, an geeigneten Wortgrenzen trennen und dieselbe Satz-ID für alle Teile behalten. Buch, Suche, Kopieren, Editor und Export verwenden unverändert das Original.

### Wiedergabe und Synchronisation

1. In der Lese-Kopfzeile Start/Pause/Fortsetzen und Stopp vorsehen. Während der Vorbereitung „Stimme wird geladen“ anzeigen und Stopp zulassen. Buchtext, Auswahl und Wörterbuchstand für die Sitzung festhalten. Keine Datei-, Netzwerk- oder Audioarbeit im UI-Thread.
2. Nur die mitgelieferte EXE über einen absoluten Pfad und getrennte Argumente starten: `serve --host 127.0.0.1 --port <Port> --config <lokale YAML> --default-voice <absolute Stimmdatei>`. Arbeitsverzeichnis und lokale Modell-/Tokenizerpfade im ersten Test verifizieren. Ausschließlich lokale Ressourcen, keine Remote-Fallbacks. Keine Buchtexte protokollieren.
3. Einen Prozess pro Sitzung verwenden. Vor Übertragung von Text prüfen, dass der eigene Prozess den lokalen Port bedient und `/health` bereit ist. Bei Portkonflikt einmal neu starten, bei Startzeitüberschreitung (zunächst 30 s) sauber abbrechen. Keine Proxys oder HTTP-Weiterleitungen. `HF_HUB_OFFLINE=1` allein ist kein Offline-Nachweis.
4. Satzweise `POST /tts`, UTF-8-formularcodiert. HTTP-Streaming, Status, Zeitlimits und WAV-Format prüfen; erwartetes PCM: 24 kHz, mono, 16 Bit. In Schritt 1 den tatsächlichen Stream einschließlich unbekannter WAV-Längen aufzeichnen und den Client danach festlegen. Begrenzter Audiopuffer von zunächst 2–4 Sekunden; bei langsamer CPU Ladezustand anzeigen.
5. WinMM über `windows-sys` verwenden. Den Start jedes Satzes als PCM-Frameposition vormerken. Erst wenn die **Wiedergabeposition** diese Grenze erreicht, `SegmentStarted` an die UI senden. Dafür `waveOutGetPosition` samt tatsächlich gelieferter Zeiteinheit auswerten. Vorberechnete Folgesätze dürfen die Anzeige nicht vorziehen. Ziel: höchstens etwa 100 ms Abweichung auf dem Testgerät, praktisch messen.
6. `ReaderView` zeichnet pro betroffener Layoutzeile eine Fläche hinter den Glyphen. Nur den Originalbereich des aktuellen Satzes markieren, auch über Formatwechsel und Zeilenumbrüche hinweg. Rechtecke nach Reflow aus den aktuellen Zeilen ableiten. Die Markierung selbst verändert weder Layout noch Scrollposition.
7. Wenn nötig den Satz mit minimaler Bewegung ins Bild scrollen; bei überhohen Sätzen den Anfang zeigen. Leseposition wie beim normalen Scrollen sichern. Manuelles Scrollen beendet das Mitführen bis zum nächsten Start, während die Satzmarkierung weiterläuft.

| Ereignis | Erwartetes Verhalten |
|---|---|
| Pause / Fortsetzen | `waveOutPause` / `waveOutRestart`; Satz bleibt markiert, Puffer bleibt begrenzt. |
| Letzter Satz generiert | Erst nach Ausgabe des letzten Audioframes Sitzung beenden und Markierung löschen. |
| Stopp, Buch-/Kapitelwechsel, Regal, Editor, Einstellungen, App-Ende | Sitzung ungültig machen, Audio mit `waveOutReset` leeren, Markierung entfernen, HTTP und wartende Threads abbrechen, Prozess beenden. Neue Einstellungen gelten ab dem nächsten Start. |
| Defektes Modell, Serverfehler, fehlendes Audiogerät | Verständliche Meldung, vollständiges Aufräumen, erneuten Start ermöglichen. Reader bleibt bedienbar. |
| Verspätetes Ereignis | Über Sitzungs-ID in `WorkerResult::Speech` verwerfen. Kein alter Satz darf im neuen Kapitel erscheinen. |

Den Prozess über ein Windows-Job-Object mit `KILL_ON_JOB_CLOSE` absichern. Auch bei voller Audioqueue, Pause oder blockierter HTTP-Anfrage muss Stopp funktionieren. Kein blockierendes Warten auf Worker im UI-Thread.

## 7. Umsetzungsreihenfolge

| Schritt | Betroffene Stellen | Ergebnis und Freigabekriterium |
|---|---|---|
| 1. Windows-Probelauf | Release-EXE, lokale Konfigurationen, manuell bereitgestellte Testdateien außerhalb des Pakets | Mit leerem Cache und gesperrtem Internet Englisch und Deutsch sowie zwei Stimmen eines Modells hören. Lokale Pfadauflösung, Startparameter, HTTP/WAV, CPU, RAM und Zeit bis zum ersten Ton dokumentieren. Bei Downloadversuchen zuerst Konfiguration oder Engine-Auswahl korrigieren. |
| 2. Einstellungen und Speicherung | `src/ui/{header,settings,mod,tests}.rs`, `src/model.rs`, `src/platform/palette.rs`, `src/settings/mod.rs`, `src/app.rs` | Horizontale Leiste, responsive Inhalte und Farbwahl funktionieren. Optionale Farb- und Stimmen-ID-Felder mit `#[serde(default)]`. Bestehende Daten aus 0.4.1 laden und erneut speichern. |
| 3. Stimmen und Wörterbuch | `src/tts/` für Erkennung und Aussprache, `src/lib.rs`, Einstellungen, `assets/i18n/` | Startscan, Dropdown, Fehlermeldungen, persistente Regeln und Vorschau funktionieren auch ohne laufende Engine. |
| 4. Text und Markierung | `src/reader/view.rs`, Satzzerlegung in `src/tts/` | Mit simulierten Wiedergabeereignissen stimmen Anker, Originalbereiche, Reflow und Mitführen auch bei längeren Ersetzungen. |
| 5. Audio und Integration | `src/tts/` für Prozess, Transport, Player und Sitzung; `src/app.rs`, `src/app/`, `src/ui/header.rs`, `Cargo.toml`, `Cargo.lock` | `ReaderApp` verbindet Aktionen und Worker-Ereignisse. Reale Ausgabe, Pause, Stopp, Bereinigung und Synchronisation bestehen die Abnahme. Benötigte Windows-Features für Audio und Job-Objects ergänzen. |
| 6. Paket und Dokumentation | `packaging/package.ps1`, `packaging/README-portable.md`, `docs/`, Lizenzübersicht, Pakettests | Nur geprüfte Engine, Lizenz, lokale Konfigurationen und Anleitung ergänzen. Engine-Version und SHA-256 festhalten. Paket über explizite Dateiliste bauen, niemals lokale `tts/`-Bestände rekursiv übernehmen. |
| 7. Version freigeben | `Cargo.toml`, `Cargo.lock`, Versionsanzeige, Windows-Ressourcen, Paket und Release-Hinweise | Erst nach erfolgreicher Abnahme Programmversion **0.5** setzen, für Cargo **`0.5.0`**. Finales ZIP neu bauen und prüfen. `SETTINGS_VERSION = 1` bleibt bestehen. |

## 8. Abnahmecheckliste für 0.5

### Automatisiert, ohne Modellgewichte

- [ ] Alte Einstellungen mit Leseständen öffnen, ändern, speichern und erneut laden. Fehlende neue Felder ergeben die bisherigen Standardfarben und keine gespeicherte Stimme.
- [ ] Testordner: leer, unvollständig, doppelte Stimmnamen in zwei Sprachen, mehrere Stimmen pro Modell, entfernte Auswahl, unbekannte Variante, defekte Dateien, Leerzeichen und Umlaute im Pfad.
- [ ] Wörterbuch: Bei Neuinstallation bleibt `Pegasi` unverändert. Erst nach Anlegen der englischen Beispielregel wird daraus `pegasee`, nach dem Löschen wieder `Pegasi`. Groß-/Kleinschreibung, Wortgrenzen, Satzzeichen, Phrasen, Sprachvorrang sowie konkurrierende und leere Einträge prüfen. Kettenersetzungen ausschließen. Nach Neustart identisches Ergebnis.
- [ ] Zwei aufeinanderfolgende Sätze mit Ersetzung unterschiedlicher Länge: Beim zweiten Satz treffen Start und Ende weiterhin exakt den Buchtext. Mehrzeilige Markierung, Unicode, Bilder, Listen, Schrift- und Breitenwechsel abdecken.
- [ ] Simulierte Audio-Uhr: drei Sätze vorgeladen, nur der erste markiert. Pause, Unterbrechung, letzter Frame, Stopp bei vollem Puffer und verspätete Ereignisse prüfen. Testserver für ungültige WAV-Daten, Streamabbruch und Zeitüberschreitung.
- [ ] Menüleiste, Tastaturbedienung, Farbkontrast und vollständige Übersetzungen in Deutsch, Englisch, Französisch und Spanisch prüfen.
- [ ] `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` und `cargo build --locked --release` erfolgreich.

### Unter Windows mit dem fertigen Paket

- [ ] Frisches ZIP enthält **keine Modelle oder Stimmen**, auch wenn auf dem Build-Rechner welche installiert sind. Ohne Nutzerdateien funktionieren Reader, Farbwahl und Wörterbuch; die Installationshilfe ist erreichbar.
- [ ] Ohne installierte Stimmen ist der Link unter „Vorlesen“ per Maus und Tastatur erreichbar. Erst nach Aktivierung öffnet sich die offizielle Sprachübersicht im Standardbrowser. Von dort sind die Stimmdateien unter `embeddings/` erreichbar.
- [ ] Dateien manuell kopieren, neu starten, Sprache und Stimme im Dropdown wählen. Dieselbe Auswahl nach erneutem Start wiederfinden. Ohne AVX2 oder ohne Engine bleibt nur die Vorlesefunktion gesperrt.
- [ ] Englischen Beispielsatz mit und ohne Wörterbucheintrag anhören. Sichtbar bleibt „Pegasi“. Zu Deutsch wechseln und prüfen, dass die englische Regel nicht angewendet wird.
- [ ] Mitten im Kapitel starten, mehrere Sätze hören, pausieren, fortsetzen, manuell scrollen und bis zum Ende hören. Satzwechsel mit Audio vergleichen und Abweichung protokollieren. Nach Stopp, Wechsel oder Schließen bleiben weder Markierung noch Ton oder Hintergrundprozess zurück.
- [ ] Schmales Fenster, maximiertes Fenster und Vollbild mit erhöhter Windows-Skalierung prüfen. Keine zentrierte 1080-Punkte-Spalte, abgeschnittenen Reiter oder verdeckten Aktionen. Eigene Farbe, Themewechsel und Standardfarbe in Hell, Dunkel und OLED prüfen.
- [ ] Mit leerem Cache Netzwerkaktivität kontrollieren: nur eigener Loopback-Verkehr. Mit bereits kopierten Modellen auch aus schreibgeschütztem Programmordner testen. Dokumentation nennt Modellquellen, Nutzungsbedingungen, Installationsbeispiel, Systemanforderungen, Fehlerhilfe und Grenzen.
- [ ] Abschließend Versionsanzeige, Paketname, Lizenztexte und ZIP-Prüfsumme der Version **0.5.0** kontrollieren.
