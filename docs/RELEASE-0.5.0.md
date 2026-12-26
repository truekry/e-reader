# e-reader 0.5.0 – Hinweise zur Version

Veröffentlicht am 26.12.2026 als `e-reader-0.5.0-windows-x64.zip` für Windows x64.
Die Einstellungen und Lesepositionen bleiben im bisherigen Schema **1** erhalten.
Für ein Update den bisherigen `data`-Ordner in den neuen Programmordner kopieren
und `portable.flag` beibehalten.

## Neu in 0.5.0

- **Vorlesen mit Pocket TTS:** Lokale englische und deutsche Stimmen werden
  automatisch erkannt. Wiedergabe mit Pause, Fortsetzen und Stopp, Satzmarkierung
  und automatischem Mitführen. Das Kapitel scrollt frühzeitig mit und hält den
  hervorgehobenen Satz nahe der Mitte; manuelles Scrollen pausiert das Mitführen
  bis zum nächsten Start. Kein automatischer Download.
- **Einstellungen:** Sprache, Farbschema (System, Hell, Dunkel, OLED) und frei
  wählbare Hervorhebungsfarbe; installierte Windows-Schriften im Dropdown,
  eingebettetes Serif als Rückfall. Die Covergröße steht nur noch unter
  Einstellungen → Typografie.
- **Vorlesen und Wörterbuch:** Stimmenwahl, Installationsstatus über das
  eingekreiste i, Testfeld mit Wiedergabe, Ausspracheregeln mit sofortiger
  Vorschau. Satz-, Zeilen- und Absatzpausen sind getrennt in Millisekunden
  einstellbar. Trennzeichen wie `***`, `- - -` oder `...` werden als Satzende
  übersprungen.
- **Lautstärke:** Regler in den Vorlesen-Einstellungen sowie als zentrierte
  Einblendung unten rechts im Kapitel (oben Laut, unten Leise).
- **Tastenkürzel:** Übersichtliche Tastenkappen in den Einstellungen. Zusätzlich
  zu den Navigationskürzeln: Strg+R startet das Vorlesen, Strg+P pausiert oder
  setzt fort, Strg+S stoppt, Strg+Pfeil hoch/runter ändert die Lautstärke in
  5-%-Schritten. Alle Kürzel sind frei belegbar.
- **Wörterbuch:** Eingabefelder behalten den Fokus, während sich Hinweise zur
  Eingabe ändern.

## Paket und Voraussetzungen

- Enthalten sind nur der Reader, die unveränderte Pocket-TTS-Engine, Lizenztexte,
  lokale Konfigurationen und Anleitungen. Modelle, Tokenizer und Stimmen sind
  **nicht** enthalten und müssen nach der Anleitung in `tts/languages/README.md`
  ergänzt werden. Vorlesen benötigt AVX2. Lesen und Einstellungen funktionieren
  auch ohne Sprachdateien.
- Eine bestehende 0.4.1-Installation wird nicht überschrieben. Die frühere
  Portable-Fassung bleibt als eigenes Archiv erhalten.

## Bekannte Grenzen

Die ausführlichen maschinellen Prüfergebnisse und die noch subjektiv zu
beurteilenden Punkte stehen in [VOICE-ABNAHME.md](VOICE-ABNAHME.md). Insbesondere
wurden erhöhte Windows-Skalierung, Vollbild und ein streng geblockter
Offline-Netzwerklauf nicht abschließend automatisiert geprüft; dafür wurde keine
Firewallregel geändert.
