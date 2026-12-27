# e-reader – Roadmap von 0.5.0 bis 1.0.0

Ausgangspunkt ist die portable Windows-Version 0.5.0 mit lokalem Vorlesen über Pocket TTS. **Priorität 1 umfasst ausschließlich Volltextsuche, Lesezeichen und Vollbild.** Die Nummern in Klammern beziehen sich auf die ursprüngliche Funktionsliste. Die Zwischenversionen sind Empfehlungen für einzeln prüfbare Schritte.

Die Punkte 6 (persönliche Textmarkierungen und Notizen) und 11 (Wortbedeutungen und Übersetzungen) entfallen vollständig. Als einziges Wörterbuch bleibt das bestehende Aussprachewörterbuch für die Vorlesefunktion erhalten. Suchtreffer und vorgelesene Sätze werden weiterhin vorübergehend hervorgehoben. Die Textauswahl zum Kopieren ist für 0.7.0 vorgesehen. Die Oberfläche unterstützt weiterhin Deutsch, Englisch, Französisch und Spanisch.

## Releaseplan

| Version | Schwerpunkt | Inhalt |
|---|---|---|
| **0.6.0** | Lesen und Navigation | Volltextsuche, Lesezeichen, Vollbild |
| **0.7.0** | Textinteraktion | Textauswahl, Kopieren, Kontextmenü erweitern, Vorlesevorschau auf 120 Zeichen begrenzen, einheitliches Zahnrad für Einstellungen |
| **0.8.0** | Vorlesen 2.0 | Kapitelwechsel, Geschwindigkeit, Satznavigation, Einschlaftimer, Hörposition |
| **0.9.0** | Lesekomfort | Seitenmodus, Doppelseiten, Navigationsverlauf, Lesefortschritt, Restlesezeit, Typografie |
| **0.10.0** | Bibliothek | Sammlungen, Favoriten, Buchreihen, Lesestatus, Datensicherung |
| **1.0.0** | Stabilisierung | Barrierefreiheit, Kompatibilität, Performance und Fehlerbehebungen |

## 0.6.0 – Priorität 1: Suche, Lesezeichen und Vollbild

Stand: **0.6.0** (Zwischenversion). Häkchen in den Alpha-Abschnitten kennzeichnen die Umsetzung. Volle Abnahme erst bei 1.0 RC; offene Punkte sind dort geführt.
Vorheriges Protokoll (0.6.0-alpha.3): [Prüfprotokoll](docs/TESTPROTOKOLL-0.6.0-alpha.3.md) · 0.6.0-rc.1: [Prüfprotokoll](docs/TESTPROTOKOLL-0.6.0-rc.1.md) · [Update und Rückkehr](docs/RELEASE-0.6.0.md)

### 0.6.0-alpha.1 – Bedienung und Vollbild (4)

- [x] Im geöffneten Buch öffnet ein Rechtsklick auf die Lesefläche ein gemeinsames Kontextmenü mit **Suche** und **Lesezeichen**. Die beiden Befehle werden in den nächsten Schritten angebunden.
- [x] Den **Vollbild**-Knopf in der oberen Menüleiste genau zwischen **Vorlesen** und **Einstellungen** platzieren. Die Reihenfolge bleibt auch bei laufender Wiedergabe, fehlender Stimme und schmalem Fenster erhalten.
- [x] Knopf und `F11` schalten zwischen Vollbild und der vorherigen Fensteransicht um. Im Vollbild die Leisten ausblenden und am oberen Bildschirmrand wieder einblenden. Bei offenem Suchdialog bleibt die Menüleiste sichtbar.
- [x] `Esc` schließt zuerst das vorderste Menü oder den Dialog, danach das Vollbild. Fenstergröße und Maximierungszustand wiederherstellen.
- [x] Neue Befehle in die frei belegbaren Tastenkürzel samt Konfliktprüfung aufnehmen. Bestehende Belegungen bei einem Update erhalten.

Alle Menüs, Dialoge, Tooltips, Tastenkürzelbeschreibungen, Status- und Fehlermeldungen über die vorhandenen Sprachdateien bereitstellen. Vorgeschlagene Menütexte:

| Deutsch | Englisch | Französisch | Spanisch |
|---|---|---|---|
| Suche | Search | Rechercher | Buscar |
| Lesezeichen | Bookmarks | Signets | Marcadores |
| Springen | Go to | Aller à | Ir a |
| Umbenennen | Rename | Renommer | Cambiar nombre |
| Löschen | Delete | Supprimer | Eliminar |
| Vollbild | Full screen | Plein écran | Pantalla completa |

### 0.6.0-alpha.2 – Volltextsuche (1)

- [x] `Strg + F` und **Rechtsklick → Suche** öffnen denselben kleinen Dialog, der von der oberen Menüleiste nach unten ausklappt. Der Fokus liegt sofort im Suchfeld. Erneutes Öffnen aktiviert das vorhandene Feld.
- [x] Standardmäßig im gesamten Buch suchen, einschließlich der bearbeiteten Lesefassung. Optional auf das aktuelle Kapitel einschränken. Optionen für ganze Wörter und Groß-/Kleinschreibung anbieten.
- [x] Im Dialog Suchfeld, Trefferzähler (z. B. `3 von 17`), zwei Pfeilknöpfe und Schließen anzeigen. Eine ausklappbare Trefferliste zeigt Kapitel und kurzen Textausschnitt.
- [x] **← / `Umschalt + F3`** springt zum vorherigen, **→ / `F3`** zum nächsten Treffer, auch über Kapitelgrenzen hinweg. Am Ende wieder zum ersten Treffer wechseln und umgekehrt. Die Pfeiltasten der Tastatur bleiben im Eingabefeld für den Cursor verfügbar.
- [x] Aktiven Treffer sichtbar machen und vorübergehend hervorheben. Bei leerem Suchfeld oder null Treffern die Navigation deaktivieren und die Leseposition beibehalten.
- [x] `Esc` oder Schließen entfernt die Trefferanzeige und gibt den Fokus an den Buchtext zurück. Die zuletzt angesprungene Stelle bleibt sichtbar.

**Abnahme:** In einem mehrkapiteligen Buch per Maus und Tastatur vorwärts und rückwärts suchen. Umlaute, wiederholte Begriffe, leere Eingabe, fehlende Treffer, schnelle Eingabe und Buchwechsel während der Suche prüfen. Große Bücher dürfen die Bedienung nicht blockieren.

### 0.6.0-alpha.3 – Lesezeichen (2)

- [x] `Strg + B` oder **Rechtsklick → Lesezeichen** setzt unmittelbar ein Lesezeichen an der aktuellen Leseposition. Als Bezugspunkt dient die erste sichtbare Textstelle, unabhängig von der Mausposition.
- [x] Analog zur Suche klappt unter der Menüleiste ein kleiner Dialog auf. Er bestätigt das gesetzte Lesezeichen und bietet einen optionalen Namen an. Ohne Eingabe bleibt das Lesezeichen mit Kapitelname und kurzem Textauszug gespeichert.
- [x] Im Seitenbereich **Inhalt** die Untertabs **Inhaltsverzeichnis** und **Lesezeichen** anbieten. Lesezeichen des aktuellen Buchs in Lesereihenfolge anzeigen.
- [x] **Doppelklick** auf einen Eintrag springt direkt zur gespeicherten Stelle. **Rechtsklick** öffnet **Springen**, **Umbenennen** und **Löschen**. Löschen erfordert eine Bestätigung.
- [x] Lesezeichen dauerhaft pro Buch speichern. Die vorhandene Positionslogik für Kapitel, Textblock und Zeichenposition nutzen. Nach Kapiteländerungen nicht mehr eindeutig auffindbare Stellen kenntlich machen.

**Abnahme:** Mehrere Lesezeichen in verschiedenen Kapiteln setzen, umbenennen, anspringen und einzeln löschen. Nach Neustart, Buchwechsel, Änderung von Schrift und Fensterbreite sowie Kapitelbearbeitung prüfen. Die Lesezeichen anderer Bücher bleiben unverändert.

### 0.6.0-rc.1 → 0.6.0 – Gemeinsame Freigabe

- [x] Update mit einer Kopie einer vorhandenen 0.5.0-Bibliothek prüfen. Originale, bearbeitete Fassungen, Lesepositionen, Einstellungen und Ausspracheregeln erhalten. Datensicherung und Rückkehr zur vorherigen Version dokumentieren.
- [ ] Alle drei Funktionen in DE, EN, FR und ES mit Maus und Tastatur prüfen, auch bei schmalem Fenster, hoher Windows-Skalierung und im Vollbild. Erledigt: gezielter Windows-UIA-Test für Suche und Lesezeichen nach Neustart in DE, EN, FR und ES zweimal bestanden; F11 normal und maximiert bestanden; 100–200 % in egui simuliert, beide realen Monitore 100 %, keine Änderung an Windows. Offen für 1.0 RC: vollständige Maus- und Tastaturabnahme bei echter hoher DPI für alle vier Sprachen.
- [x] Suche und Lesezeichen bei aktiver und pausierter Sprachausgabe testen. Das automatische Mitführen darf einen bewussten Sprung nicht rückgängig machen. Abgenommen mit der echten mitgelieferten Engine und verifiziertem Modell `english`/`alba`, stumm bei App-Lautstärke 0: Such- und Lesezeichensprung je während aktiv sowie pausiert plus Fortsetzen stabil (12 bzw. 15 s); kein Hörtest.
- [x] Automatisierte Tests für Trefferreihenfolge, Positionsspeicherung, Tastenkonflikte und vollständige Sprachdateien ergänzen. Windows-Probelauf und bekannte Grenzen dokumentieren.

## 0.7.0 – Textinteraktion (3)

Stand: **0.7.0** (Zwischenversion). Häkchen kennzeichnen die Umsetzung. Volle Abnahme erst bei 1.0 RC; offene Prüfungen stehen im Prüfprotokoll.
Prüfprotokoll: [Prüfprotokoll 0.7.0](docs/TESTPROTOKOLL-0.7.0.md) · [Release 0.7.0](docs/RELEASE-0.7.0.md)

- [x] **Text auswählen:** Mit der Maus über Zeilen und Absätze hinweg auswählen. Doppelklick wählt ein Wort, Dreifachklick einen Absatz.
- [x] **Kontextmenü erweitern:** Bei aktiver Auswahl **Kopieren** anbieten. Rechtsklick in die Auswahl erhält diese. **Suche** und **Lesezeichen** bleiben erreichbar.
- [x] **Kopieren:** `Strg + C` und der Menüeintrag übernehmen denselben Klartext in die Zwischenablage. `Esc` hebt die Auswahl auf.
- [x] **Vorlesevorschau begrenzen:** In **Einstellungen → Vorlesen → Vorschau** den Testsatz auf höchstens 120 Zeichen begrenzen, auch beim Einfügen. Umlaute zählen dabei als ein Zeichen und nicht als mehrere Bytes.
- [x] **Einstellungen einheitlich öffnen:** Überall, wo **Aa** die Einstellungen öffnet, durch ein einheitliches Zahnradsymbol ersetzen, insbesondere in der Menüleiste im Buch, in der schmalen Bibliotheksansicht und an weiteren Vorkommen. Tooltips und zugängliche Namen in DE, EN, FR und ES bereitstellen.

**Abnahme:** Mehrere Absätze mit Umlauten und Links kopieren. Absatzumbrüche erhalten, reine Bildschirmumbrüche auslassen. Nach erneutem Öffnen des Buchs ist die Auswahl aufgehoben. In der Vorlesevorschau mehr als 120 Zeichen eintippen und mit Umlauten und eingefügtem Text prüfen, dass höchstens 120 Zeichen angenommen werden. Zahnrad statt **Aa** an allen Einstiegspunkten in DE, EN, FR und ES mit Tooltip und zugänglichem Namen prüfen.

## 0.8.0 – Vorlesen 2.0 (5)

Stand: **0.8.0** (Zwischenversion). Häkchen kennzeichnen die Umsetzung. Volle Abnahme erst bei 1.0 RC; offene Prüfungen stehen im Prüfprotokoll.
Prüfprotokoll: [Prüfprotokoll 0.8.0](docs/TESTPROTOKOLL-0.8.0.md) · [Release 0.8.0](docs/RELEASE-0.8.0.md) · [Windows-Stimmen](docs/WINDOWS-STIMMEN.md)

- [x] **Fortlaufend hören:** Am Kapitelende automatisch weiterlesen, am Buchende stoppen. Nach einem Neustart am zuletzt gehörten Satz fortsetzen.
- [x] **Gezielt starten:** Vorheriger und nächster Satz, ab angeklickter Stelle vorlesen oder ausschließlich die Auswahl aus 0.7.0 wiedergeben.
- [x] **Wiedergabe steuern:** Sprechtempo möglichst ohne Tonhöhenänderung einstellen. Einschlaftimer mit Anzeige der Restzeit, Abbrechen und anschließendem Fortsetzen anbieten.
- [x] **Stimmen verwalten:** Stimme pro Buch speichern, anhand der Buchsprache eine passende installierte Stimme vorschlagen und Windows-Systemstimmen als Alternative prüfen.

**Abnahme:** Zwei Kapitelübergänge ohne Eingriff hören, per Timer pausieren und nach Neustart fortsetzen. Bei einer Auswahl endet die Wiedergabe am Auswahlende. Satzanzeige und Ton bleiben bei Tempoänderungen synchron.

## 0.9.0 – Lesekomfort (7–9, 13–19, 23)

Stand: **0.9.0** (Zwischenversion). Häkchen kennzeichnen die Umsetzung. Volle Abnahme erst bei 1.0 RC; offene Prüfungen stehen im Prüfprotokoll.
Prüfprotokoll: [Prüfprotokoll 0.9.0](docs/TESTPROTOKOLL-0.9.0.md) · [Release 0.9.0](docs/RELEASE-0.9.0.md)

- [x] **Lesemodi:** Scrollansicht beibehalten, Einzel- und Doppelseiten ergänzen. Per Mausrad, Pfeiltasten oder Klick auf den Seitenrand blättern. Kapitelübergreifendes und automatisches Scrollen mit einstellbarem Tempo anbieten.
- [x] **Navigation:** Nach Sprüngen über Suche, Inhaltsverzeichnis, Fußnoten und Lesezeichen zurück und vorwärts navigieren. Rückkehr zur letzten regulären Lesestelle ermöglichen. `Strg + G` öffnet „Gehe zu“ für Kapitel und Prozentposition.
- [x] **Fortschritt:** Kapitel nach Textmenge gewichten. Kapitelnummer, Prozentwert sowie verbleibende Lese- und Hörzeit für Kapitel und Buch anzeigen. Sprünge über den Fortschrittsbalken ermöglichen.
- [x] **Typografie und Profile:** Blocksatz, Silbentrennung, Absatz- und Zeichenabstände, Sepia sowie eigene Text- und Hintergrundfarben ergänzen. Leseprofile pro Buch speichern.
- [x] **Buchdarstellung:** Bilder vergrößern, Fußnoten im Popup öffnen und die Darstellung von Tabellen, CSS, eingebetteten Schriften und SVG verbessern.

**Abnahme:** Lesemodus, Schrift und Fensterbreite wechseln, ohne die Textstelle zu verlieren. Nach mehreren Sprüngen zur Ausgangsstelle zurückkehren. Fortschritt an einem Buch mit stark unterschiedlich langen Kapiteln prüfen.

## 0.10.0 – Bibliothek (10, 12, 20)

Stand: **0.10.0** (Zwischenversion). Häkchen kennzeichnen die Umsetzung. Volle Abnahme erst bei 1.0 RC; offene Prüfungen stehen im Prüfprotokoll.
Prüfprotokoll: [Prüfprotokoll 0.10.0](docs/TESTPROTOKOLL-0.10.0.md) · [Release 0.10.0](docs/RELEASE-0.10.0.md)

- [x] **Sicherung:** Originale, bearbeitete Fassungen, Lesepositionen, Lesezeichen, Einstellungen und Aussprachewörterbuch gemeinsam lokal sichern und wiederherstellen.
- [x] **Organisation:** Favoriten, Sammlungen, Genres, Schlagwörter und Buchreihen mit Bandnummern verwalten.
- [x] **Lesestatus:** Ungelesen, in Bearbeitung und gelesen unterscheiden. Nach Autor, Sprache und Status filtern, zuletzt gelesene Bücher und Fortschritt auf dem Cover anzeigen.
- [x] **Statistik:** Lesezeit, Wörter pro Minute und abgeschlossene Bücher lokal erfassen. Pausen aus der Lesezeit ausnehmen.

**Abnahme:** Eine Sicherung in ein frisches Profil einspielen. Anschließend Reihenfolge einer Buchreihe, Filter, Fortschritt, persönliche Daten und bearbeitete Kapitel mit dem Ausgangsprofil vergleichen.

## Optionale Punkte zur Entscheidung bis 1.0

Die folgenden Vorschläge aus dem Vergleich sind keine Freigabebedingungen. Ob sie in die jeweilige Version aufgenommen werden, bleibt offen.

| Meilenstein | Optionale Ergänzungen |
|---|---|
| 0.8.0 | Weitere Vorlesesprachen und Audioexport (28, 29) |
| 0.9.0 | Mehrere Bücher in Tabs (21), originalgetreue PDF-Ansicht, DRM-freie MOBI-, AZW3- und FB2-Dateien, CBZ/CBR, EPUB mit festem Layout, Texterkennung für Scans und abschaltbare Umblätteranimationen (24–26, 31–33) |
| 0.10.0 | Synchronisierung zwischen PCs, OPDS-Kataloge, lizenzierte Leihbuchsysteme und Buchshop (27, 30, 34, 35). Lokale Nutzung ohne Konto erhalten. |

## 1.0.0 – Stabilisierung und Freigabe (22)

Stand: **1.0.0-rc.1** (Vorabversion). [Prüfprotokoll](docs/TESTPROTOKOLL-1.0.0-rc.1.md) · [Versionshinweise, Sicherung und Update](docs/RELEASE-1.0.0-rc.1.md)

Änderungen gegenüber den Zwischenversionen: Auto-Scroll wird im Kapitel geschaltet; Vorlesen beendet es und der Temporegler wechselt zur Lautstärke. Unter **Typografie** lässt sich der automatische Kapitelwechsel abschalten. Im Regal ersetzt die Autorensuche den separaten Autorfilter und die Autorensortierung. Statistik, Sicherung und Wiederherstellung haben eigene Knöpfe, die Einstellungen ein Zahnrad.

Geprüft sind die Übernahme der Profile aus 0.5.0 bis 0.10.0, beide Speicherorte, die vier Oberflächensprachen und der Betrieb ohne Sprachmodelle. Offen bleiben die Bedienung bei echter hoher Windows-Skalierung und die Hörtests mit Screenreader und Vorlesestimmen. Die beiden Monitore am Testrechner laufen mit 100 %.

- [ ] **Barrierefreiheit:** Fokusführung, vollständige Tastaturbedienung und Windows-Screenreader für Regal, Lesefenster, Dialoge und Vorlesen prüfen. Gefundene Barrieren beheben.
- [ ] **Kompatibilität:** Updates ab 0.5.0, portable Installation, verschiedene Bildschirmgrößen, Windows-Skalierungen und alle vier Oberflächensprachen testen.
- [ ] **Offene Abnahme aus 0.6.0:** Vollständige Maus- und Tastaturabnahme von Suche, Lesezeichen und Vollbild in DE, EN, FR und ES bei echter hoher DPI, auch bei schmalem Fenster und im Vollbild (0.6.0 nur gezielt per UIA, F11 und in egui simulierten 100–200 % geprüft).
- [x] **Performance:** Startzeit, Speicherbedarf, Volltextsuche, Seitenwechsel und Vorlesen mit großen Büchern prüfen. Engpässe und reproduzierbare Fehler beheben.
- [ ] **Vorlesen – gelegentlich vorgelesenes Anführungszeichen:** Besonders die wörtliche Zeichenfolge `" ...` (gerades doppeltes Anführungszeichen, Leerzeichen, drei Punkte) untersuchen und beheben. Mit echter Sprachausgabe bei direkter Rede, Ellipsen und Auswahl testen; Buchtext, Markierung, Abstände und normale Satzzeichen müssen erhalten bleiben.
- [x] **Einschlaftimer – Am Kapitelende stoppen:** Option „Am Kapitelende stoppen“ ergänzen: vor dem automatischen Kapitelwechsel pausieren, bewusstes Fortsetzen am nächsten Kapitel, Abbrechen, korrektes Verhalten am Buchende und bei reiner Auswahl sowie Timeranzeige in DE, EN, FR und ES.
- [ ] **Freigabekandidat:** Abnahmeszenarien von 0.6.0 bis 0.10.0 mit frischem und bestehendem Profil wiederholen. Lesefunktionen auch ohne installierte Sprachmodelle prüfen.
- [ ] **Release:** Nach erfolgreicher Abnahme Windows-Paket, Versionshinweise, Update- und Sicherungsanleitung sowie bekannte Einschränkungen veröffentlichen.
