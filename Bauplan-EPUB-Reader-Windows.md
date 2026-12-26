# Bauplan für einen portablen EPUB-Reader mit Rust und egui für Windows

**Version 1** — Entwickle, kompiliere und teste ausschließlich auf dem verfügbaren Windows-PC. Richte auch die CI nur für Windows ein. Weitere Betriebssysteme können später in eigenen Projektschritten folgen.

**Arbeitsauftrag an die koordinierende KI**  
Setze den Reader mit genau fünf Subagents um. Übernimm selbst die Integration und die Freigabe. Das erste überprüfbare Ergebnis ist ein lesbares Buch mit zwei Kapiteln. Ein Klick im Inhaltsverzeichnis führt direkt zur zweiten Überschrift, auch nachdem der Nutzer die Schrift vergrößert hat.

## 1. Ziel und Umfang

Der Reader öffnet lokale Bücher offline. Nach dem Öffnen steht der Text im Mittelpunkt. Zum Lesen braucht man weder Konto noch Bibliotheksimport noch eine dauerhaft sichtbare Seitenleiste.

Für die erste Version gelten folgende **Planungsannahmen**. Der Koordinator dokumentiert Abweichungen vor der Umsetzung.

- **Portabel** bedeutet ein ZIP-Archiv mit einer direkt startbaren Windows-EXE. Es enthält Programm, Schriften, Übersetzungen und Lizenztexte. Es startet ohne Installer. Ein mitgelieferter Marker `portable.flag` neben der ausführbaren Datei aktiviert lokale Datenhaltung im Paketordner.
- **Klein** bedeutet ein natives Fenster mit egui und eframe, ohne eingebetteten Browser, Datenbank oder Hintergrunddienst. Paketgröße, Startzeit und Speicherverbrauch am selben Testbuch unter Windows protokollieren. Zusätzliche Abhängigkeiten anhand dieser Messwerte bewerten.
- **Buchumfang** umfasst unverschlüsselte EPUB-2- und EPUB-3-Bücher mit anpassbarem Textfluss. Kapitel scrollen vertikal. Die erste Version unterstützt grundlegende Textauszeichnung und lokale PNG- und JPEG-Bilder. Vollständiges CSS, festes Seitenlayout, DRM, Synchronisierung und Anmerkungen bleiben außerhalb dieser Version.

## 2. Bedienung und Gestaltung

### Vom Start bis zur Lesestelle

1. Im leeren Fenster stehen „EPUB öffnen“ und ein kurzer Hinweis auf Drag-and-drop. Auch ein Dateipfad als Startargument öffnet ein Buch.
2. Nach dem Öffnen zeigt eine schmale Kopfzeile links die Navigation und „Öffnen“, mittig den gekürzten Buchtitel und rechts „Aa“ für Einstellungen. Der vollständige Titel erscheint als Tooltip.
3. Der Lesebereich zeigt eine zentrierte Textspalte mit großzügigen Rändern. Am Kapitelende führt eine beschriftete Schaltfläche weiter. Voriges und nächstes Kapitel bleiben auch ohne Inhaltsverzeichnis erreichbar.
4. Beim erneuten Öffnen desselben Buchs erscheint die zuletzt gelesene Passage. Ein fehlgeschlagener Buchwechsel lässt das bisherige Buch geöffnet.

### Linke Navigation

- Bei vorhandenem Inhaltsverzeichnis öffnet und schließt eine Schaltfläche die linke Leiste. Verschachtelte Einträge lassen sich einzeln aufklappen. Den aktiven Abschnitt durch Hintergrund und Schriftgewicht markieren.
- Auf breiten Fenstern die Leiste neben dem Text anzeigen, anfangs 260 logische Punkte breit und verstellbar. Bleiben weniger als 420 Punkte für den Text, öffnet sie sich über dem Inhalt und schließt nach Auswahl oder mit Escape.
- Ein Eintrag kann mitten in ein Kapitel führen. Nach dem Sprung steht die Zielüberschrift sichtbar unter der Kopfzeile. Fehlt nur der Anker, den Kapitelanfang zeigen und kurz darauf hinweisen.
- Ohne verwertbares Inhaltsverzeichnis entfallen Schaltfläche und Leiste. Die Lesereihenfolge des Buchs bleibt verfügbar. Ein leerer Rand darf nicht zurückbleiben.

### Darstellung und Einstellungen

Die folgenden Werte sind Startvorschläge. Alle Maße beziehen sich auf logische Punkte, damit die Systemskalierung berücksichtigt werden kann.

| Einstellung | Vorgabe | Auswahl |
|---|---|---|
| Farbschema | System | System, Hell, Dunkel |
| Sprache | System | System, English, Deutsch, Français, Español |
| Leseschrift | Serif | Serif und Sans Serif mit eingebetteten, zur Weitergabe zugelassenen Schriften |
| Schriftgröße | 20 | 12 bis 40 |
| Zeilenhöhe | 1,5-fach | 1,1- bis 2,0-fach |
| Maximale Spaltenbreite | 720 | 400 bis 1.000, begrenzt durch den verfügbaren Platz |
| Innenrand | 24 | 8 bis 64, bei schmalen Fenstern reduzieren |

Änderungen sofort am geöffneten Buch zeigen. „Zurücksetzen“ stellt die Vorgaben wieder her und erhält die Leseposition. Die Schriftgröße des Buchs beeinflusst die Bedienelemente nicht. Für die Oberfläche eine ruhige neutrale Palette, eine Akzentfarbe, sichtbaren Tastaturfokus und beschriftete Symbolschaltflächen verwenden. Farbwerte aus dem Buch dürfen den Text im Dunkelmodus nicht unlesbar machen.

**Tastatur** — Strg+O öffnet eine Datei, Strg+T schaltet das Inhaltsverzeichnis um, Strg+Plus und Strg+Minus ändern die Leseschriftgröße. Bild auf und Bild ab scrollen. Alt+Links und Alt+Rechts wechseln Kapitel. Bei offenem Dialog dessen Eingaben priorisieren.

## 3. Zuständigkeiten

### Koordinator — Architektur, Integration und Freigabe

Verantworte `Cargo.toml`, `Cargo.lock`, `src/main.rs`, `src/app.rs` und `src/model.rs`. Lege ein einzelnes Rust-Paket mit getrennten Modulen an. Prüfe vor dem Festlegen der Versionen die Kompatibilität der Bibliotheken und ihre Lizenzen. Kompiliere einen kleinen Versuch für Systemfarben, Schriftwechsel und Scrollen zu einem Anker.

Definiere die unten beschriebenen Datentypen und stelle ein gemeinsames Beispielbuch im Speicher bereit. Starte dann die fünf Aufträge parallel. Änderungen an gemeinsamen Typen laufen über dich. Verbinde Fenster, Hintergrundaufträge, Lesestatus und Speicherung. Prüfe jede Übergabe und führe die Abnahmetests selbst zusammen.

### Subagent 1 — EPUB einlesen und erschließen

**Bereich** `src/epub/`

- Ermittle über `META-INF/container.xml` die Paketdatei. Lies Titel, Manifest und Lesereihenfolge aus dem Spine. Trenne die Reihenfolge der Kapitel von der Struktur des Inhaltsverzeichnisses.
- Werte bei EPUB 3 das Navigationsdokument mit dem Bereich `toc` aus. Nutze bei EPUB 2 beziehungsweise als Ersatz ein vorhandenes NCX. Behalte Hierarchie und Fragmentkennungen bei.
- Löse relative Ziele ausgehend von der jeweiligen Quelldatei auf. Liefere Kapitel und Bilddaten bei Bedarf. Halte Archivzugriffe aus dem UI-Thread heraus.
- Begrenze Eintragsanzahl, tatsächlich entpackte Datenmenge und XML-Verschachtelung. Verhindere Zugriffe außerhalb des Archivs. Externe Entitäten, Skripte und Netzwerkabrufe bleiben deaktiviert.

**Übergabe** — Buchindex, Kapitelquelle, Ressourcenabruf und typisierte Fehler. Tests für verschachtelte Pfade, fehlendes Inhaltsverzeichnis, defekte Archive und überschrittene Grenzen mitliefern.

### Subagent 2 — Textdarstellung und Leseposition

**Bereich** `src/reader/` und `assets/fonts/`

- Übersetze XHTML in Überschriften, Absätze, hervorgehobene Textabschnitte, Listen, Zitate, interne Links und Bilder. Erhalte lesbaren Text unbekannter Elemente. Übernimm auch IDs auf übergeordneten Elementen und innerhalb von Absätzen.
- Implementiere Umbruch und Absatzlayout mit egui. Skaliere Bilder proportional zur Spaltenbreite. Begrenze dekodierte Bildgrößen vor der Speicherzuweisung und zeige bei Fehlern Alternativtext.
- Erfasse vor Layoutänderungen die erste sichtbare Textstelle. Ermittle nach dem Umbruch die zugehörige Zeile erneut und scrolle dorthin. Halte nur eine begrenzte Menge an Kapitel- und Bilddaten im Speicher.

**Übergabe** — Lesefläche mit aktueller Position, Sprungfunktion und Linkereignissen. Ein Test belegt, dass derselbe Satz nach Schriftwechsel und Fensterverkleinerung sichtbar bleibt.

### Subagent 3 — Oberfläche und Navigation

**Bereich** `src/ui/`

- Baue Startansicht, Kopfzeile, Dateiauswahl, Drag-and-drop, Inhaltsbaum und Einstellungsfenster. Nutze zunächst das Beispielbuch des Koordinators.
- Verwende ausschließlich Übersetzungsschlüssel und zentrale Farben. Unterstütze Tastaturbedienung, lange Titel, schmale Fenster und hohe Anzeigeskalierung.
- Sende Bedienaktionen an den Koordinator. Zeige Ladezustand, verständliche Fehler und Wiederholungsmöglichkeiten.

**Übergabe** — Bedienbare Ansichten mit und ohne Inhaltsverzeichnis. Dokumentiere die Prüfung im hellen und dunklen Modus bei schmalem und breitem Fenster.

### Subagent 4 — Systemsprache, Farben und Speicherung

**Bereich** `src/platform/`, `src/settings/` und `assets/i18n/`

- Ermittle beim Start die Systemsprache. Normalisiere Großschreibung, Regionszusätze und Trennzeichen. Ordne etwa `de_AT.UTF-8`, `fr-CA` und `es-MX` den Grundsprachen zu. Bei unbekannter oder nicht ermittelbarer Sprache gilt Englisch. Fehlt ein einzelner Text, verwende den englischen Eintrag.
- Halte vier vollständige Sprachkataloge vor. Übersetze auch Fehler, Tooltips und zugängliche Beschriftungen. Buchtext und originale Kapitelüberschriften bleiben unverändert.
- Folge im Systemmodus dem hellen oder dunklen Erscheinungsbild. Übernimm gemeldete Änderungen während der Laufzeit. Bleibt die Benachrichtigung aus, prüfe das Windows-Farbschema erneut, sobald das Fenster den Fokus erhält. Ist die Erkennung unmöglich, verwende Hell. Manuelle Auswahl hat Vorrang.
- Speichere Einstellungen und Lesestände versioniert und über eine temporäre Datei mit anschließendem sicherem Austausch. Ohne Marker das benutzerspezifische Konfigurationsverzeichnis nutzen. Bei schreibgeschütztem portablem Ordner nur im Speicher weiterarbeiten und einmal darauf hinweisen.

**Übergabe** — Tests für Sprachwahl, vollständige Schlüssel, Einstellungsgrenzen, beschädigte Konfiguration und portable Pfade. Dokumentiere die getestete Windows-Version und Anzeigeskalierung.

### Subagent 5 — Testbücher, Qualität und Auslieferung

**Bereich** `tests/`, `packaging/`, `docs/` und CI-Konfiguration

- Erzeuge kleine eigene EPUB-Testbücher mit eindeutigen Zielsätzen. Liefere sie früh, damit alle Beteiligten mit denselben Dateien arbeiten.
- Automatisiere die unten aufgeführten Daten- und Integrationstests. Halte für visuelle Prüfungen reproduzierbare Schritte und erwartete Ergebnisse fest.
- Erstelle ein portables Windows-ZIP mit Marker, Kurzanleitung, Lizenzhinweisen und dokumentierten Systemvoraussetzungen. Prüfe den Start in einem frischen Benutzerprofil und aus einem Verzeichnis mit Leerzeichen und Umlauten.

**Übergabe** — Testprotokoll, Größenmessungen, Windows-ZIP und eine Liste offener Einschränkungen. Kennzeichne nicht ausgeführte Tests ausdrücklich.

## 4. Gemeinsame Schnittstellen

Die Namen sind Entwurfsvorschläge für eigene Rust-Typen. Der Koordinator legt die endgültigen Definitionen vor Beginn der parallelen Arbeit fest.

| Typ | Inhalt | Übergabe |
|---|---|---|
| `BookIndex` | Stabile Buchkennung aus Dateiinhalt, Titel, geordnete Kapitel, optionaler Inhaltsbaum | 1 an Koordinator und 3 |
| `TocNode` | Beschriftung, optionales Sprungziel, Kinder | 1 an 3 |
| `Target` | Normalisierter Archivpfad und optionales Fragment | 1 oder 3 über Koordinator an 2 |
| `ChapterSource` | Kapitelpfad und XHTML-Inhalt | 1 an 2 |
| `ReadingPosition` | Buchkennung, Kapitelpfad, Blockindex und Zeichenoffset im Block | 2 über Koordinator an 4 und zurück |
| `Preferences` | Sprach- und Farbmodus, Typografie, Spaltenbreite, Ränder, Zustand der Seitenleiste | 4 an 2 und 3 |
| `Action` | Öffnen, springen, Kapitel wechseln, Einstellungen ändern, zurücksetzen | 3 an Koordinator |
| `ReaderError` | Fehlerart und strukturierte Parameter für die Übersetzung | Alle über 4 an 3 |

**Ablauf eines Sprungs**

1. Der Koordinator vergibt pro Öffnungs- oder Sprungauftrag eine laufende Nummer. Späte Ergebnisse älterer Aufträge verwirft er.
2. Subagent 1 liefert die Kapitelquelle. Subagent 2 baut Textblöcke und eine Zuordnung von Fragmenten zu Textstellen auf.
3. Nach dem Layout scrollt die Lesefläche einmalig zum Ziel. Ein expliziter Sprung hat Vorrang vor einem gespeicherten Lesestand.
4. Nach kurzer Scrollpause, beim Buchwechsel und beim Beenden speichert der Koordinator die Position über Modul 4. Zeichenoffsets zählen Unicode-Skalarwerte im normalisierten Blocktext. Bei ungültiger Position auf den Kapitelanfang zurückfallen.

## 5. Arbeitsfolge und Freigaben

| Phase | Arbeit | Bedingung für den Abschluss |
|---|---|---|
| 0 · Grundgerüst | Koordinator erstellt Paket, Typen und Beispielzustand. Agent 5 liefert Testbücher. | Fenster startet, alle Module kompilieren, Testdaten sind verfügbar. |
| 1 · Erste Lesestrecke | Agenten 1 und 2 verbinden EPUB und Text. Agent 3 baut Navigation. Agent 4 liefert Sprache und Farben. Agent 5 prüft die Testdaten. | Ein echtes EPUB öffnet sich und ein Inhaltsverzeichniseintrag führt zum richtigen Satz. |
| 2 · Komfort | Koordinator verbindet Einstellungen, erneuten Umbruch und Speicherung. Alle Agenten prüfen ihre Fehlerfälle. | Schriftwechsel, Neustart und Wechsel des Farbschemas erhalten die Lesestelle. |
| 3 · Auslieferung | Agent 5 paketiert. Koordinator prüft Testergebnisse und lässt Fehler im zuständigen Modul korrigieren. | Das entpackte Windows-Programm startet ohne Installation mit normalen Benutzerrechten. |

Jeder Subagent meldet zum Abschluss geänderte Dateien, umgesetztes Verhalten, ausgeführte Tests und offene Punkte. Bei einer fehlenden Schnittstelle meldet er dem Koordinator ein konkretes Eingabe- und Ausgabebeispiel und arbeitet mit Testdaten weiter.

## 6. Abnahmecheckliste

- [ ] **EPUB 2** — Ein NCX mit Unterkapiteln öffnet den richtigen Abschnitt. „Weiter“ folgt dem Spine, auch wenn das NCX ein Kapitel überspringt.
- [ ] **EPUB 3** — Zwei Einträge zeigen auf verschiedene IDs derselben Datei. Beide Sprünge erreichen den jeweils erwarteten Satz.
- [ ] **Ohne Inhaltsverzeichnis** — Kein leerer Seitenbereich. Alle regulären Kapitel sind vorwärts und rückwärts erreichbar.
- [ ] **Umbruch** — Schriftgröße von 20 auf 32 ändern, Leiste einklappen und Fenster verkleinern. Der vorher oben sichtbare Satz bleibt im Blick.
- [ ] **Sprachen** — Englisch, Deutsch, Französisch und Spanisch prüfen. Eine unbekannte Sprache ergibt Englisch. Ein absichtlich fehlender französischer Testschlüssel ergibt den englischen Text.
- [ ] **Systemfarben** — Während des Lesens Hell und Dunkel wechseln. Systemmodus folgt, eine manuelle Auswahl bleibt bestehen. Fokus, Links und aktive Kapitel sind erkennbar.
- [ ] **Portabilität** — Paket und Buch verschieben, erneut starten und Buch öffnen. Einstellungen und Lesestelle bleiben erhalten. Bei Schreibschutz funktioniert das Lesen weiterhin.
- [ ] **Fehlerfälle** — Defektes ZIP, fehlendes Kapitel, ungültiges Bild und schnelles Öffnen zweier Bücher verursachen weder Absturz noch Vermischung der Bücher.
- [ ] **Offlinebetrieb** — Externe Bild- und Linkziele lösen keine automatischen Netzwerkzugriffe aus.
- [ ] **Release** — ZIP in einen neuen Ordner entpacken und die EXE ohne Rust-Installation starten. Windows-Version, Architektur, Paketgröße, Messbedingungen und bekannte Einschränkungen dokumentieren.

Vor jeder Freigabe in PowerShell im Projektverzeichnis ausführen und Ergebnisse festhalten.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
```

Der Koordinator liefert Quellcode, reproduzierbare Testbücher, das geprüfte Windows-ZIP und eine kurze Anleitung in allen vier Sprachen. Im Abschlussbericht trennt er bestandene, fehlgeschlagene und noch nicht ausgeführte Prüfungen.
