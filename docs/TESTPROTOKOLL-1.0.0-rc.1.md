# Prüfprotokoll · e-reader 1.0.0-rc.1 · 27.12.2026

Vorabversion für Windows x64. Die stabile Freigabe steht aus.

## Umgebung

Windows 10 Home 22H2, Build 19045, Intel Core i7-8700K, Rust 1.99.1
(`x86_64-pc-windows-msvc`). Beide angeschlossenen Monitore melden 96 DPI.
Die Tests verwendeten getrennte Profile. Im ZIP liegen weder Testprofile
noch Sprachmodelle.

## Automatische Prüfungen und Paket

- `cargo fmt --all -- --check` und `cargo clippy --locked --all-targets -- -D warnings` bestanden.
- `cargo test --locked`: **612 bestanden, 0 fehlgeschlagen, 4 ignoriert**.
  Die vier Ausnahmen sind ein Hilfsprozess, zwei geräteabhängige Audiotests
  und der separat ausgeführte Leistungstest. Ein älterer EPUB-Test las
  bei den Vorprüfungen ein lokal vorhandenes Buch. Der abschließende Lauf
  erzeugte das Testbuch mit Cover und sieben Inhaltsverzeichniseinträgen
  im Speicher. Damit läuft diese Prüfung auch auf einem frischen Checkout.
- `packaging/package.ps1`: Der Schutz vor dem Überschreiben eines genutzten
  Paketordners griff beim Neubau. Das ZIP entstand anschließend in einem
  separaten Verzeichnis mit dem aktuellen Release-Build und den Dateien aus
  dem Git-Index (`-SkipBuild`).
  `e-reader-1.0.0-rc.1-windows-x64.zip`, 18.752.868 Bytes, 26 Dateien.
  CRC, Dateiliste, alle Inhalte im Vergleich
  zum Paketordner und Windows-Datei- und Produktversion `1.0.0-rc.1` geprüft.
  SHA-256: `a53a0b16e9550dd5a397b986b65c99e3cc349398ee0ec3a6b76e5517f47f8394`.
- Beim ersten Vorlesetest aus dem separaten Verzeichnis erkannte die App
  die Stimme nicht. Git hatte die beiden YAML-Dateien mit CRLF ausgegeben,
  die EXE enthielt LF. `.gitattributes` legt für `packaging/tts/config/*.yaml`
  nun LF fest. Auch mit `core.autocrlf=true` stimmten beide Konfigurationen
  im ZIP bytegenau mit der EXE überein. Die Wiederholung mit `english/alba`
  bestand. Die strikte Prüfung durch den Reader blieb unverändert.

## Abnahmeszenarien

| Bereich | Geprüft |
|---|---|
| Update | In der RC-Vorprüfung wurden Profile aus 0.5.0, 0.6.0, 0.7.0, 0.8.0, 0.9.0 und 0.10.0 aus den jeweiligen Git-Ständen übernommen. Originalexporte, Kapitelbearbeitung, Metadaten, Lesestellen, Einstellungen, Lesezeichen, Buchstimmen, Leseprofile und Ausspracheregeln blieben erhalten, soweit in der Ausgangsversion vorhanden. Die spätere Option `auto_chapter` ist bei fehlendem Feld aktiv. Der Speichertest prüft auch den ausgeschalteten Zustand. |
| Suche und Lesezeichen | Kapitelübergreifende Treffer, Umlaute, leere Suche, schnelle Eingaben, Buchwechsel, Tastaturzugriff, Umbenennen, Löschen, Neustart, Fokus nach dem Schließen. |
| Text und Tastatur | Mausauswahl, Wort, Absatz, Kopieren ohne Bildschirmumbrüche, Strg+A, Teilauswahl per Umschalt- und Pfeiltasten, Kontextmenü, Links, Fußnoten, Zoom, Dialoge und Fokuswechsel. 120-Zeichen-Grenze der Stimmprobe. |
| Vorlesen | Satznavigation, Auswahl, Hörposition, zwei Kapitelwechsel, leere Kapitel, Minuten- und Kapitelende-Timer, Abbrechen, Pause und bewusstes Fortsetzen, Auswahl- und Buchende. Technische Vorprüfung mit Pocket TTS `english/alba`, WinMM und App-Lautstärke 0: keine isolierten Satzzeichenanfragen bei `" ...`, Absatz- und Satzpausen von rund 600 bzw. 200 ms. |
| Lesemodi | Auto-Scroll an der Kapitelgrenze mit und ohne automatischen Wechsel, Geschwindigkeit und Lautstärke, manuelle Navigation, Verlauf, Fortschritt, Buchprofile und Schriftwechsel. Ein Positionsverlust nach mehreren Layoutwechseln ließ sich reproduzieren. Der Regressionstest prüft denselben Suchtreffer in Block 6, Zeichen 137 über Scroll-, Einzel- und Doppelseite, Fenster- und Schriftwechsel hinweg und anschließend einen bewussten Seitenwechsel. |
| Bibliothek | Titelsuche und Autorensuche, kombinierte Filter, Reihenfolge von Bänden, Status, Statistik. SQLite-Sicherung mit zwei Testbüchern in ein frisches Profil eingespielt und vollständigen Zustand einschließlich Originalen, Bearbeitungen, Profilen, Statistik und Wörterbuch verglichen. Fehlerfälle: defekte Archive, SQLite-Begleitdateien, Rücknahme und gesperrtes Profil. |
| Oberfläche | egui/AccessKit in DE, EN, FR und ES: Regal bis 360 × 420, Skalierungsstufen 100–200 % simuliert. Bei 1600 × 900: gemeinsame Such- und Filterzeile, mittiges Zurücksetzen, zwei Spalten für Darstellung, Typografie und Ausspracheeinträge. |

Bei der Kontrolle der Einstellungen fiel ein Versatz von 11 Pixeln in der
Typografie auf. Bei den Tastenkürzeln verschob ein Zeilenumbruch im
Französischen die folgenden Boxen um 29 Pixel. Die Tests vergleichen jetzt
in allen vier Sprachen die Ober- und Unterkanten benachbarter Boxen, die
Abstände und die Positionen der Regler bei 1600 × 900 sowie die Zeilen der
Tastenkürzel bei 820 Pixel Breite. Bei 1600 × 900 müssen beide Schaltflächen
der letzten Zeile auch ohne Scrollen vollständig sichtbar sein.

## Zusammenhängende Probe ohne Sprachmodelle

Für den RC wurden `epub2_nested.epub` und `epub3_two_ids.epub` in ein
leeres portables Profil importiert. Im ersten Buch wurde ein Kapitel
bearbeitet, ein Treffer im zweiten Kapitel angesprungen und ein Lesezeichen
gesetzt. Nach dem Rücksprung über den Verlauf verlor der Lesetext beim
Laden den Tastaturfokus. Nach der Korrektur funktionierten Strg+A und
Kopieren des geänderten Textes direkt nach dem Sprung. Der Test
`document_selection_works_after_a_slow_chapter_change` deckt diesen Fall ab.

Anschließend: vorwärts springen, Doppelseite und 28 pt einstellen,
automatischen Kapitelwechsel ausschalten, Favorit und Sammlung setzen.
Das zweite Buch behielt 20 pt und übernahm den globalen Kapitel-Schalter.
Nach Neustart und Wiederherstellung in ein frisches Profil stimmten
gespeicherte Daten, Wörterbuch, Kapitel, Bearbeitung und Originalexport.
Die Probe lief in egui; die Ausgabe zum Kopieren wurde vor Übergabe an
die Windows-Zwischenablage geprüft.

## Windows-Prüfung des fertigen Pakets bei 100 %

Alle folgenden Prüfungen bestanden mit getrennten Testprofilen und dem
Programm aus dem Paket. Die Automatisierung verwendete Windows UI Automation
(UIA) und gezielt an die Testfenster gesendete Nachrichten.

| Prüfung | Ergebnis |
|---|---|
| `packaging/check-startup.ps1` mit `epub2_nested.epub` | Pfad mit Leerzeichen und Umlaut. Ohne/mit `portable.flag` erschien das Fenster nach 430/358 ms. Arbeitssatz nach vier Sekunden: 146,0/146,1 MiB. Beide Prozesse beendeten sich mit Code 0 und speicherten die Lesestelle am richtigen Ort. |
| `tests/windows_acceptance.py` | DE, EN, FR, ES: Lesezeichen setzen, Namensfeld schließen, Suche öffnen, vier Treffer, Ergebnisliste und unveränderte Position der Kapitelüberschrift prüfen. Nach dem Schließen ist das Dokument wieder zugänglich, nach Neustart bleibt das Lesezeichen erhalten. Das Testprofil belegt Suche und Lesezeichen mit F und B. |
| `tests/fullscreen.py` | F11 aus normalem und maximiertem Fenster, Vollbild 2560 × 1440, Rückkehr mit Esc bzw. F11. Fenstergröße und Maximierungszustand blieben erhalten. |
| Zusätzliche UIA-Probe in allen vier Sprachen | 1600 × 900: Kapitelknopf für Auto-Scroll, mittiges Zurücksetzen, bündige Überschriften in Darstellung und Typografie, Regler auf gleicher Höhe, letzte Tastenkürzel-Zeile vollständig sichtbar, zwei nebeneinanderliegende Ausspracheregeln und die gemeinsame Such- und Filterzeile. 400 × 620: Zurücksetzen und Auto-Scroll erreichbar. Ausgeschalteter Kapitelwechsel nach Beenden gespeichert. |
| Native Sicherungsdialoge (DE) | Ordner mit Leerzeichen gewählt, ZIP mit SQLite-Datei, Zustand und Aussprachewörterbuch geprüft. Bei „Nein“ blieb das Profil bestehen, bei „Ja“ blieben das Vorprofil sowie die wiederhergestellten Positionen und Regeln erhalten. |

## Leistung

- Paket mit synthetischem EPUB (rund eine Million Wörter in 100 Kapiteln):
  vom Start bis zur erkannten Lesefläche 1,60 s bei 144,85 MiB Arbeitssatz.
  Vom Vorlesebefehl bis zur erkannten Pause-Schaltfläche 2,36 s, jeweils
  einschließlich UIA-Aufwand. Arbeitssatz zu diesem Zeitpunkt: Reader
  155,86 MiB, separater Pocket-TTS-Prozess 555,59 MiB. Geprüft mit
  `english/alba` und App-Lautstärke 0: Auto-Scroll mit Temporegler,
  Wechsel zum Lautstärkeregler beim Vorlesen, Pause, Fortsetzen, Stopp,
  Beenden des Sprachprozesses und gespeicherte Hörposition.
- `cargo test --locked --release --lib million_word_search_and_chapter_load -- --ignored --nocapture`:
  eine Million Wörter in 100 Kapiteln, 100 Treffer in 335 ms; Lesen und
  Parsen eines Kapitels im Mittel 1,56 ms.
- Frühere RC-Messreihe mit synthetischem Buch: wiederholtes Blättern bei
  bereits berechnetem Layout im Mittel 0,26–0,30 ms CPU-Zeit, Kapitelwechsel
  32,6 ms. Der maximale Arbeitssatz des Testprozesses betrug 41,29 MiB.
  Diese Werte enthalten keine GPU-Ausgabe und keinen Sprachprozess.

## Offen für die stabile Freigabe

- Reale hohe Windows-Skalierung: in allen vier Sprachen Maus und Tastatur bei
  Suche, Lesezeichen und Vollbild prüfen, auch bei schmalem Fenster.
- Fokus, Ansagen und Bedienbarkeit von Regal, Lesetext, Dialogen und
  Vorlesefunktion mit NVDA oder Windows-Sprachausgabe prüfen.
- Direkte Rede, Anführungszeichen, Ellipsen und ausgewählte Passagen anhören;
  Kapitelübergänge und Synchronität von Ton und Markierung bei wechselndem
  Sprechtempo beurteilen. Stumme Prüfungen belegen diese Eigenschaften nicht.
