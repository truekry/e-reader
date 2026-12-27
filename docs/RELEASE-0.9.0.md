# e-reader 0.9.0 – Windows x64

Zwischenversion für den Lesekomfort. Enthalten sind Lesemodi, automatisches
Scrollen, Navigationsverlauf, Fortschritt mit Restzeit, Fußnotenpopups,
Bildvergrößerung, Typografie- und Farboptionen sowie Leseprofile pro Buch. Die
Funktionen aus 0.8.0 bleiben erhalten.

## Neu in 0.9.0

- **Lesemodi:** Standard bleibt die Scrollansicht. Unter **Einstellungen →
  Typografie → Lesemodus** wählst du zusätzlich **Einzelne Seite** und
  **Doppelseite**. In den Seitenmodi blätterst du per Mausrad, Pfeiltasten,
  Bild hoch/runter oder Klick auf den linken bzw. rechten Seitenrand. Die
  Doppelseite zeigt zwei Spalten nebeneinander; die letzte Seite kann einzeln
  stehen. Beim Weiterblättern über das Kapitelende wird das nächste Kapitel
  geladen, zurück über den Kapitelanfang das vorherige Kapitel an seinem Ende.
  Ein Wechsel von Lesemodus, Schrift oder Fensterbreite berechnet die Seiten
  neu und hält die sichtbare Textstelle im Blick. Links, Fußnoten- und
  Bildklicks haben Vorrang vor dem Umblättern; ein Ziehen zur Textauswahl löst
  kein Umblättern aus.
- **Automatisch scrollen:** In der Scrollansicht lässt sich unter
  **Einstellungen → Typografie** automatisches Scrollen einschalten und die
  Geschwindigkeit von 10 bis 300 px/s einstellen (Standard 40 px/s). Es läuft
  fortlaufend, lädt am Kapitelende das nächste Kapitel und endet am Buchende.
  Bei geöffnetem Bildzoom oder Fußnotenpopup, beim Ziehen mit der Maus und
  während des Vorlesens pausiert es und läuft danach weiter. In den
  Seitenmodi ist die Option nicht verfügbar.
- **Navigation:** `Strg+G` oder ein Rechtsklick auf den Fortschrittsstreifen am
  unteren Rand der Fenster-Titelleiste öffnet **Gehe zu** mit Kapitelnummer,
  Prozentposition (0–100 %) sowie **Zurück**, **Vorwärts** und **Zur letzten
  Lesestelle**. Ein Linksklick auf den Streifen springt direkt zur angeklickten
  Position. **Zurück** und **Vorwärts** folgen Sprüngen über Suche,
  Inhaltsverzeichnis, Lesezeichen, interne Links, Fußnoten und Fortschritt.
  Tastenkürzel sind
  `Alt+Umschalt+Links` und `Alt+Umschalt+Rechts`; `Alt+Links`/`Alt+Rechts`
  wechseln weiterhin das Kapitel. **Zur letzten Lesestelle** kehrt zur
  regulären Lesestelle vor dem ersten Sprung zurück. Der Verlauf gilt nur für
  das geöffnete Buch und wird nicht gespeichert. Die neuen Befehle sind in
  **Einstellungen → Tastenkürzel** frei belegbar; bestehende Belegungen
  bleiben beim Update erhalten.
- **Lesefortschritt:** Der klickbare Streifen liegt am unteren Rand der
  Fenster-Titelleiste (nicht unter der Menüleiste); die Fortschrittslinie und
  die Anzeige in der Titelleiste zeigen Kapitelnummer, Prozentwert sowie die
  verbleibende Lese- und Hörzeit für das Kapitel und das Buch. Die Kapitel
  werden nach Textmenge (gezählte Wörter) gewichtet, nicht nach ihrer Anzahl.
  Die Zeiten sind Schätzungen: 220 Wörter pro Minute beim Lesen und 150 Wörter
  pro Minute mal Sprechtempo beim Hören. Tooltip und Dialog zeigen 0 min,
  positive Zeiten unter einer Minute als „unter 1 min“, sonst auf volle
  Minuten aufgerundet und ab 60 Minuten in Stunden und Minuten; die
  Titelleiste nutzt volle Minuten. Tooltip am Fortschrittsstreifen und Dialog
  **Gehe zu** zeigen die vollständigen Angaben zu Kapitel und Buch auch bei
  schmalem Fenster; die Texte stehen in DE, EN, FR und ES bereit.
- **Fußnoten:** Lokale Links, die als Notereferenz ausgezeichnet sind
  (`epub:type="noteref"` oder `role="doc-noteref"`), öffnen ein Popup mit dem
  Text des verlinkten Absatzes, statt sofort zu springen. **Gehe zu** springt
  zur Zielstelle und nimmt den Sprung in den Verlauf auf; **Schließen** oder
  `Esc` schließt das Popup. Ein bereits geladener Text bleibt stehen; fehlt das
  Ziel oder schlägt das Nachladen fehl, erscheint der eigene Hinweis „Die
  Fußnote wurde nicht gefunden.“ Andere interne Links springen weiterhin direkt.
- **Bilder:** Ein Klick auf ein Bild öffnet eine Vergrößerung, die möglichst
  groß in das Fenster eingepasst wird. Ein Klick auf die Lesefläche oder `Esc`
  schließt sie; der Klick wird nicht an darunterliegende Links, Seitenwechsel
  oder andere Bedienelemente durchgereicht. Währenddessen wird der Hintergrund
  nicht gescrollt und nicht umgeblättert. Ist ein Bild nicht lesbar, bleiben
  Alt-Text bzw. der Hinweis auf das fehlende Bild sichtbar.
- **Typografie und Buchfarben:** Unter **Einstellungen → Typografie** kommen
  **Blocksatz**, **Silbentrennung**, **Absatzabstand** (0,5× bis 2,5×, Schritt
  0,05; Standard 1,0×) und **Zeichenabstand** (0 bis 4 px, Schritt 0,1) hinzu.
  Unter **Einstellungen → Darstellung** gibt es das Theme **Sepia** sowie
  eigene Text- und Hintergrundfarben für das Buch. Eigene Buchfarben gelten
  nur für die Lesefläche, nicht für Bedienleisten und Dialoge; bei zu geringem
  Kontrast werden Text-, Link- und Markierungsfarben automatisch angepasst.
  Die Silbentrennung ist eine konservative Heuristik für Wörter ab fünf
  Buchstaben ohne sprachspezifische Trennwörterbücher; Trennstellen können
  vom Sprachgebrauch abweichen. Neue Beschriftungen stehen in DE, EN, FR und
  ES bereit.
- **Schriften, SVG, Tabellen und CSS:** Eingebettete, unverschlüsselte
  TTF-/OTF-Schriften eines Buchs werden genutzt, wenn keine Systemschrift
  gewählt ist (eine Familie, bis zu acht Dateien und insgesamt 16 MiB). Eine
  gewählte Systemschrift hat Vorrang; fehlt sie, greift die eingebettete
  Schrift, sonst die eingebaute Serif-Schrift. Lokale SVG-Bilder werden
  eingeschränkt als Rasterbild dargestellt. Aus CSS werden nur
  Inline-Angaben zu `font-weight` und `font-style` übernommen; Stylesheets
  bleiben unberücksichtigt. Tabellen werden als aufeinanderfolgende
  Textabschnitte gelesen, nicht als Spaltenraster. Einzelheiten und Grenzen
  stehen in [docs/EINSCHRAENKUNGEN.md](https://github.com/truekry/e-reader/blob/v0.9.0/docs/EINSCHRAENKUNGEN.md).
- **Leseprofile pro Buch:** Lesemodus, Leseschrift, Schriftgröße, Zeilenhöhe,
  Textbreite, Rand, Blocksatz, Silbentrennung, Absatz- und Zeichenabstand
  sowie eigene Buchfarben werden für jedes Buch einzeln gespeichert. Ein Buch
  ohne eigenes Profil startet mit den aktuellen globalen Leseeinstellungen.
  Globale Einstellungen wie Theme (einschließlich Sepia), Covergröße,
  Sprache, Vorlesen, automatisches Scrollen und Tastenkürzel bleiben im Regal
  bzw. global. Andere Bücher und ihre Profile bleiben unverändert; beim Löschen
  eines Buchs wird sein Profil mit entfernt.
- **Pocket TTS und Vorlesen:** Unverändert aus 0.8.0. Sprachmodelle, Tokenizer
  und Stimmen werden **nie** mit dem ZIP gebündelt; eigene Dateien unter
  `tts\languages` werden separat übernommen.

## Sicherung

Vor einem Update alle Instanzen schließen und den bisherigen Programmordner
samt `data`, `portable.flag` und gegebenenfalls `tts/languages` separat sichern.
Ohne `portable.flag` liegt das Profil in `%APPDATA%\e-reader`. Die Bibliothek in
`data\library.sqlite3` und die Einstellungen in `data\state.json` liegen
unverschlüsselt vor; eine Sicherung getrennt vom neuen Programmordner
aufbewahren. In `state.json` stehen Einstellungen, Lesepositionen, Lesezeichen,
Stimme pro Buch, Hörpositionen und die Leseprofile pro Buch (Lesemodus,
Leseschrift samt optionaler Systemschrift, Schriftgröße, Zeilenhöhe,
Textbreite, Rand, Blocksatz, Silbentrennung, Absatzabstand, Zeichenabstand,
Text- und Hintergrundfarbe des Buchs). Die Ausspracheregeln liegen separat im
Datenordner als `pronunciation.json` (portable: `data\pronunciation.json`).
Sprachmodelle und Stimmen sind nicht Teil des ZIP und liegen unter
`tts\languages`. Das Schema von `state.json` bleibt Version 1; fehlende
0.9-Felder erhalten beim Laden Standardwerte, eine fehlende Leseprofil-Liste
startet leer.

## Update von 0.8.0, 0.7.0, 0.6.0 oder 0.5.0

1. Alle Instanzen schließen und die Sicherung anlegen.
2. Das ZIP in einen neuen, beschreibbaren Ordner entpacken. Eine **Kopie** des
   bisherigen Profils als `data` neben die neue EXE legen. `portable.flag`
   beibehalten. Eigene Sprachmodelle und Stimmen unter `tts\languages` sind
   nicht im ZIP enthalten und werden bei Bedarf separat übernommen.
3. Originalexport, bearbeitete Kapitel, Lesestellen, Einstellungen,
   Lesezeichen, Ausspracheregeln und vorhandene Stimmwahl mit der bisherigen
   Installation vergleichen. Bestehende Bücher legen beim ersten Öffnen ein
   Leseprofil aus den bisherigen Einstellungen an; die globalen Einstellungen
   bleiben erhalten. Neue Tastenkürzel werden ergänzt, ohne bestehende
   Belegungen zu überschreiben.

## Rückkehr zu 0.8.0, 0.7.0, 0.6.0 oder 0.5.0

Die 0.9.0-Fassung schließen und die bisherige EXE mit dem unveränderten Profil
starten; Änderungen aus der Testfassung getrennt aufbewahren. Frühere
Versionen kennen die 0.9-Angaben nicht: Leseprofile (`reading_profiles`), neue
Leseeinstellungen (Lesemodus, Blocksatz, Silbentrennung, Absatz- und
Zeichenabstand, Buchfarben), Auto-Scroll sowie das Theme Sepia können beim
Speichern entfernt werden oder die ältere Fassung verwirft die
Einstellungsdatei und beginnt mit Standardwerten. Vor der Rückkehr deshalb das
Profil einschließlich `data` sichern. 0.5.0 kennt zusätzlich keine Lesezeichen
und kann neue Lesezeichen beim Speichern entfernen. `pronunciation.json` und
die eigenen Sprachmodelle bleiben von der Rückkehr unberührt.
