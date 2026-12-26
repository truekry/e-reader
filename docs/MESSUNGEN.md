# Messungen — e-reader 0.1.0 (Windows x64)

Stand: 25.12.2026. Alle Werte wurden auf dem unten beschriebenen Testrechner
mit dem finalen Release-Paket gemessen. Was nicht gemessen wurde, steht
ausdrücklich unter „Grenzen der Messung“. Die Paketmaße beziehen sich auf den
finalen Build (25.12.2026, inklusive Farbschema-Wechsel-Fix, entfernter
Kapitelende-Schaltflächen, Pfeiltasten-Scrollen und Programm-Icon in der
Startansicht); die Start-/Speicherwerte der ersten Paketierung
(08:40 Uhr) sind unten als frühere Messung gekennzeichnet, die
Nachmessung am finalen Paket steht im Abschnitt „Nachmessung finaler Stand“.

## Messumgebung

| Merkmal | Wert |
|---|---|
| Betriebssystem | Windows 10 Home 22H2, Version 10.0.19045.7943, x64 |
| CPU | Intel Core i7-8700K, 6 Kerne / 12 Threads, 3,70 GHz |
| Arbeitsspeicher | 32 GB (34.293.264.384 Bytes) |
| Grafik | NVIDIA GeForce RTX 2070 SUPER, Treiber 32.0.16.1714 (OpenGL über `glow`) |
| Anzeige | 2560 × 1440, Skalierung 100 % (96 DPI) |
| Toolchain | Rust 1.99.1 (`x86_64-pc-windows-msvc`), Windows PowerShell 5.1, Python 3.13.5 |
| Release-Profil | `opt-level = "s"`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = true` (aus `Cargo.toml`) |
| Paket | `dist/e-reader-0.1.0-windows-x64.zip`, gebaut mit `packaging/package.ps1` |

## Paketmaße

| Größe | Bytes | lesbar |
|---|---:|---:|
| ZIP `e-reader-0.1.0-windows-x64.zip` | 7.661.997 | 7,31 MiB |
| Entpackt (Ordner `e-reader-0.1.0-windows-x64/`, 20 Dateien) | 15.948.267 | 15,21 MiB |
| `e-reader.exe` | 11.014.144 | 10,50 MiB |
| Schriften (8 TTF + `OFL.txt`) | 4.844.273 | 4,62 MiB |
| Oberflächen-Kataloge (4 JSON) | 15.914 | 15,5 KiB |
| Symbol `assets/icon/e-reader.ico` | 27.227 | 26,6 KiB |
| Doku im Paket (`README.md`, `LICENSES.md`, 2 Docs) | 46.469 | 45,4 KiB |
| `portable.flag` | 240 | 240 B |

- ZIP-SHA-256: `ead47e59eeb1e5c6eac7ab4a60b724630ab482edd46f314e773b49ac67463330`
- Das ZIP enthält 20 Einträge unter dem Oberordner
  `e-reader-0.1.0-windows-x64/` (geprüft mit Python `zipfile`: gültige
  CRC-Prüfsummen, durchgehend `/` als Pfadtrenner). Reproduzierbar: alle
  Einträge tragen denselben festen Zeitstempel (2020-01-01).
- `cargo metadata --locked --filter-platform x86_64-pc-windows-msvc` listet
  189 transitive Drittanbieter-Crates (im gebauten EXE statisch verlinkt,
  Aufstellung in `LICENSES.md`). Der Großteil entfällt auf die
  egui/eframe/winit/windows-sys-Kette; eigene Abhängigkeiten des Projekts:
  eframe/egui, image (nur png+jpeg), quick-xml, rfd, serde/serde_json, sha2,
  zip, windows-sys, winresource (Build).

## Startzeit

**Methode:** `packaging/check-startup.ps1`. Ein PowerShell-Prozess startet
`e-reader.exe` per `System.Diagnostics.Process.Start` mit umgeleitetem
`USERPROFILE`/`APPDATA`/`LOCALAPPDATA` (simuliertes frisches Profil) und
`ProcessStartInfo.WorkingDirectory` = entpacktes Paket in einem Pfad mit
Leerzeichen und Umlauten (`Test Ordner Übung`). `Process.Start` gibt den
Prozess zurück (Startzeit = „Prozess erzeugt“); danach wird alle 25 ms
`MainWindowHandle` abgefragt, bis das Hauptfenster existiert
(„Fenster sichtbar“). Die Werte schließen die Startkosten von PowerShell/.NET
mit ein (wenige Millisekunden).

| Fall | Start → Prozess erzeugt | Start → Hauptfenster vorhanden |
|---|---|---|
| Startansicht (ohne Buch, 2 Läufe) | 253–255 ms | 286–307 ms |
| mit `epub2_nested.epub` als Argument (6 Läufe: 3 × ohne/mit `portable.flag`) | 251–270 ms (erster Lauf nach dem Build: 314 ms) | 282–308 ms (erster Lauf: 358 ms) |
| mit `epub3_two_ids.epub` als Argument (2 Läufe) | 257–263 ms | 290–308 ms |
| aus dem entpackten ZIP in neuem Ordner, mit `epub2_nested.epub` (4 Läufe, davon einer mit kaltem Dateicache) | 251–367 ms | 299–412 ms |

Die obigen Werte stammen aus der ersten Paketierung (08:40 Uhr). Die
Nachmessung des finalen Pakets mit `the-stars-revolt.epub` liegt bei
251–269 ms (Prozess) bzw. 290–314 ms (Hauptfenster), siehe Abschnitt
„Nachmessung finaler Stand“.

**Bewertung:** Der Start liegt bei etwa 0,25–0,36 s bis zum vorhandenen
Fenster; ein Kaltstart (erster Lauf nach dem Build, Dateicaches kalt) war
~0,36 s. Die Zeit bis zum **ersten gezeichneten Frame** und bis zur
Interaktivität wurde nicht separat gemessen (dafür gibt es im Paket keinen
Messhaken; `MainWindowHandle` erscheint bei der Fenstererzeugung, der erste
Frame folgt im selben Ereignisloop innerhalb der nächsten ~16 ms).

## Speicherbedarf

**Methode:** `WorkingSet64`, `PeakWorkingSet64` und `PrivateMemorySize64` des
Prozesses nach 4 Sekunden Laufzeit (Startansicht bzw. geöffnetes Testbuch),
gemessen mit `Process.Refresh()` in `packaging/check-startup.ps1`. Das Buch
wurde als Argument übergeben und war beim Messzeitpunkt geladen (die
gespeicherte Position in `state.json` bestätigt das geladene Kapitel). 15
Threads, 381–392 Handles.

| Fall | Working Set | Privat (Commit) | Läufe |
|---|---|---|---|
| Startansicht, kein Buch | 134,7–134,8 MB (128,5–128,6 MiB) | 126,4–127,1 MB (120,5–121,3 MiB) | 2 |
| `epub2_nested.epub` (3 Kapitel, 1 Kapitel geladen) | 141,45–141,65 MB (134,9–135,1 MiB) | 135,9–137,6 MB (129,6–131,3 MiB) | 6 |
| `epub3_two_ids.epub` (1 Kapitel, 2 lokale Bilder geladen) | 141,91–141,94 MB (135,3–135,4 MiB) | 138,4–139,2 MB (132,0–132,7 MiB) | 2 |
| `epub2_nested.epub` aus dem entpackten ZIP | 141,5–146,5 MB (134,9–139,7 MiB) | 135,9–142,3 MB (129,6–135,7 MiB) | 4 |

**Bewertung:** Der Grundverbrauch (~128 MiB Working Set) wird von
eframe/winit, dem OpenGL-Treiberkontext und den eingebetteten Schriften
bestimmt; ein geöffnetes Testbuch erhöht den Working Set um ca. 6–7 MiB.
Die beiden zusätzlichen lokalen Bilder ändern den Wert praktisch nicht
(< 0,5 MiB). Die Testbücher sind klein (Kapitel wenige KiB, Bilder 64×40 bzw.
8×8 Pixel). Speicherbedarf und Startzeit mit großen Büchern (z. B. mehrere
MiB XHTML, 24 Bilder mit bis zu 8 Megapixeln) wurden **nicht** gemessen.

## Offline-Verhalten (Stichprobe)

Mit geöffnetem `epub3_two_ids.epub` (enthält ein externes Bild und einen
externen Link auf `https://example.org/`) über 5 Sekunden Laufzeit:

- `Get-NetTCPConnection -OwningProcess <pid>`: 0 Verbindungen.
- `Get-NetUDPEndpoint -OwningProcess <pid>`: 0 Endpunkte.
- Geladene Module: ausschließlich Windows-Systembibliotheken (u. a.
  `opengl32.dll`, `glu32.dll`, `gdi32.dll`, `dwmapi.dll`, `d3d11.dll`,
  `dxgi.dll`, `winmm.dll` sowie die von Windows mitgelieferten
  `vcruntime140.dll`, `msvcp_win.dll`, `ucrtbase.dll`); keine
  Rust-Toolchain-DLLs.

Das ist eine Stichprobe mit Boardmitteln, kein Paketmitschnitt und keine
Firewall-Isolation. Details siehe `TESTPROTOKOLL.md`.

## Nachmessung finaler Stand (25.12.2026)

Finales Paket `dist/e-reader-0.1.0-windows-x64` (EXE 11.014.144 Bytes, ZIP
7.661.997 Bytes, SHA-256
`ead47e59eeb1e5c6eac7ab4a60b724630ab482edd46f314e773b49ac67463330`), geprüft
mit `packaging/check-startup.ps1 -PackageDir dist\e-reader-0.1.0-windows-x64 -Book the-stars-revolt.epub`
(Paket in `Test Ordner Übung` mit Leerzeichen/Umlaut kopiert, simuliertes
frisches Profil über umgeleitete `USERPROFILE`/`APPDATA`/`LOCALAPPDATA`):

| Fall | Prozess erzeugt | Hauptfenster vorhanden | Working Set nach 4 s | Privat | Exit |
|---|---:|---:|---:|---:|---:|
| ohne `portable.flag`, Buch `the-stars-revolt.epub` | 269 ms | 314 ms | 145.551.360 B (138,8 MiB) | 145.879.040 B (139,1 MiB) | 0 |
| mit `portable.flag`, Buch `the-stars-revolt.epub` | 251 ms | 290 ms | 145.461.248 B (138,7 MiB) | 145.268.736 B (138,5 MiB) | 0 |

Beide Läufe: 15 Threads, 381 Handles, `state.json` 535 Bytes (Schema 1) mit
Leseposition `chapter = CoverPage.html`, `block = 0`, `char_offset = 0`; ohne
Marker unter `<APPDATA>\e-reader\state.json`, mit Marker unter
`<Paketordner>\data\state.json`. Das reale Testbuch hat 259.674 Bytes, 7
Spine-Kapitel (Cover mit `linear="no"`, Titel, Inhaltsseite, 4 Kapitel) und
ein Cover-JPEG; beim Start wird nur das erste Kapitel (Cover) geladen.

Eigene Kurzmessung des finalen Release-Builds (warmer Dateicache, 3 Läufe je
Fall, Zeit bis `MainWindowHandle` erscheint, `WorkingSet64`/`PrivateMemorySize64`
nach 4 s, `APPDATA`/`USERPROFILE` auf leere Temp-Ordner umgeleitet):

| Fall | Zeit bis Fensterhandle | Working Set | Privat |
|---|---:|---:|---:|
| Startansicht, kein Buch | 25–29 ms (erster Lauf 393 ms) | 120,2–120,3 MB | 120,6–121,6 MB |
| `the-stars-revolt.epub` als Argument | 19–31 ms | 131,0–131,1 MB | 138,4–139,5 MB |

Die Werte schwanken je nach Messmethode und Dateicache; die Working-Set-Werte
der `check-startup.ps1`-Messung liegen wegen des kopierten Paketordners und
des zusätzlich geladenen Buchs etwas höher (138,6–139,0 MiB).

## Grenzen der Messung

- Nur ein Rechner, eine Windows-Version (Windows 10 22H2, Build 19045.7943),
  eine Auflösung/Skalierung (2560 × 1440 bei 100 %). Andere DPI-Skalierungen,
  Windows 11, ARM64, VMs und Remotedesktop wurden nicht gemessen.
- Das Profil war simuliert frisch (umgeleitete Umgebungsvariablen), kein
  echtes neu angelegtes Windows-Benutzerprofil.
- Keine Messung mit großen oder bildlastigen Büchern, keine Langzeitmessung
  (Speicherwachstum über viele Kapitel), kein Vergleich mit anderen Readern.
- Die Startzeit ist die Zeit bis zum Prozess-/Fensterobjekt, nicht bis zum
  ersten Frame; die Speicherwerte sind Momentaufnahmen nach 4 s.
