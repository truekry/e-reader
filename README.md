# e-reader

**Bücher offline lesen, bearbeiten und vorlesen lassen – unter Windows 10 und 11.**
Deine Bibliothek, Lesestellen und Einstellungen bleiben auf deinem Rechner.
Du kannst den Reader direkt aus einem entpackten Ordner starten, auch auf einem USB-Stick.

[Windows-ZIP herunterladen](https://github.com/truekry/e-reader/releases) ·
[Handbuch](packaging/README-portable.md) ·
[Stimmen installieren](packaging/tts/languages/README.md) ·
[Neu in 1.0](docs/RELEASE-1.0.0.md)

![Lesefenster mit Inhaltsverzeichnis und einem eigens erstellten Beispielkapitel im Sepia-Farbschema](docs/lesefenster.png)

## In drei Schritten zum ersten Buch

1. Unter **Releases → Assets** die Datei `e-reader-…-windows-x64.zip` wählen
   und vollständig in einen beschreibbaren Ordner entpacken.
2. `e-reader.exe` starten. Bücher ins Regal ziehen oder **Buch importieren** wählen.
3. Ein Cover anklicken. Beim nächsten Öffnen geht es an der letzten Lesestelle weiter.

Du brauchst Windows 10 ab Version 1809 oder Windows 11 (x64) und einen
OpenGL-fähigen Grafiktreiber. Fürs Lesen sind weder Konto noch Internetzugang
oder Sprachmodelle erforderlich. Die Oberfläche gibt es auf Deutsch, Englisch,
Französisch und Spanisch.

## Was du mit e-reader machen kannst

| Bereich | Funktionen |
| --- | --- |
| Bibliothek | Nach Titel, Autor oder Schlagwort suchen. Reihen nach Band ordnen, Sammlungen anlegen, Favoriten und Lesestatus filtern. |
| Lesen | Scrollen, automatisch scrollen oder auf Einzel- und Doppelseiten blättern. Schrift, Abstände und Farben pro Buch einstellen. |
| Navigation | Im ganzen Buch suchen, Lesezeichen setzen, Links und Fußnoten öffnen und über den Verlauf zur vorherigen Stelle zurückkehren. |
| Bearbeiten | Rechtsklick auf ein Cover → **Buchdetails**. Titel, Autor, Beschreibung und Organisation im ganzen Fenster ändern und gemeinsam speichern. Kapiteltext direkt im Buch bearbeiten. |
| Export | Das importierte Original oder die aktuelle Lesefassung als EPUB speichern. Die Quelldatei bleibt unverändert. |
| Vorlesen | Von der Lesestelle oder einer Auswahl starten, Satz für Satz mitlesen, Stimmen pro Buch wählen und einen Einschlaftimer setzen. |

**Formate:** EPUB 2 und 3 ohne DRM, PDF mit Textebene, DOCX, ODT, TXT,
Markdown und HTML. e-reader setzt den Text für die gewählte Fensterbreite neu.
Bei PDF und Office-Dateien können Layout, Bilder und Tabellen abweichen.
Gescannte Seiten benötigen vorher eine Texterkennung. [Alle Formatgrenzen](docs/EINSCHRAENKUNGEN.md)

## Vorlesen einrichten

Das Windows-Paket enthält die lokale **Pocket-TTS-Engine** und die
Konfigurationen für Deutsch, Englisch, Französisch und Spanisch.
Pro Sprache benötigst du ein Modell, den passenden Tokenizer und mindestens
eine Stimme (rund 220 MB plus Stimmen). Dafür sind eine CPU mit AVX2 und
ein Windows-Audiogerät erforderlich.

1. **Einstellungen → Vorlesen → ⓘ** öffnen und die Dateien nach der
   [Installationsanleitung](packaging/tts/languages/README.md) unter `tts\languages` ablegen.
2. **Erneut einlesen** wählen und eine Stimme ausprobieren. Im Aussprachewörterbuch
   siehst du die Textvorschau aller vier Sprachen auch ohne installierte Stimmen.
3. Im Buch **Strg+R** drücken. Der Reader führt den sichtbaren Text mit.
   Zum freien Scrollen oder Blättern **Strg+S** drücken. Eine Pause hält die
   Ansicht an der Hörstelle. Gezielte Sprünge über Suche und Lesezeichen bleiben möglich.

Die Sprachausgabe läuft lokal über `127.0.0.1`. Andere Programme auf dem
Rechner können den Dienst während der Wiedergabe erreichen.

## Wichtige Tastenkürzel

| Taste | Aktion |
| --- | --- |
| `Umschalt+F10` | Kontextmenü der Buchkarte oder des Lesetextes |
| `Strg+F` · `F3` · `Umschalt+F3` | Suchen · nächster Treffer · vorheriger Treffer |
| `Strg+B` · `Strg+G` | Lesezeichen setzen · zu Kapitel oder Prozentposition springen |
| `Alt+←` · `Alt+→` | Vorheriges oder nächstes Kapitel |
| `Strg+R` · `Strg+P` · `Strg+S` | Vorlesen · Pause/Fortsetzen · Stopp |
| `F11` | Vollbild ein- oder ausschalten |

Weitere Belegungen findest du unter **Einstellungen → Tastenkürzel**.
Im Kapiteleditor speichert `Strg+S` den Text.

## Daten, Sicherung und Updates

Mit `portable.flag` neben der EXE liegt dein Profil in `data\`. Ohne diese
Datei verwendet e-reader `%APPDATA%\e-reader\`. Pro Datenordner kann auf
demselben Rechner ein Reader geöffnet sein. Bei einem zweiten Start importierst
du weitere Bücher über das bereits offene Fenster.

**Vor einem Update** im Regal **Bibliothek sichern** wählen und die Sicherung
außerhalb des Programmordners aufbewahren. Anschließend den Reader schließen und
das neue ZIP in einen eigenen Ordner entpacken. Im portablen Betrieb eine Kopie
von `data\` übernehmen. Eigene Sprachmodelle und Stimmen aus `tts\languages`
separat kopieren. Die mitgelieferten `tts\config`-Dateien der neuen Version behalten.

**Sicherung wiederherstellen** ersetzt das gesamte aktuelle Profil. Bibliothek
und Sicherung enthalten deine Bücher und sind unverschlüsselt.
[Update ab 0.5.0 und Rückkehr zur vorherigen Version](docs/RELEASE-1.0.0.md#update-und-sicherung)

## Selbst bauen

Windows x64, Rust ab 1.95 mit MSVC-Toolchain, Visual Studio Build Tools
für C++ und Windows SDK:

```powershell
cargo test --locked
cargo build --locked --release
powershell -NoProfile -ExecutionPolicy Bypass -File packaging\package.ps1 -SkipBuild
```

Das portable Paket liegt anschließend in `dist\`. Der Paketbau prüft die
enthaltenen Dateien und zeigt die SHA-256-Prüfsumme an.

[Systemvoraussetzungen](docs/SYSTEMVORAUSSETZUNGEN.md) ·
[Testbericht](docs/TESTPROTOKOLL-1.0.0.md) ·
[Windows-Build](https://github.com/truekry/e-reader/actions/workflows/windows.yml) ·
[MIT-Lizenz](LICENSE) · [Drittanbieter](docs/LICENSES.md)
