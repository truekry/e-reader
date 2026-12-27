# Systemvoraussetzungen — e-reader

## Betriebssystem und Architektur

| Merkmal | Anforderung |
|---|---|
| Betriebssystem | Windows 10 x64 (Version 1809 oder neuer) oder Windows 11 x64 |
| Architektur | x64 (64-Bit-Prozessor); kein ARM64-, x86- oder Linux-Build in dieser Version |
| Getestete Plattform | Windows 10 Home 22H2, Build 19045.7943, x64 |
| Rechte | Normale Benutzerrechte; keine Administratorrechte, keine Elevation (UAC) |
| Installation | Keine. Das ZIP wird entpackt und `e-reader.exe` direkt gestartet |
| Laufzeitabhängigkeiten | Keine Rust-, .NET-, WebView2- oder Visual-C++-Installer-Abhängigkeit; die EXE ist eigenständig (MSVC-Runtime ist statisch eingebunden) |
| Datenträger | Platz für das entpackte Programm, importierte Originale, Lesefassungen und temporäre Schreibvorgänge |

## Grafik

- **OpenGL-fähiger Grafikkartentreiber erforderlich.** Die Oberfläche nutzt
  `eframe`/`egui` mit dem `glow`-Backend (OpenGL). Ohne nutzbaren OpenGL-Kontext
  (z. B. manche Remotedesktop-Sitzungen, Server-VMs oder VM-Gäste ohne
  3D-Beschleunigung) startet das Fenster nicht.
- Getestet mit einer NVIDIA GeForce RTX 2070 SUPER (Treiber 32.0.16.1714) auf
  Windows 10. Andere GPUs, virtuelle Maschinen und Remotedesktop wurden nicht
  geprüft.
- Die Skalierung des Displays wird über logische Punkte berücksichtigt.
  100 %, 125 %, 150 %, 175 % und 200 % wurden in egui simuliert; auf realen
  Windows-Monitoren wurde nur mit 100 % (96 DPI) getestet. Mehrere Monitore
  sowie hohe Windows-DPI sind noch nicht abgenommen.

## Anzeige und Bedienung

- Empfohlene Fenstergröße ab 1000 × 720 logischen Punkten (Startgröße); die
  minimale Fenstergröße beträgt 360 × 420 Punkte. Bei schmalen Fenstern wird die
  Inhaltsleiste eingeblendet statt angedockt.
- Tastatur und Maus werden vorausgesetzt; die Bedienung ist auch per Tastatur
  möglich. Touch, Stift, Screenreader und Sprachsteuerung wurden nicht
  geprüft (AccessKit ist in eframe aktiviert, ein echter Screenreader mit
  NVDA/Narrator ist aber noch nicht abgenommen).

## Netzwerk und Offline-Betrieb

- Lesen funktioniert offline. Externe Bilder und Links aus Büchern werden nicht abgerufen.
- Vorlesen benötigt einen x86-64-v3-Prozessor mit AVX2, ein Audiogerät und lokale
  Sprachdateien (etwa 220 MB pro Sprache plus Stimmen). Die Anleitung steht
  im ZIP unter `tts\languages\README.md`. Die CPU-Engine kommuniziert über
  `127.0.0.1`. Die Modellübersicht öffnet sich auf Wunsch im Browser.
- Keine Firewall-, Proxy- oder Zertifikatskonfiguration nötig.

## Schreibrechte und Speicherort

- Ohne `portable.flag`: Schreibrecht auf
  `%APPDATA%\e-reader\` (bzw. `%USERPROFILE%\AppData\Roaming\e-reader\`).
- Mit `portable.flag` neben `e-reader.exe`: Schreibrecht auf den Unterordner
  `data\` im Programmordner. Bei Schreibschutz steht die Bibliothek nicht
  vollständig zur Verfügung. Einstellungen und Lesestände gelten dann nur
  für die Sitzung.
- Getestet wurde der portable Betrieb aus einem Pfad mit Leerzeichen und
  Umlauten (`dist\Test Ordner Übung\e-reader.exe`) sowie der Normalbetrieb mit
  umgeleitetem `APPDATA`/`USERPROFILE` (simuliertes frisches Profil). Ein
  echtes, neu angelegtes Windows-Benutzerprofil wurde nicht geprüft.

## Nicht vorausgesetzt

- Kein Microsoft Store, kein Konto, keine Bibliotheksverwaltung, keine
  Internetverbindung, kein installiertes Rust oder Visual Studio.
- Vor dem Löschen des Programmordners die Bibliothek sichern.
