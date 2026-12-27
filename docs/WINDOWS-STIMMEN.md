# Windows-Systemstimmen als Alternative (geprüft, nicht integriert)

Roadmap 0.8.0 sieht eine Prüfung von Windows-Systemstimmen als Alternative zum
lokalen Pocket TTS vor. Ergebnis: **nicht in 0.8.0 integriert.** Engine und
Abhängigkeiten bleiben unverändert; die bestehende Ausgabe über Pocket TTS
bleibt der einzige Vorleseweg.

## Lokale Erhebung

Am 26.12.2026 lokal aus der Registry gelesen (nur Schlüsselnamen und
Sprachkennungen, keine Stimmnamen oder Nutzerdaten):

| Quelle | Tokens | de-DE | en-US |
|---|---:|---:|---:|
| SAPI 5 Desktop (`HKLM\SOFTWARE\Microsoft\Speech\Voices\Tokens`) | 3 | 1 | 2 |
| 32-Bit-Sicht (`WOW6432Node\...\Speech\Voices\Tokens`) | 3 | 1 | 2 |
| OneCore (`HKLM\SOFTWARE\Microsoft\Speech_OneCore\Voices\Tokens`) | 6 | 3 | 3 |

Die 32-Bit-Sicht spiegelt dieselben Desktop-Tokens und zählt nicht doppelt.
Anzahl und Sprachen hängen von der Windows-Installation ab; andere Rechner
können abweichen oder keine passende Stimme haben. Eine Integration oder ein
Hörtest fand nicht statt.

## Überlegungen (nicht verifiziert)

- **Lokal:** SAPI-5- und OneCore-Stimmen sind auf dem System installierte
  Stimmen. Dieser Bestand ist lokal nutzbar; Cloud-Stimmen wurden nicht
  erhoben und sind nicht Teil der Prüfung. Systemstimmen werden nicht
  mitgeliefert.
- **Zugriff:** Desktop-Stimmen laufen über COM (`SpVoice`/SAPI 5), OneCore über
  den Windows-eigenen Weg, dessen Verfügbarkeit je nach Windows-Version
  variiert. Die vorhandenen `windows-sys`-Features decken COM und Speech derzeit
  nicht ab; eine Anbindung bräuchte zusätzliche Features oder COM-Bindings
  sowie eigenen Code und Tests.
- **Tempo:** SAPI regelt das Tempo grob über `Rate` (-10..10), nicht als
  exakten Faktor 0,5..2,0 in 0,05-Schritten. Die Abbildung auf das bestehende
  `speech_rate` wäre daher nur angenähert; eine unveränderte Tonhöhe ist nicht
  zugesichert.
- **Timing und Synchronität:** Die Ausgabe geht direkt an das Standardgerät und
  nicht durch die Pocket-TTS-Pipeline. Satz- und Wortgrenzen liefert nicht jede
  Stimme zuverlässig; Satzhervorhebung, Auswahlwiedergabe und Hörposition
  müssten geschätzt oder über Ereignisse angenähert werden. Ein Abbruch ist
  über SAPI möglich. Latenz und Ereignisfrequenz wurden nicht gemessen.
- **Qualität:** Aussprache, Klang und verfügbare Stimmen unterscheiden sich je
  nach Windows-Installation und Stimme.

## Empfehlung

Für 0.8.0 die gebündelte Pocket-TTS-Ausgabe beibehalten und die Systemstimmen
nicht anbinden. Eine spätere optionale Fallback-Ausgabe nur mit eigener
Abdeckung für fehlende Stimmen, Tempo- und Zeitverhalten sowie Tests; die
Entscheidung bleibt offen.
