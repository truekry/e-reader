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
  festes Layout, keine eingebetteten Schriften und kein vollständiges CSS.
  Lokale PNG- und JPEG-Bilder werden unterstützt, maximal 24 pro Kapitel.
  Externe Ressourcen werden nicht abgerufen. DRM, MOBI und AZW werden nicht unterstützt.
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
