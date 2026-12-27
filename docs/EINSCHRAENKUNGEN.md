# Grenzen des Readers

Stand: e-reader 1.0.0 für Windows x64.

- Die Suche findet Text innerhalb eines Absatzes und zeigt bis zu 10.000
  Treffer. Nicht lesbare Kapitel liefern keine Treffer. Bei manuellen
  Kapitelwechseln endet die laufende Sprachausgabe.

- Vorlesen unterstützt `german`, `english`, `french` und `spanish`. Die
  Satzgrenzen werden geschätzt. Abkürzungen und sehr lange Sätze können
  unpassende Pausen verursachen. Die tatsächliche Aussprache hängt von der
  Stimme ab. Standardmäßig wird am Kapitelende im nächsten lesbaren
  Kapitel fortgesetzt; ist im Zeitmenü **Am Kapitelende stoppen** gewählt,
  pausiert das Vorlesen dagegen nur vor dem automatischen Kapitelwechsel, ohne
  das nächste Kapitel zu laden, und **Fortsetzen** beginnt einmalig im nächsten
  lesbaren Kapitel (danach gilt wieder die normale Fortsetzung); die Wahl ist
  einmalig und wird nicht gespeichert. Bei Auswahlwiedergabe endet die
  Sprachausgabe am Auswahlende, am Buchende stoppt sie normal; ein manueller
  Kapitelwechsel beendet die Wiedergabe wie bisher. Stopp, Sprung und Fehler
  heben die Kapitelende-Pause auf. Die normalen Zeiten (5–60 Minuten) bleiben
  erhalten und ersetzen die Kapitelende-Wahl wechselseitig. Kapitel ohne
  lesbaren Text werden übersprungen.
  Reine Satzzeichenfolgen wie isolierte Anführungszeichen in `" ...`, `„...“`
  oder Ellipsen werden nicht gesprochen; benachbarte Sätze behalten Positionen
  und Pausen. Eine auf reine Satzzeichen angeschnittene Auswahl wird nicht
  gesprochen; normale Auswahl behält Text und Pausen. Audioexport,
  Stimmklonen und Windows-Systemstimmen sind nicht integriert.
  Das Sprechtempo (0,5× bis 2,0×) wird beim Start der Wiedergabe angewendet und
  über eine Zeitdehnung (WSOLA) umgesetzt, die die Tonhöhe möglichst
  unverändert lässt; je nach Stimme können Artefakte auftreten. Eine falsch
  einsortierte, technisch kompatible Stimme lässt sich nicht zuverlässig
  erkennen. Die Buchstimme wird pro Buch gespeichert und ist von der globalen
  Stimmwahl getrennt. Bei passender installierter Stimme gibt es für Deutsch,
  Englisch, Französisch und Spanisch einen Vorschlag aus den EPUB-Metadaten.
  Er wird nur vorausgewählt und nicht automatisch als Buchstimme gespeichert.
  Eine gespeicherte, aber fehlende Stimme bleibt erhalten und wird gemeldet.
  Die Hörposition wird nur dann zum Fortsetzen genutzt, wenn die Leseposition im
  selben Kapitel noch auf denselben Satz zeigt; sonst beginnt das Vorlesen an
  der sichtbaren Textstelle. Während des Vorlesens und in Pausen ist das
  manuelle Scrollen und Blättern im Kapitel bis zum Stopp gesperrt. Ein
  gezielter Sprung über Suche oder Lesezeichen hat Vorrang für die
  Leseposition; die Hörposition läuft weiter. Ohne solchen Sprung
  bleibt der zuletzt gehörte Satz auch über mehrfaches
  Speichern erhalten. Der Einschlaftimer zählt die Laufzeit ab Start herunter
  (kein fester Uhrzeitpunkt); die Kapitelende-Wahl speichert keinen Zeitpunkt.
  Beide Wahlen werden nicht über einen Neustart gespeichert.

- EPUB 2/3 ohne Kopierschutz. Der Reader setzt Text neu. Er übernimmt kein
  festes Layout und kein vollständiges CSS; Stylesheets werden ignoriert.
  Übernommen werden Überschriften, Absätze, Listen, Zitate, Fett/Kursiv sowie
  Inline-Angaben zu `font-weight` und `font-style`; Tabellen werden als
  aufeinanderfolgende Textblöcke gelesen, nicht als Spaltenraster. Eingebettete,
  unverschlüsselte TTF-/OTF-Schriften werden als eine Schriftfamilie genutzt,
  solange keine eigene Systemschrift gewählt ist oder diese nicht geladen
  werden kann: maximal 8 Dateien und insgesamt 16 MiB, nur gültige lokale
  Schnitte; fehlende Schnitte werden ersetzt, eine fehlende Kursive
  gegebenenfalls synthetisch geneigt. Ungültige oder obfuskierte Schriften
  werden nicht verwendet; dann gilt die eingebaute Serif-Schrift. Lokale
  PNG-, JPEG- und SVG-Bilder werden unterstützt, maximal 24 pro Kapitel.
  PNG/JPEG bis 4096 px Kantenlänge und 8 Mio. Pixel; SVG bis 2 MiB, ohne
  DOCTYPE und bis Tiefe 64, wird als Rasterbild dargestellt; externe oder
  eingebettete Bildverweise im SVG werden nicht geladen. Ein Klick auf ein
  Bild öffnet die Vergrößerung; ein Klick auf die Lesefläche oder Esc schließt
  sie, ohne Klicks an darunterliegende Links, Seitenwechsel oder
  Bedienelemente durchzureichen. Externe Ressourcen werden nicht abgerufen.
  DRM, MOBI und AZW werden nicht unterstützt.
- Lesemodi: Scrollansicht, Einzel- und Doppelseite werden aus der aktuellen
  Darstellung berechnet; Seitenumbrüche liegen nur an Zeilen- oder
  Blockgrenzen. Überhohe Zeilen oder Bilder erhalten eine eigene Seite.
  Doppelseiten zeigen zwei Spalten nebeneinander, die letzte Seite gegebenenfalls
  einzeln. Änderungen an Schrift, Breite, Fenster oder Modus berechnen neu und
  halten die sichtbare Textstelle; die Seitenzahl kann sich dadurch ändern.
  **Automatisch scrollen** steht oben im Kapitel in der Scrollansicht bereit
  (10–300 px/s, Standard 40). Bei Bildzoom, Fußnoten und Mausklicks pausiert
  es vorübergehend. Der Vorlesestart beendet es. Bei aktivem Auto-Scroll
  regeln der Schieber unten rechts und die Lautstärketasten das Scrolltempo.
  **Typografie → Automatischer Kapitelwechsel** ist standardmäßig aktiv.
  Ist er aus, bleiben Scrollen und Blättern am Kapitelrand, Auto-Scroll und
  Vorlesen enden dort. Die Kapitelknöpfe und das bewusste Fortsetzen nach
  einer Kapitelende-Pause bleiben verfügbar.
- Silbentrennung ist eine konservative Heuristik für lateinische Wörter ohne
  sprachspezifische Trennwörterbücher: nur Wörter ab fünf Buchstaben, keine
  Akronyme oder Zahlen; bei Überbreite kann notfallmäßig an beliebiger Stelle
  getrennt werden. Trennstellen können vom Sprachgebrauch abweichen.
- Navigation und Fortschritt: Der Verlauf (Zurück/Vorwärts) gilt nur für das
  geöffnete Buch, wird bei Buchwechsel oder Neustart nicht gespeichert und
  umfasst je Richtung höchstens 256 Einträge. Die Gewichtung nutzt gezählte Wörter je
  Kapitel; leere oder unlesbare Kapitel zählen mindestens ein Wort. Die
  Restzeiten sind Näherungen (Lesen 220 Wörter/min, Hören 150 Wörter/min mal
  Sprechtempo). Im Tooltip und im Dialog „Gehe zu“ erscheinen sie als 0 Minuten,
  unter einer Minute als „unter 1 min“, sonst auf volle Minuten aufgerundet und
  ab 60 Minuten in Stunden und Minuten; die Titelleiste nutzt volle Minuten. Der
  klickbare Streifen sitzt am unteren Rand der Fenster-Titelleiste (nicht unter
  der Menüleiste). Tooltip am Streifen und Dialog „Gehe zu“ zeigen auch bei
  schmalem Fenster die vollständigen Angaben zu Kapitel und Buch mit
  Restzeiten; ihre Texte stehen in allen vier Sprachen bereit. Prozentsprünge
  nutzen die im Hintergrund geladenen Wortzahlen; bis dahin ist der
  Prozentregler im Dialog „Gehe zu“ nicht bedienbar. Kapitelsprünge öffnen den
  Kapitelanfang.
- Tastatur und Windows-Bedienhilfen: Der Lesetext ist über Tab erreichbar;
  Links, Fußnoten und Bilder sind per Tab fokussierbar und mit Enter auslösbar,
  der Bildzoom schließt per Esc. Umschalt+F10 oder die Menütaste öffnet bei
  fokussierter Lesefläche dasselbe Kontextmenü wie ein Rechtsklick; im Regal
  gilt das für die fokussierte Buchkarte (Enter/Leertaste öffnet das Buch).
  Pfeile, Enter, Esc und sichtbarer Fokus führen durch Regal, Menüs und Dialoge;
  Sortierung und Filter sind auch per Tastatur bedienbar. In der Suche führt Tab
  zur Ergebnisliste (Öffnen mit Enter); Treffer sind per Tab fokussierbar und
  werden mit Enter geöffnet. Unter Inhalt → Lesezeichen sind Umbenennen und
  Löschen pro Zeile als fokussierbare Symbole erreichbar: Tab bzw. Umschalt+Tab
  zum Symbol, Enter, Name bestätigen bzw. Löschung bestätigen, Esc bricht ab;
  der Rechtsklick bleibt. Esc schließt erst das oberste Menü (z. B. eine Auswahl
  in den Einstellungen), dann die Einstellungen und kehrt danach zum Dokument
  zurück. Im Dokument wählt Strg+A den Lesetext des aktuellen Kapitels, Strg+C
  kopiert die Auswahl; Umschalt+Links/Rechts wählt einzelne Zeichen (auch
  kombinierte), Strg+Umschalt+Links/Rechts Wörter, Umschalt+Auf/Ab zeilenweise,
  Umschalt+Pos1/Ende absatzweise und Strg+Umschalt+Pos1/Ende bis
  Kapitelanfang bzw. -ende; „Auswahl vorlesen“ steht im Kontextmenü. Der Verlauf
  folgt weiter Alt+Umschalt+Pfeilen. Die Tastaturauswahl gilt nur innerhalb des
  geladenen Kapitels und für sichtbaren Text. Im 360×420-Fenster erscheint der
  aktive Kapiteltimer bei aktiver Wiedergabe als kompaktes Symbol mit
  lokalisiertem Tooltip und AccessKit-Namen statt des Kurzlabels; Kapitelwechsel
  gehen dort während der Wiedergabe per Alt+Links/Rechts oder Inhalt, ab
  ausreichender Breite erscheinen die Pfeile wieder. Reale Screenreader,
  Windows-Hoch-DPI und menschliches Hören sind nicht abgenommen und bleiben
  offen zu prüfen; die Windows-Bedienhilfen werden über die AccessKit-Anbindung
  von egui bereitgestellt.
- Fußnoten: Als Fußnote werden lokale Links erkannt, die mit `noteref` bzw.
  `doc-noteref` ausgezeichnet sind. Das Popup zeigt den Text des verlinkten
  Absatzes, nicht die vollständige Fußnotenformatierung. Ein bereits geladener
  Text bleibt stehen; fehlt das Ziel oder schlägt das Nachladen fehl, erscheint
  der eigene Hinweis „Die Fußnote wurde nicht gefunden.“ Andere interne Links
  springen direkt zur Stelle.
- Leseprofile: Lesemodus, Leseschrift, Schriftgröße, Zeilenhöhe, Textbreite,
  Rand, Blocksatz, Silbentrennung, Absatz- und Zeichenabstand sowie eigene
  Buchfarben werden pro Buch gespeichert; Theme (auch Sepia), Covergröße,
  Sprache, Vorlesen, Auto-Scroll und Tastenkürzel bleiben global. Ein Buch ohne
  eigenes Profil startet mit den aktuellen globalen Leseeinstellungen. Eigene
  Buchfarben gelten nur für die Lesefläche; die Bedienoberfläche behält das
  Theme. Die gewählte Hintergrundfarbe bleibt erhalten; Text-, Link- und
  Markierungsfarben werden bei zu geringem Kontrast automatisch korrigiert
  (Text mindestens 4,5:1, Markierungen mindestens 3:1; automatische Textfarbe
  strebt 7:1 an). Eine gewählte Textfarbe kann dabei ersetzt werden.
- PDF wird als Text gelesen. Scans ohne Textebene benötigen vorher eine
  Texterkennung. Spalten, Tabellen, Sonderzeichen und Lesereihenfolge können
  abweichen. PDF-, Office-, HTML- und Markdown-Import sind keine originalgetreue
  Seitenansicht. Bilder und Formatierungen können bei der Konvertierung fehlen.
- Kapitelbearbeitung arbeitet mit Klartext. Bestehende Überschriften und
  Inline-Auszeichnungen bleiben möglichst erhalten; neue Absätze sind
  unformatiert. Bei größeren oder ungewöhnlichen Änderungen können
  Formatierung, Links, Bilder oder Sprungmarken in geänderten Absätzen
  teilweise entfallen. Das komplette Original lässt sich separat exportieren.
- Import bis 128 MiB je Datei. Für Archive und Kapitel gelten zusätzliche
  Grenzen. Die Länge ist eine Näherung anhand durch Leerraum getrennter Wörter.
- Die Datenbank enthält die importierten Originale und bei Bedarf zusätzliche
  Lesefassungen. Für Änderungen wird zeitweise weiterer Platz benötigt.
  Pro Datenordner kann auf demselben Windows-Rechner nur eine Instanz ab
  Version 1.0.0 laufen. Beim zweiten Start erscheint ein Hinweis. Eine
  mitgegebene Datei wird dabei nicht importiert. Andere Rechner, ältere
  Versionen und externe Programme beachten diese Sperre nicht.
- Die lokale Bibliothek ist unverschlüsselt. Löschen im Regal entfernt die
  gespeicherten Fassungen sowie Lesestelle, Lesezeichen, Stimme,
  Hörposition, Leseprofil und Bibliotheksdatensatz des Buchs; die Quelldatei
  bleibt bestehen. Bereits gezählte Lesezeit und Wörter bleiben in der globalen
  Statistik erhalten. Vor Updates den Ordner `data` sichern.
- **Buchdetails** speichert Titel, Autor und Beschreibung in der Bibliothek
  und anschließend die Organisation im Profil. Scheitert der zweite Schritt,
  bleiben die Buchdaten gespeichert. Der Reader meldet den Fehler und lässt
  die Bearbeitung geöffnet. Bei reinen Organisationsänderungen bleibt die
  EPUB-Datei unverändert.
- Bibliothek und Organisation: Favorit, Genre, Buchreihe, Bandnummer, Sprache,
  Schlagwörter und Sammlungen werden nur lokal in `state.json` gespeichert,
  nicht in EPUB-Dateien geschrieben und – außer der Sprache – nicht aus
  EPUB-Metadaten befüllt. Genre, Buchreihe und Sprache sind Freitext (maximal 80
  Zeichen, Steuerzeichen werden zu Leerzeichen, getrimmt); Schlagwörter und
  Sammlungsnamen sind maximal 40 Zeichen lang, werden ohne Rücksicht auf
  Groß-/Kleinschreibung entdoppelt und je Buch auf 40 begrenzt. Die
  Sammlungsliste selbst ist nicht begrenzt; eine Sammlung verschwindet daraus,
  sobald kein Buch sie mehr trägt. Die Bandnummer reicht von 0 bis 9999 (0 =
  ohne Nummer; ohne Nummer sortieren nach nummerierten Bänden). Der Lesestatus
  wird nur aus Fortschritt und Öffnungsdaten abgeleitet und ist nicht manuell
  setzbar: **Ungelesen** ohne erstes Öffnen und ohne Fortschritt, **In
  Bearbeitung** nach dem ersten Öffnen oder bei Fortschritt über 0, **Gelesen**
  ab 99,5 % Fortschritt oder nach einem einmaligen Abschluss; „Gelesen“ bleibt
  auch bei späterem erneutem Öffnen erhalten. Filter (Sprache, Status,
  Sammlung, Favoriten), Suche und Sortierung gelten nur für die laufende
  Sitzung und werden nicht gespeichert. Die Suche findet Titel, Autor,
  Buchreihe, Genre, Schlagwörter und Sammlungen, nicht Beschreibung oder
  Sprache. Der Sprachfilter vergleicht ohne Rücksicht auf
  Groß-/Kleinschreibung exakt; alle aktiven Filter wirken zusammen.
- Sprache und Stand älterer Bücher: Beim ersten Regal-Abgleich nach dem Update
  wird die Tabelle `book_language` in `library.sqlite3` angelegt und für jedes
  Buch ohne Eintrag einmalig die gespeicherte Fassung (bearbeitet, sonst
  Original) gelesen; gespeichert wird der getrimmte, kleingeschriebene
  `dc:language`-Wert bis 32 Zeichen oder ein leerer Marker (auch bei nicht
  lesbarem Buch), damit spätere Abgleiche nicht erneut lesen. Eine bereits in
  `state.json` eingetragene Sprache hat Vorrang; Bücher ohne Metadatenangabe
  oder nicht lesbare Bücher erhalten keinen Sprachwert. Es gibt keine Prüfung
  gegen eine ISO-Liste. Unabhängig davon wird ein belegtes positives `last_read`
  aus der SQLite-Tabelle `books` bei bestehenden Büchern aus 0.5.0–0.9.0 als
  bereits erfolgte Öffnung übernommen (`opened = last_read`), sofern noch kein
  `opened` existiert – auch ohne Sprachmetadaten. Dadurch erscheinen solche
  Bücher als **In Bearbeitung** statt **Ungelesen** und widersprechen nicht dem
  angezeigten „Zuletzt gelesen“-Datum. Bücher ohne belegte Öffnung
  (`last_read <= 0`) bleiben **Ungelesen**. Fortschritt, Abschlusszeitpunkt,
  Lesezeit, Wörter und Lesegeschwindigkeit werden für früheres Lesen nicht
  geschätzt. Bücher aus 0.5.0–0.9.0 behalten alle übrigen Daten; Organisation,
  Sammlungen und Statistik beginnen leer, der Fortschritt startet bei 0.
- Statistik: Erfasst werden nur die globalen Summen `reading_seconds` und
  `words_read` sowie je Buch der Fortschritt mit Öffnungs- und
  Abschlusszeitpunkt; es gibt keine Aufschlüsselung nach Tag oder Buch, keinen
  Zurücksetzen-Befehl und keine getrennte Erfassung von Lesen und Vorlesen.
  Die Lesefläche gilt nur als aktiv, wenn das Fenster den Fokus hat, ein Buch
  geöffnet und vollständig geladen ist, die Bibliothek nicht beschäftigt ist
  und kein Overlay offen ist (Kapiteleditor, Einstellungen, Werkzeuge,
  Gehe-zu-Dialog, Notiz, Bildzoom, Bibliotheksfehler, laufender Dialog oder
  geöffnetes Popup/Menü). Bei Fokusverlust, geöffnetem Menü, Editor oder Popup
  zählen weder Zeit noch Wörter; die kapitelinterne Lesestelle wird dabei
  verworfen und beim Zurückkehren nur neu gesetzt, ohne übersprungene Wörter
  nachzuzählen. Jede beliebige Eingabe (auch Mausbewegung) setzt den
  Pausenzeitpunkt. Zwischen zwei aktiven Auswertungen wird Zeit nur bis
  höchstens 120 Sekunden nach dieser letzten Eingabe addiert: Liegt die
  Auswertung später, wird der aktive Teil bis zur Grenze einmalig
  gutgeschrieben (`end = min(now, last_activity + 120 s)`), danach nicht mehr.
  Bruchteile werden in Nanosekunden aufsummiert. Nach einer Lücke über 120
  Sekunden werden bis zur nächsten Eingabe weder Zeit noch Wörter noch
  Fortschritt gewertet; die Lesestelle wird geleert, und die Rückkehr selbst
  zählt keine übersprungenen Wörter, sondern setzt nur den neuen Ausgangspunkt.
  Pausiertes Vorlesen (`Playback::Paused`) gilt ohne manuelle Leseeingabe nicht
  als aktiv. Eine Leseeingabe während der Pause (Taste, Klick oder Mausrad,
  keine reine Mausbewegung) schaltet die Erfassung für die weitere Pause
  wieder frei; die auslösende Eingabe selbst zählt noch keine übersprungenen
  Wörter, ab der folgenden Auswertung laufen Zeit und Wörter wieder. Endet die
  Pause oder wird die Lesefläche inaktiv, wird diese Freischaltung
  zurückgesetzt. Solange das Vorlesen nicht pausiert ist, wird die mitgeführte
  Lesestelle wie beim Lesen erfasst. Wörter werden nur beim Vorwärtsbewegen der
  sichtbaren Lesestelle im aktuellen Kapitel gezählt: `words_between` zählt die
  Leerraum-getrennten Wörter im durchlaufenen Textbereich zwischen alter und
  neuer Stelle über Blockgrenzen hinweg; gleiche oder rückwärtige Bewegungen
  sowie mehr als 500 Wörter in einem Schritt (Suche, Inhalt, Scrollbalken)
  ergeben 0. Auch bei einem verworfenen Sprung wird die neue Stelle als
  Ausgangspunkt übernommen, sodass weiteres Lesen wieder zählt.
  Kapitelwechsel, Öffnen sowie Inaktivität setzen die Lesestelle samt
  Fortschritts-Schärfung zurück; beim ersten aktiven Schritt wird nur der
  Ausgangspunkt gesetzt, nie ab Kapitelanfang neu gezählt. Rückwärtsbewegung
  subtrahiert nichts. Die Lesegeschwindigkeit ist
  `words_read × 60 / reading_seconds`, kaufmännisch gerundet und auf `u32`
  begrenzt; sie wird erst ab 60 Sekunden Lesezeit angezeigt, sonst als „—“; sie
  ist ein Durchschnitt über die gesamte erfasste Zeit und kann von der
  tatsächlichen Lesegeschwindigkeit abweichen. Die Anzeige der Lesezeit lautet
  ab einer Stunde `X Std. Y Min.`, ab einer Minute `X Min.` (Sekunden
  abgeschnitten), sonst `X s`. Der Buchfortschritt wird bei aktiver Lesefläche
  aus der wortgewichteten Position übernommen; ein Kapitelende
  (Kapitelfortschritt 100 %), das ohne vorherige Schärfung der Kapitelansicht
  und mit der sichtbaren Lesestelle am Kapitelanfang gemeldet wird (etwa ein
  kurzes Kapitel, das sofort vollständig hineinpasst), wird nicht übernommen.
  Geschärft wird die Kapitelansicht durch eine Vorwärtsbewegung über 0,0001
  hinaus mit höchstens 35 % Sprung oder durch eine Eingabe (Taste, Klick,
  Mausrad; Mausbewegung allein genügt nicht); ein größerer Vorwärtssprung ohne
  Eingabe schärft nicht. Dadurch kann der gespeicherte Fortschritt bzw. Status
  hinter der Lesestelle zurückbleiben, wenn nur per Suche,
  Inhaltsverzeichnis oder Scrollbalken gesprungen wird. „Abgeschlossene
  Bücher“ zählt Datensätze mit Abschlusszeitpunkt oder Status **Gelesen** einmal
  je Buch.
- Sicherung und Wiederherstellung: Das ZIP ist unverschlüsselt und enthält
  ausschließlich `library.sqlite3` (per `VACUUM INTO` erstellter konsistenter
  Schnappschuss; unkomprimiert abgelegt), `state.json` und optional
  `pronunciation.json` (jeweils deflate-komprimiert). Sprachmodelle unter
  `tts\languages` und fremde Dateien/Ordner im Profil sind nie enthalten.
  Grenzen: Archiv und `library.sqlite3` je 2 GiB, `state.json` und
  `pronunciation.json` je 16 MiB, höchstens 3 Archiveinträge; die Summe der
  entpackten Daten ist entsprechend begrenzt. Die App prüft den freien Platz
  nicht vorab, sondern meldet erst beim Schreiben oder Prüfen einen Fehler.
  Für eine Sicherung wird im Zielordner ein temporärer Arbeitsordner
  (`e-reader-backup-work-*`) mit Schnappschuss und ZIP angelegt und danach
  entfernt; der Zielordner braucht daher ungefähr den doppelten Platz des
  Profils. Für eine Wiederherstellung werden neben dem Datenordner ein
  Staging-Ordner (`e-reader-restore-*`) mit den entpackten Dateien und nach dem
  Tausch der Ordner `e-reader-previous-*` mit den bisherigen Profildateien
  angelegt; dieser Platz muss zusätzlich frei sein. Vor Sicherung und
  Wiederherstellung ältere Versionen schließen. Zum manuellen Kopieren
  auch den aktuellen Reader beenden. Sicherung und Wiederherstellung sind gesperrt,
  solange die Bibliothek beschäftigt ist, eine Speicherung läuft oder ein
  Dialog aktiv ist, sowie bei schreibgeschütztem Datenordner. Die
  Wiederherstellung geht nur vom Regal aus (kein geöffnetes Buch, kein
  Kapiteleditor, kein laufender Öffnungsvorgang). Das Archiv wird vollständig
  geprüft: keine verschlüsselten, doppelten, Verzeichnis- oder Link-Einträge,
  keine anderen Namen; `state.json` muss Version 1 mit gültigen Feldern haben,
  `library.sqlite3` muss Integritäts-, Fremdschlüssel- und Schema-Prüfungen
  bestehen (Tabellen `books`, `files`, optional `book_language`, keine
  Views/Trigger), und `pronunciation.json` muss ladbar sein. Vorhandene
  SQLite-Beidateien (`library.sqlite3-journal`, `-wal`, `-shm`) brechen die
  Wiederherstellung vor jeder Änderung ab und werden nicht automatisch
  gelöscht. Beim Ersetzen werden nur die drei verwalteten Dateien getauscht;
  fremde Dateien und Ordner bleiben unangetastet, nicht reguläre Dateien unter
  den verwalteten Namen brechen vorher ab. Bei erfolgreichem Tausch bleiben
  die bisherigen Profildateien im Ordner `e-reader-previous-*` neben dem
  Datenordner erhalten und werden nicht automatisch gelöscht; erst dann enthält
  dieser Ordner das Vorprofil. Schlägt der Tausch fehl, wird automatisch
  zurückgetauscht. Bleibt der Rücktausch unvollständig, hängt `backup::install`
  am Fehler das strukturierte Feld `recovery_path` mit dem Pfad des
  `e-reader-previous-*`-Ordners an; die App erkennt dieses Feld (nicht den
  Meldungstext), sperrt das Profil (`persist_locked`) und schreibt es nicht mehr
  automatisch. Ein gemeldeter unvollständiger Rücktausch bedeutet, dass
  `e-reader-previous-*` und der Datenordner teilweise vermischt sein können:
  Zuerst den Datenordner, den genannten `e-reader-previous-*`-Ordner und
  etwaige `e-reader-restore-*`-Ordner separat sichern und prüfen, nicht blind
  überschreiben. Fehlt `pronunciation.json` in der Sicherung, wird ein
  vorhandenes Wörterbuch in den vorherigen Ordner verschoben und das
  wiederhergestellte Profil hat keine Regeln. Das Profil wird vollständig
  ersetzt (Einstellungen, Lesepositionen, Lesezeichen, Stimmen, Hörpositionen,
  Leseprofile, Organisation, Sammlungen, Statistik, Ausspracheregeln);
  Sicherungen aus 0.9.0 ohne Wörterbuch und ohne `book_language` werden
  akzeptiert. Für die manuelle Rückkehr nach erfolgreicher Wiederherstellung
  die App schließen und die drei Dateien aus `e-reader-previous-*` zurück in
  den Datenordner kopieren; fremde Dateien und Modelle bleiben dabei an ihrem
  Platz. Bei gemeldetem unvollständigem Rücktausch gilt der vorherige Satz:
  erst sichern und prüfen, nicht blind zurückkopieren.
