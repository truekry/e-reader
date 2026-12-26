# Maschinelle Abnahme · Vorlesen · e-reader 0.5.0

Abgeschlossene Fassung 0.5.0, Datenversion 1. Der Nutzer begrenzte die
Prüfung auf Deutsch und Englisch und wählte den Durchlauf ohne UAC und ohne
zusätzliche Firewallregel. Die Version 0.5.0 wurde am 26.12.2026 zur
Auslieferung freigegeben.

## Windows-Probelauf

Intel Core i7-8700K (12 logische Prozessoren, AVX2). [Engine und Hashes](tts-engine.md),
[Dateinamen und Modellrevision](../packaging/tts/languages/README.md).
Die Messung ergänzt die vorherige Quelltextprüfung. Modellordner und leere
Testprofile lagen außerhalb von Projekt und Auslieferung.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tests/tts-probe.ps1 -EngineDir $env:READER_TTS_ROOT
cargo test --locked --lib windows_speech_ -- --ignored --nocapture --test-threads=1
```

`READER_TTS_ROOT` bezeichnet einen separaten `tts`-Ordner mit EXE, Konfigurationen
und Beispieldateien. Der zweite Befehl spielt hörbare Testsätze ab.

| Stimme | Start bis /health | POST bis PCM | CPU beim POST¹ | Max. Arbeitssatz | Tonlänge |
|---|---:|---:|---:|---:|---:|
| english/alba | 622 ms | 151 ms | 37,0 % | 639,5 MiB | 3,48 s |
| english/anna | 517 ms | 80 ms | 37,5 % | 639,6 MiB | 3,88 s |
| german/juergen | 510 ms | 98 ms | 36,7 % | 640,0 MiB | 4,92 s |

¹ Prozesszeit bezogen auf alle logischen Prozessoren. Ein Durchlauf je Stimme.
PCM bezeichnet die ersten nicht stillen Samples am HTTP-Client. Die Zeit bis
zur hörbaren Ausgabe umfasst zusätzlich die Geräteverzögerung.

Alle drei Antworten: HTTP 200, `audio/wav`, `Transfer-Encoding: chunked`,
44 Byte Header, PCM 24 kHz mono 16 Bit. Der Platzhalter von 2.000.000.000 Byte
im `data`-Feld übersteigt die gelieferten 167.040, 186.240 bzw. 236.160 Byte.
Maßgeblich ist das vollständige Ende der HTTP-Übertragung.

Ein separater Lauf erfasste nach Prozessstart in 54, 63 bzw. 46 Stichproben
über `psutil` ausschließlich Loopback-Sockets auf 127.0.0.1. Die leeren Caches
blieben leer. Kurze externe Verbindungen zwischen den Messungen sind damit
nicht ausgeschlossen. **Der Test mit blockiertem Internet bleibt offen.**

## Wiedergabe

Über den Reader-Code mit WinMM: je zwei Sätze mit den drei Stimmen,
300 ms Pause nach dem ersten Satzbeginn, danach Fortsetzung bis zum
letzten Frame. Die englische Regel `Pegasi → pegasee` war bei `alba`
aus und bei `anna` an; bei `juergen` war sie sprachbedingt inaktiv.
Bei den sechs Satzereignissen meldete WinMM 100, 24, 83, 65, 114 und
53 Frames nach dem jeweiligen Satzanfang. Das entspricht 1,00 bis
4,75 ms. Beim separaten Stoppversuch während der Pause endete der
Worker nach 28,4 ms. Die tatsächliche Verzögerung von Bildschirm
und Lautsprecher sowie die Qualität der Aussprache sind noch zu beurteilen.

Wiederholung mit `***` als Satzgrenze bei alba, festem Zeilenumbruch bei
anna und Absatz bei juergen: 44, 109, 57, 10, 101 und 105 Frames
(0,42–4,54 ms), Stopp nach 26,0 ms. Beide Gerätetests bestanden.
Die drei Rohaufnahmen endeten mit 4801, 4800 bzw. 4800 Nullwerten.
Der Reader entfernt bis zu 4800 abschließende Nullwerte pro Anfrage
und fügt zwischen Segmenten die eingestellte Stille ein (0–5000 ms;
Vorgaben 200/350/600 ms). Sprechtempo und Nachladen beeinflussen den
hörbaren Abstand zusätzlich. Die Zeilenpause gilt für im Lesetext
erhaltene Umbrüche wie EPUB-`<br>`. Beim Import zusammengeführte
Textzeilen und automatischer Bildschirmumbruch erzeugen keine Zeilenpause.

## Prüfergebnisse 0.5.0

- `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`
  und `cargo build --locked --release` erfolgreich.
- `cargo test --locked`: 329 Unit- und 55 Integrationstests bestanden.
  Drei standardmäßig übersprungene Tests: zwei echte Audiofälle (separat
  bestanden) und ein Hilfsprozess für die Serverprüfung.
- Vier Sprachkataloge mit je 212 eindeutigen, identischen Schlüsseln.
  Der Test ohne Stimmen prüft die URL-Ausgabe von egui bei Mausklick
  und bei Tab/Enter. Der Standardbrowser wurde dabei nicht gestartet.
- Finales Paket gebaut mit `cargo build --locked --release` und
  `packaging/package.ps1 -SkipBuild`. 26 ZIP-Einträge geprüft, CRC und
  Binärvergleich bestanden. Die einzige Datei in `tts/languages/` ist
  `README.md`; keine Modelle, Tokenizer oder Stimmen im Paket.
  `dist/e-reader-0.5.0-windows-x64.zip`, 17.869.901 Byte,
  SHA-256 `6dcaf0b8c5841d5ed324073195bc56c07c3616feed11f4efe9e3a276f8da469d`.
  Windows-Ressourcen: `FileVersion` und `ProductVersion` sind `0.5.0`.
  Die bestehende 0.4.1 blieb unverändert (`CED235EE…1B356`).
- `packaging/check-startup.ps1` mit Test-EPUB, leerem Profil und Pfad
  mit Umlaut und Leerzeichen: mit und ohne `portable.flag` bestanden,
  gespeicherte Leseposition in Schema 1 und sauberer Programmabschluss.
- Windows: [Leseschrift](screenshots/voice-fonts.png) auf Arial umgestellt,
  im Buch angezeigt und in Schema 1 gespeichert. Neue Schriften werden nach
  Neustart erkannt. Fehlt die Auswahl, wird Serif verwendet.
- [Darstellung](screenshots/voice-preview-settings.png): Sprache, Farbschema,
  Hervorhebungsfarbe. [Tastenkürzel](screenshots/voice-keys.png) und
  [Vorlesen mit Wörterbuch](screenshots/voice-controls.png) im Windows-Fenster geprüft.
  Installationsstatus über das eingekreiste i geöffnet und geschlossen.
  Eigenen Testsatz eingegeben: Wiedergabe startete `pocket-tts.exe`,
  nach Stopp war kein Kindprozess mehr aktiv. Bei 360 × 480 Pixeln
  blieben alle vier Reiter erreichbar.
- Windows mit der Test-EPUB/TXT: neue Vorlese-Kürzel geprüft. Strg+R
  startete `pocket-tts.exe` und markierte den Satz, Strg+P wechselte zu
  „Fortsetzen“ und wieder zu „Pause“, Strg+S stoppte die Wiedergabe und
  beendete den Sprachprozess. Die Kürzel sind frei belegbar und erscheinen
  unter **Einstellungen → Tastenkürzel**. Bei wiederholtem Tastendruck
  lösen Start/Pause/Stopp nicht erneut aus. Im Kapitel-Editor bleibt
  Strg+S das Speichern.
- Mitführen der Satzmarkierung: Ein neuer Vorlesestart aktiviert das
  Mitführen auch nach vorherigem manuellem Scrollen wieder. Der Test
  `speech_follow_scrolls_earlier_and_centers_the_highlight` prüft, dass ein
  noch sichtbarer Satz im unteren Bereich bereits bei 60 % der Fensterhöhe
  nachgezogen und anschließend nahe 45 % gehalten wird; überhohe Sätze
  zeigen weiterhin ihren Anfang.
- Wörterbuch-Fokus im Windows-Fenster: Im Feld „Sprechweise“ wurde nach
  dem ersten gültigen Zeichen der Validierungshinweis entfernt; die
  Eingabe lief ohne erneuten Klick vollständig weiter und der Fokus
  blieb im Feld. Beide Textfelder einer Regel behalten ihre stabile ID.
- Lautstärke: In [Einstellungen → Vorlesen](screenshots/voice-volume-settings.png)
  liegt der Regler direkt unter „Erneut einlesen“ (links Leise, rechts Laut).
  Im Kapitel erscheint er beim Annähern an die untere rechte Ecke als
  [zentrierte Einblendung](screenshots/voice-volume-chapter.png) (oben Laut,
  unten Leise, 0–100 %). Im Windows-Fenster geprüft: Einblendung beim
  Annähern, Klick auf 17 %, Speicherung in Schema 1 und Ausblenden beim
  Entfernen der Maus. Die Software-Pegelung skaliert die PCM-Ausgabe
  (0 % still, 100 % unverändert); Änderungen wirken auf neu geschriebene
  Audiopuffer, bei laufender Wiedergabe verzögert um den maximal halben
  Sekunden Puffer.
- Lautstärke-Kürzel im finalen Paket: Strg+Pfeil runter (zweimal) und
  Strg+Pfeil hoch (einmal) änderten die Lautstärke von 100 % auf 95 %,
  während `pocket-tts.exe` spielte; der Wert wurde in Schema 1 gespeichert
  und der Regler zeigte ihn an. Strg+S beendete die Wiedergabe und den
  Sprachprozess. „Lauter“ und „Leiser“ sind standardmäßig auf Strg+Pfeil
  hoch/runter gelegt, werden in 5-%-Schritten angewendet und stehen unter
  **Einstellungen → Tastenkürzel** zur freien Belegung bereit.
- Frühere Testkopie mit `english/alba`: automatische Auswahl nach
  Installation und Neustart, [Satzmarkierung](screenshots/voice-preview-reading.png),
  Ende des Sprachprozesses beim Öffnen der Einstellungen.
  Ein separater Vorschau-Durchlauf ohne `portable.flag` mit untersagtem
  Schreibzugriff auf den Programmordner und `tts` spielte ebenfalls ab.
  Nach dem Schließen blieb kein Sprachprozess zurück.

## Freigabe und bekannte offene Prüfpunkte

Der Nutzer hat die Version 0.5.0 am 26.12.2026 zur Auslieferung freigegeben.
Die bestehende 0.4.1 und ihre Bibliothek wurden nicht überschrieben. Folgende
Punkte sind dokumentiert, aber nicht abschließend subjektiv oder automatisiert
geprüft:

1. Englische Aussprache mit derselben Stimme vor und nach Anlegen der
   Regel vergleichen. Deutsch gegenprüfen. Mitten im Kapitel starten,
   manuell scrollen und sichtbare Satzwechsel mit dem Ton vergleichen.
2. Maximiert und im Vollbild mit erhöhter Windows-Skalierung prüfen,
   Farbauswahl und Rückkehr zum Standard in allen drei Themes beurteilen.
   Den Modelllink im eigenen Standardbrowser öffnen.
3. Für den strengen Offline-Nachweis den Probelauf mit leerem Cache und
   gesperrtem Internet wiederholen. Keine Firewalländerungen vorgenommen.
4. Ein echtes Zeitverhalten am Ohr (Lautstärkeabstufung, Aussprache und
   Synchronisation mit dem Bildschirm) sowie die Bedienung mit erhöhter
   Windows-Skalierung.
