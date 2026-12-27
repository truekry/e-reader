# e-reader 0.8.0 – Windows x64

Zwischenversion für das Vorlesen. Enthalten sind automatisches Weiterlesen über
Kapitelgrenzen, Satznavigation, Vorlesen ab angeklickter Stelle oder der
Auswahl, Sprechtempo, Einschlaftimer, Stimme pro Buch und die Hörposition. Die
Funktionen aus 0.7.0 bleiben erhalten.

## Neu in 0.8.0

- **Fortlaufend hören:** Am Kapitelende wird das nächste Kapitel geladen und
  automatisch weiter vorgelesen; am Buchende endet die Wiedergabe. Kapitel ohne
  lesbaren Text werden bis zum nächsten lesbaren Kapitel übersprungen. Ein
  manueller Kapitelwechsel beendet die laufende Wiedergabe wie bisher.
- **Gezielt starten:** Rechtsklick in den Buchtext → **Ab hier vorlesen**
  beginnt beim Satz, der die angeklickte Stelle enthält. Bei aktiver Auswahl
  bietet das Kontextmenü zusätzlich **Auswahl vorlesen** an; gelesen wird nur
  der markierte Text, die Wiedergabe endet am Auswahlende und wechselt nicht
  ins nächste Kapitel.
- **Satznavigation:** In der Kopfzeile wechseln **Vorheriger Satz** und
  **Nächster Satz** die Wiedergabe satzweise, auch im pausierten Zustand. Am
  Kapitelende führt **Nächster Satz** bei fortlaufender Wiedergabe ins nächste
  Kapitel; eine Auswahl endet an ihrem letzten Satz.
- **Sprechtempo:** Unter **Einstellungen → Vorlesen** stellst du das Tempo
  zwischen 0,5× und 2,0× in 0,05-Schritten ein (Standard 1,0×). Die
  Zeitdehnung (WSOLA) lässt die Tonhöhe möglichst unverändert; je nach Stimme
  können Artefakte auftreten. Die Einstellung wird gespeichert
  und gilt ab dem nächsten Wiedergabestart.
- **Einschlaftimer:** Während des Vorlesens öffnet der Knopf **Einschlaftimer**
  eine Auswahl mit 5, 10, 15, 30 und 60 Minuten. Bei laufendem Timer zeigt die
  Kopfzeile die Restzeit als `MM:SS`; im selben Menü lässt er sich abbrechen.
  Nach Ablauf wird die Wiedergabe pausiert und ein Hinweis eingeblendet;
  fortsetzen kannst du sie mit **Fortsetzen**. Der Timer überlebt den
  automatischen Kapitelwechsel und endet beim Stoppen oder einem manuellen
  Kapitelwechsel.
- **Steuerung in schmal und breit:** In der Kopfzeile erscheinen Stopp, Pause
  bzw. Fortsetzen sowie der Einschlaftimer bei ausreichender Breite mit
  Beschriftung, bei schmalem Fenster als Symbole mit Tooltip und zugänglichem
  Namen. Die Satzschaltflächen sind kompakte Symbolknöpfe; alle neuen Texte
  stehen in DE, EN, FR und ES bereit.
- **Stimme pro Buch:** Die wirksame Stimme des geöffneten Buchs ist getrennt von
  der globalen Stimmwahl; die gewählte Buchstimme wird pro Buch gespeichert.
  Öffnest du ein Buch ohne gespeicherte Stimme, wird eine installierte Stimme
  passend zur Buchsprache aus den EPUB-Metadaten nur vorgeschlagen und
  vorausgewählt (`de` → German, `en` → English), nicht automatisch als
  Buchstimme gespeichert; die globale Stimmwahl bleibt unberührt. Eine bereits
  passende aktuelle Stimme bleibt. Bei unbekannter Sprache oder fehlender
  passender Stimme gilt die globale Wahl. Wählst du im geöffneten Buch eine
  andere Stimme, wird sie als Buchstimme gespeichert. Eine gespeicherte, aber
  fehlende Stimme wird nicht stillschweigend ersetzt. Andere Bücher und deren
  Stimmen bleiben unverändert.
- **Hörposition:** Der zuletzt gehörte Satz wird pro Buch gespeichert. Während
  des Vorlesens folgt die Leseposition dem gehörten Satz, solange du nicht
  selbst scrollst oder im Kapitel springst. Bewusstes manuelles Scrollen oder
  ein Sprung im selben Kapitel über Suche oder Lesezeichen hat Vorrang für die
  Leseposition; die Hörposition läuft weiter, und beim Stoppen springt die
  Leseposition dann nicht zum gehörten Satz zurück. Ohne manuelles Scrollen
  oder Sprung bleibt der zuletzt gehörte Satz auch über mehrfaches Speichern
  erhalten. Ein manueller Kapitelwechsel beendet die Wiedergabe. Nach einem
  Neustart öffnet das Buch an der gespeicherten Leseposition; startest du das
  Vorlesen, wird am zuletzt gehörten Satz fortgesetzt, wenn die Leseposition im
  selben Kapitel noch auf denselben Satz zeigt, sonst ab der sichtbaren
  Textstelle.
- **Pocket TTS:** Engine und manuelle Sprachinstallation bleiben unverändert.
  Windows-Systemstimmen wurden als Alternative geprüft und nicht integriert;
  Einzelheiten stehen in
  [docs/WINDOWS-STIMMEN.md](https://github.com/truekry/e-reader/blob/v0.8.0/docs/WINDOWS-STIMMEN.md).

## Sicherung

Vor einem Update alle Instanzen schließen und den bisherigen Programmordner
samt `data`, `portable.flag` und gegebenenfalls `tts/languages` separat sichern.
Ohne `portable.flag` liegt das Profil in `%APPDATA%\e-reader`. Die Bibliothek in
`data\library.sqlite3` und die Einstellungen in `data\state.json` liegen
unverschlüsselt vor; eine Sicherung getrennt vom neuen Programmordner
aufbewahren. In `state.json` stehen Einstellungen, Lesepositionen, Lesezeichen,
Stimme pro Buch und Hörpositionen. Die Ausspracheregeln liegen separat im
Datenordner als `pronunciation.json` (portable: `data\pronunciation.json`). Das
Schema bleibt Version 1; fehlende 0.8-Felder erhalten beim Laden
Standardeinstellungen.

## Update von 0.7.0, 0.6.0 oder 0.5.0

1. Alle Instanzen schließen und die Sicherung anlegen.
2. Das ZIP in einen neuen, beschreibbaren Ordner entpacken. Eine **Kopie** des
   bisherigen Profils als `data` neben die neue EXE legen. `portable.flag`
   beibehalten. Bei Bedarf eigene Sprachmodelle und Stimmen übernehmen.
3. Originalexport, bearbeitete Kapitel, Lesestellen, Einstellungen, Lesezeichen,
   Ausspracheregeln und vorhandene Stimmwahl mit der bisherigen Installation
   vergleichen. Die aktuell geöffnete Stimmwahl bleibt erhalten; Sprechtempo
   startet bei 1,0×.

## Rückkehr zu 0.7.0, 0.6.0 oder 0.5.0

Die 0.8.0-Fassung schließen und die bisherige EXE mit dem unveränderten Profil
starten. Änderungen aus der Testfassung getrennt aufbewahren. Frühere Versionen
kennen die neuen 0.8-Angaben nicht und können sie beim Speichern entfernen
(Sprechtempo, Stimme pro Buch, Hörposition). 0.5.0 kennt noch keine Lesezeichen
und kann beim Speichern neue Lesezeichen entfernen.
