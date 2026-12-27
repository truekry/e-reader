# e-reader 1.0.0 für Windows x64

e-reader verbindet eine lokale Bibliothek mit einer anpassbaren Leseansicht
und optionalem Vorlesen. Die Oberfläche ist auf Deutsch, Englisch, Französisch
und Spanisch verfügbar.

## Erste Schritte

1. `e-reader-1.0.0-windows-x64.zip` vollständig in einen beschreibbaren Ordner
   entpacken und `e-reader.exe` starten. Voraussetzung: Windows 10 ab 1809
   oder Windows 11, jeweils x64, mit OpenGL-fähigem Grafiktreiber.
2. Bücher ins Regal ziehen oder über **Buch importieren** auswählen. Unterstützt werden
   DRM-freie EPUBs, PDF mit Textebene, DOCX, ODT, TXT, Markdown und HTML.
3. Ein Cover öffnet das Buch. **Strg+F** sucht im Text, **Strg+B** setzt ein
   Lesezeichen und **F11** wechselt ins Vollbild. Die ausführliche Anleitung
   steht in `README.md` im ZIP.

## Was 1.0 bietet

- **Bibliothek:** Titel, Autoren, Reihen und Schlagwörter durchsuchen,
  Favoriten markieren und Bücher in Sammlungen ordnen. Originaldatei und
  bearbeitete EPUB-Lesefassung separat exportieren.
- **Lesen:** Scrollansicht, Einzel- und Doppelseite, automatisches Scrollen,
  einstellbarer Kapitelwechsel, eigene Schrift- und Farbprofile je Buch.
- **Vorlesen:** Satzmarkierung, Satznavigation, Auswahlwiedergabe,
  Aussprachewörterbuch und Einschlaftimer mit Minutenwahl oder Kapitelende.
  Pocket TTS läuft lokal. Benötigt werden AVX2, ein Audiogerät und pro Sprache
  etwa 220 MB plus Stimmen. Die Sprachdateien sind separat zu installieren;
  die Anleitung liegt im ZIP unter `tts\languages\README.md`.

## Änderungen seit 1.0.0-rc.1

- **Buchdetails** öffnet die Bearbeitung im gesamten Fenster. **Speichern**
  übernimmt Titel, Autor, Beschreibung und persönliche Organisation gemeinsam.
- Die Aussprachevorschau zeigt alle vier Sprachen. Die Konfigurationen für
  Französisch und Spanisch sind im ZIP enthalten. Passende installierte
  Stimmen werden anhand der Buchsprache vorgeschlagen.
- Mausrad, Scrollleiste und manuelles Blättern verschieben den Text beim
  Vorlesen nicht mehr. Die Sperre gilt auch in Pausen und endet mit **Stopp**.
  Suche und Lesezeichen erlauben weiterhin gezielte Sprünge.
- Ein zweiter Start mit demselben Datenordner zeigt einen Hinweis und öffnet
  die Bibliothek kein zweites Mal. Weitere Dateien im offenen Regal importieren.

## Update und Sicherung

1. Ab 0.10.0 im Regal **Bibliothek sichern** wählen. Das Sicherungs-ZIP
   enthält `library.sqlite3`, `state.json` und gegebenenfalls
   `pronunciation.json`. Es enthält keine Sprachmodelle. Bei älteren Versionen
   den gesamten Datenordner nach dem Beenden manuell sichern.
2. Alle alten Versionen schließen. Programmordner und Profil für eine Rückkehr
   aufbewahren. 1.0.0 in einen **neuen Ordner** entpacken.
3. Im portablen Betrieb eine Kopie von `data` neben die neue EXE legen und
   `portable.flag` behalten. Wer bislang `%APPDATA%\e-reader` verwendet hat,
   entfernt vor dem ersten Start die neue `portable.flag`.
   Eigene Sprachordner unter `tts\languages` separat übernehmen.
   Die neue Engine und die vier Dateien in `tts\config` beibehalten.
4. Bücher, Lesestellen und Stimmen prüfen. **Sicherung wiederherstellen**
   ersetzt das gesamte aktuelle Profil und legt die bisherigen Dateien in
   `e-reader-previous-…` neben dem Datenordner ab. Für eine Rückkehr zur alten
   Version das zuvor gesicherte Profil verwenden.

## Bekannte Grenzen

Der Reader setzt Text neu. Festes Seitenlayout, vollständiges CSS, DRM und
Texterkennung für Scans werden nicht unterstützt. Die Profilsperre gilt
auf demselben Rechner ab Version 1.0.0. Ältere Versionen vorher schließen.
Eine Hörprüfung mit Screenreader und Vorlesestimmen sowie die Bedienung bei
hoher Windows-Skalierung auf einem realen Display stehen noch aus.
Weitere Hinweise: `docs\EINSCHRAENKUNGEN.md` im ZIP.
