# e-reader 0.10.0 – Windows x64

Zwischenversion für die Bibliothek. Enthalten sind lokale Sicherung und
Wiederherstellung, Favoriten, Genres, Buchreihen mit Bandnummer, Schlagwörter,
Sammlungen, Filter, Lesestatus und eine lokale Lesestatistik. Die Funktionen
aus 0.9.0 bleiben erhalten.

## Neu in 0.10.0

- **Regal-Menü:** In der Kopfzeile des Regals öffnet der Knopf **⋯**
  (**Weitere Aktionen**) das Menü mit **Statistik**, **Bibliothek sichern** und
  **Sicherung wiederherstellen**. Während laufender Import-, Speicher- oder
  Sicherungsvorgänge sind die Befehle gesperrt; ein schreibgeschützter
  Datenordner meldet dies wie bisher.
- **Organisation über die Buchdetails:** Rechtsklick auf ein Buch →
  **Buchdetails** zeigt jetzt zusätzlich den Abschnitt **Organisation** mit
  **Favorit**, **Genre**, **Buchreihe** und **Band**, **Sprache**,
  **Schlagwörter (durch Komma getrennt)** und **Sammlungen**. Bekannte
  Sammlungen lassen sich ankreuzen, neue über **Neue Sammlung** und
  **Hinzufügen** anlegen. **Organisation speichern** übernimmt die Angaben;
  Lesefortschritt, Öffnungs- und Abschlusszeiten bleiben unverändert. Die
  Detailansicht zeigt außerdem Status und Prozentwert, Sprache sowie Buchreihe
  mit Bandnummer und Genre. **Band** 0 bedeutet „ohne Nummer“.
- **Filter und Suche:** Über der Buchliste filtern **Autor**, **Sprache**,
  **Status** (**Ungelesen**, **In Bearbeitung**, **Gelesen**), **Sammlung** und
  die Auswahl **Favoriten**; mehrere Filter wirken zusammen, **Filter
  zurücksetzen** hebt sie auf. Die Suche berücksichtigt zusätzlich Buchreihe,
  Genre, Schlagwörter und Sammlungen. Als Sortierung kommen **Buchreihe**
  (Reihen alphabetisch, Bände numerisch, Bücher ohne Reihe am Ende) und
  **Zuletzt gelesen** hinzu.
- **Lesestatus, Fortschritt und Cover:** Der Status wird aus dem Fortschritt
  abgeleitet: **Ungelesen** ohne Öffnen und ohne Fortschritt, **In Bearbeitung**
  nach dem ersten Öffnen oder mit Fortschritt. Ab 99,5 % gilt ein Buch dauerhaft
  als gelesen. Cover zeigen einen Favoritenstern, einen Fortschrittsbalken und
  darunter Prozentwert und Datum der letzten Nutzung.
- **Statistik:** **⋯ → Statistik** zeigt **Lesezeit**, **Lesegeschwindigkeit**
  in Wörter/Min. und **Abgeschlossene Bücher**. Gezählt wird nur, wenn das
  Fenster aktiv ist und die Lesefläche frei ist, also nicht bei geöffneten
  Dialogen, Menüs, Einstellungen, Kapiteleditor oder Bildzoom. Jede Eingabe hält
  die Zählung höchstens 120 Sekunden lang am Laufen; danach endet sie, und der
  bis zur Grenze liegende aktive Teil wird noch mitgezählt. Erst eine neue
  Eingabe startet die Zählung wieder; die Wörter des übersprungenen Abschnitts
  werden dabei nicht nachgezählt. Pausiertes Vorlesen ohne eigene Leseeingabe
  zählt nicht; wer während der Pause bewusst weiterliest, bringt die Zählung
  wieder in Gang. Wörter werden nur beim Vorwärtslesen bis höchstens 500 Wörter
  pro Schritt gezählt; Sprünge über Suche, Inhalt oder Scrollbalken,
  Rückwärtsbewegungen und ein Kapitelwechsel zählen nicht und werden nicht ab
  Kapitelanfang neu aufsummiert. Die Geschwindigkeit ist ein gerundeter
  Durchschnitt und erscheint erst ab einer Minute Lesezeit. Einzelheiten und
  Grenzen stehen in
  [docs/EINSCHRAENKUNGEN.md](https://github.com/truekry/e-reader/blob/v0.10.0/docs/EINSCHRAENKUNGEN.md).
- **Sprache und ältere Bücher:** Neue Importe lesen die Buchsprache aus den
  EPUB-Metadaten. Bei Büchern aus 0.5.0–0.9.0 wird sie einmalig beim
  Regal-Abgleich ohne Neuimport nachgetragen; eine bereits eingetragene Sprache
  hat Vorrang. Bücher ohne Metadatenangabe oder nicht lesbare Bücher bleiben
  ohne Spracheintrag. Ein in der Bibliothek vorhandenes Datum „Zuletzt gelesen“
  wird als frühere Öffnung übernommen, auch ohne Sprachmetadaten; solche Bücher
  starten als **In Bearbeitung** statt **Ungelesen**. Nie geöffnete Bücher
  bleiben **Ungelesen**. Fortschritt, Lesezeit, Wörter, Lesegeschwindigkeit und
  Abschluss werden für früheres Lesen nicht geschätzt. Organisation, Sammlungen
  und Statistik starten für ältere Bücher leer (kein Favorit, keine Sammlung);
  Titel, Originale, bearbeitete Fassungen, Lesestellen, Lesezeichen,
  Einstellungen, Stimmen, Leseprofile und Ausspracheregeln bleiben erhalten.
- **Vorlesen und Darstellung:** Unverändert aus 0.9.0. Sprachmodelle und
  Stimmen werden weiterhin **nie** mit dem ZIP gebündelt.

## Sichern und Wiederherstellen

1. Vorher **alle anderen Instanzen** schließen und ausreichend freien Platz
   prüfen. Eine Sicherung legt im gewählten Zielordner einen temporären
   Arbeitsordner und das ZIP an und braucht dort grob den doppelten Platz des
   Profils; eine Wiederherstellung braucht neben dem Datenordner Platz für die
   entpackten Dateien und das bisherige Profil. Die App prüft den freien Platz
   nicht vorab. Die Sicherung außerhalb des Profilordners aufbewahren, am besten
   auf einem anderen Laufwerk.
2. **⋯ → Bibliothek sichern** wählt einen Zielordner und schreibt dort
   `e-reader-backup-<PID>-<…>.zip`. Der aktuelle Zustand wird vorher
   gespeichert; der Datenordner muss beschreibbar sein.
3. Das unverschlüsselte ZIP enthält ausschließlich `library.sqlite3` (einen
   konsistenten SQLite-Schnappschuss mit Originalen, bearbeiteten Fassungen,
   Metadaten und Covern), `state.json` (alle Einstellungen, Leseprofile,
   Lesepositionen, Lesezeichen, Stimmen, Hörpositionen, Organisation,
   Sammlungen und Statistik) und – falls vorhanden – `pronunciation.json` mit
   den eigenen und bearbeiteten Ausspracheregeln. Sprachmodelle und Stimmen
   unter `tts\languages` sowie fremde Dateien und Ordner im Profil sind **nicht**
   enthalten.
4. **⋯ → Sicherung wiederherstellen** ist nur vom Regal aus möglich; ein
   geöffnetes Buch, ein Kapiteleditor oder ein laufender Öffnungsvorgang muss
   vorher geschlossen werden (sonst erscheint „Zum Wiederherstellen zuerst zur
   Bibliothek zurückkehren.“). Nach der Auswahl des ZIP folgt eine
   Bestätigung: Das aktuelle Profil wird vollständig durch die Sicherung
   ersetzt. Vor der Aktivierung wird das Archiv in einen frischen Ordner neben
   dem Datenordner entpackt und vollständig geprüft; ungültige, fremde,
   verschlüsselte oder zu große Einträge werden abgelehnt.
5. Beim Ersetzen werden nur die verwalteten Profildateien getauscht. Fremde
   Dateien und Ordner (etwa `tts`) bleiben unangetastet. Nach erfolgreichem
   Tausch enthält der Ordner `e-reader-previous-<…>` neben dem Datenordner das
   Vorprofil; er wird nicht automatisch gelöscht. Enthält das ZIP kein
   `pronunciation.json`, wird das bisherige Wörterbuch in diesen vorherigen
   Ordner verschoben und das wiederhergestellte Profil hat keine
   Ausspracheregeln. Schlägt der Tausch fehl, versucht die App die
   ursprünglichen Dateien zurückzubewegen. Bleibt der Rücktausch unvollständig,
   meldet die App dies mit dem Pfad des betroffenen
   `e-reader-previous-<…>`-Ordners, sperrt das Profil und schreibt es nicht
   mehr automatisch. Dann zuerst den Datenordner, den genannten
   `e-reader-previous-<…>`-Ordner und etwaige `e-reader-restore-<…>`-Ordner
   separat sichern und prüfen; nichts blind überschreiben.
6. Nach Erfolg lädt die App den wiederhergestellten Zustand neu (Sprache,
   Theme, Regal, Wörterbuch) und meldet „Bibliothek wiederhergestellt.“ bzw.
   beim Sichern „Bibliothek gesichert.“
7. **Manuelle Rückkehr (nach erfolgreicher Wiederherstellung):**
   `e-reader-previous-<…>` enthält das Vorprofil. App schließen, im Datenordner
   die aktuellen `library.sqlite3`, `state.json` und gegebenenfalls
   `pronunciation.json` beiseitelegen und die gleichnamigen Dateien aus
   `e-reader-previous-<…>` zurückkopieren; fremde Dateien und Sprachmodelle
   bleiben an ihrem Platz. Danach die App starten. Den
   `e-reader-previous-<…>`-Ordner erst löschen, wenn die Rückkehr geprüft ist.
   Bei gemeldetem unvollständigem Rücktausch nicht blind zurückkopieren, sondern
   zuerst die betroffenen Ordner separat sichern und prüfen. Die Größenlimits
   stehen in
   [docs/EINSCHRAENKUNGEN.md](https://github.com/truekry/e-reader/blob/v0.10.0/docs/EINSCHRAENKUNGEN.md).

## Update von 0.9.0, 0.8.0, 0.7.0, 0.6.0 oder 0.5.0

1. Alle Instanzen schließen. Frühere Fassungen (0.5.0–0.9.0) haben noch kein
   Sicherungsmenü: dort den bisherigen Programmordner samt `data`,
   `portable.flag` und gegebenenfalls `tts\languages` getrennt sichern.
2. Das ZIP in einen neuen, beschreibbaren Ordner entpacken. Eine **Kopie** des
   bisherigen Profils als `data` neben die neue EXE legen. `portable.flag`
   beibehalten. Eigene Sprachmodelle und Stimmen unter `tts\languages` sind
   nicht im ZIP enthalten und werden bei Bedarf separat übernommen.
3. Originalexport, bearbeitete Kapitel, Lesestellen, Einstellungen,
   Lesezeichen, Ausspracheregeln, Stimmwahl und Leseprofile mit der bisherigen
   Installation vergleichen. Bestehende Bücher werden nicht neu importiert:
   Sprache wird einmalig aus den EPUB-Metadaten ergänzt, wenn kein eigener
   Eintrag vorliegt. Ein vorhandenes „Zuletzt gelesen“-Datum gilt als frühere
   Öffnung (**In Bearbeitung**); nie geöffnete Bücher bleiben **Ungelesen**.
   Organisation, Sammlungen und Statistik starten leer; Fortschritt, Lesezeit,
   Wörter, Lesegeschwindigkeit und Abschluss werden für früheres Lesen nicht
   geschätzt.
4. Ein Profil aus 0.9.0 kann ohne Umbau übernommen werden. Ein ZIP aus einer
   manuellen Sicherung älterer Fassungen lässt sich in 0.10.0 nur
   wiederherstellen, wenn es ausschließlich `library.sqlite3`, `state.json`
   und gegebenenfalls `pronunciation.json` enthält; weitere Einträge werden
   abgelehnt.

## Rückkehr zu 0.9.0, 0.8.0, 0.7.0, 0.6.0 oder 0.5.0

Die 0.10.0-Fassung schließen und die bisherige EXE mit dem unveränderten oder
aus der Sicherung bzw. (nach erfolgreicher Wiederherstellung) aus
`e-reader-previous-<…>` zurückkopierten Profil starten;
Änderungen aus der Testfassung getrennt aufbewahren. Frühere Versionen kennen
die 0.10-Angaben in `state.json` nicht (Favoriten, Organisation, Sammlungen,
Lesestatus-Fortschritt und Statistik) und können sie beim Speichern entfernen;
die Tabelle `book_language` in `library.sqlite3` bleibt ungenutzt. Vor der
Rückkehr deshalb das 0.10-Profil einschließlich `data` sichern.
`pronunciation.json` und eigene Sprachmodelle bleiben von der Rückkehr
unberührt. 0.5.0 kennt zusätzlich keine Lesezeichen und Leseprofile; ältere
Fassungen können neue Angaben entsprechend verwerfen.
