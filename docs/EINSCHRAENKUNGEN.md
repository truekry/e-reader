# Grenzen des Readers

- Die Suche findet Text innerhalb eines Absatzes und zeigt bis zu 10.000
  Treffer. Nicht lesbare Kapitel liefern keine Treffer. Bei manuellen
  Kapitelwechseln endet die laufende Sprachausgabe.

- Vorlesen unterstützt die lokalen Varianten `english` und `german`. Die
  Satzgrenzen werden geschätzt. Abkürzungen und sehr lange Sätze können
  unpassende Pausen verursachen. Die tatsächliche Aussprache hängt von der
  Stimme ab. Am Kapitelende wird automatisch vorwärts im nächsten lesbaren
  Kapitel fortgesetzt; am Buchende, bei manuellem Kapitelwechsel, beim Stoppen
  und bei einer Auswahlwiedergabe am Auswahlende endet die Sprachausgabe.
  Kapitel ohne lesbaren Text werden übersprungen. Audioexport, Stimmklonen und
  Windows-Systemstimmen sind nicht integriert.
  Das Sprechtempo (0,5× bis 2,0×) wird beim Start der Wiedergabe angewendet und
  über eine Zeitdehnung (WSOLA) umgesetzt, die die Tonhöhe möglichst
  unverändert lässt; je nach Stimme können Artefakte auftreten. Eine falsch
  einsortierte, technisch kompatible Stimme lässt sich nicht zuverlässig
  erkennen. Die Buchstimme wird pro Buch gespeichert und ist von der globalen
  Stimmwahl getrennt; einen Sprachvorschlag aus den EPUB-Metadaten gibt es nur
  für Deutsch und Englisch und nur, wenn eine passende Stimme installiert ist.
  Er wird nur vorausgewählt und nicht automatisch als Buchstimme gespeichert.
  Eine gespeicherte, aber fehlende Stimme bleibt erhalten und wird gemeldet.
  Die Hörposition wird nur dann zum Fortsetzen genutzt, wenn die Leseposition im
  selben Kapitel noch auf denselben Satz zeigt; sonst beginnt das Vorlesen an
  der sichtbaren Textstelle. Manuelles Scrollen oder ein Sprung im Kapitel hat
  Vorrang für die Leseposition; die Hörposition läuft weiter, und beim Stoppen
  springt die Leseposition nicht zum gehörten Satz zurück. Ohne manuelles
  Scrollen oder Sprung bleibt der zuletzt gehörte Satz auch über mehrfaches
  Speichern erhalten. Der Einschlaftimer zählt die Laufzeit ab Start herunter
  (kein fester Uhrzeitpunkt) und wird nicht über einen Neustart gespeichert.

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
  Automatisches Scrollen gibt es nur in der Scrollansicht (10–300 px/s,
  Standard 40); es pausiert bei geöffnetem Bildzoom oder Fußnotenpopup, bei
  Maus-/Auswahlvorgängen und während des Vorlesens und läuft danach weiter.
  Am Kapitelende wird das nächste Kapitel geladen, am Buchende endet es.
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
  Zum Kopieren alle Instanzen schließen. Gleichzeitiges Bearbeiten desselben
  Buchs in mehreren Instanzen kann Änderungen überschreiben.
- Die lokale Bibliothek ist unverschlüsselt. Löschen im Regal entfernt die
  gespeicherten Fassungen, die Quelldatei bleibt bestehen. Vor Updates den
  Ordner `data` sichern.
