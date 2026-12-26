# Testprotokoll — e-reader 0.1.0

Stand: 25.12.2026 (finaler Stand). Dieses Protokoll
trennt ausdrücklich zwischen **bestandenen**, **fehlgeschlagenen** und **nicht
ausgeführten** Prüfungen. Die automatisierten Ergebnisse in Abschnitt 2 und die
Paketdaten in Abschnitt 5 beziehen sich auf den finalen Stand (inklusive
Koordinator-Fix für den Farbschema-Wechsel, TOC-Aktivmarkierung, Entfernung
der Kapitelende-Schaltflächen auf Nutzerwunsch, Scrollen mit den Pfeiltasten
Hoch/Runter und Programm-Icon in der Startansicht). Die interaktiven
GUI-Prüfungen des Koordinators mit dem
realen Testbuch `the-stars-revolt.epub` und den Fixtures stehen in Abschnitt 5a;
sie ersetzen keine menschliche Sichtprüfung.

## 1. Testumgebung

| Merkmal | Wert |
|---|---|
| Betriebssystem | Windows 10 Home 22H2, 10.0.19045.7943, x64 |
| CPU / RAM | Intel Core i7-8700K (6C/12T), 32 GB |
| Grafik | NVIDIA GeForce RTX 2070 SUPER, Treiber 32.0.16.1714 |
| Anzeige | 2560 × 1440, Skalierung **100 %** (96 DPI) |
| Werkzeuge | Rust 1.99.1, Windows PowerShell 5.1, Python 3.13.5 |
| Arbeitsverzeichnis | `D:\Tools\e-reader` (kein Git-Repository) |

## 2. Automatisierte Prüfungen

| Prüfung | Befehl | Ergebnis |
|---|---|---|
| Formatierung der eigenen Dateien | `rustfmt --edition 2021 --check tests\common\mod.rs tests\fixtures.rs tests\epub_index.rs tests\reader_pipeline.rs tests\i18n_settings.rs` | **bestanden** (keine Abweichung) |
| Formatierung gesamt | `cargo fmt --all -- --check` | **bestanden** (Exit-Code 0; der Koordinator hat `cargo fmt --all` auf seine Dateien angewandt) |
| Clippy | `cargo clippy --locked --all-targets -- -D warnings` | **bestanden** (Exit-Code 0, 0 Warnungen) |
| Tests | `cargo test --locked` | **bestanden**: 185 Tests, 0 fehlgeschlagen, 0 ignoriert (Exit-Code 0) |
| Release-Build | `cargo build --locked --release` | **bestanden** (Exit-Code 0; EXE 11.014.144 Bytes) |
| Testbücher erzeugen/prüfen | `python tests\fixtures\generate_fixtures.py` | **bestanden**: 10 Dateien gültig, Zielsätze/Eigenschaften geprüft; erneuter Lauf byte-identisch (gleiche SHA-256) |

Testsuiten im Einzelnen (letzter Lauf 25.12.2026, `cargo test --locked`, Exit-Code 0):

| Suite | Art | Bestanden | Fehlgeschlagen | Nicht ausgeführt |
|---|---|---:|---:|---:|
| `src/lib.rs` (Unit-Tests) | epub 22, model 7, platform 16, reader 43, sample 1, settings 16, ui 24, app (Koordinator) 1 | 130 | 0 | 0 |
| `tests/epub_index.rs` | Integration: Archiv öffnen, Index, TOC, Kapitel, Ressourcen, Fehler, Grenzen | 15 | 0 | 0 |
| `tests/fixtures.rs` | Integration: Struktur der Testbücher, Zielsätze, Bilder | 13 | 0 | 0 |
| `tests/i18n_settings.rs` | Integration: Sprachen/Kataloge/Fallback, Einstellungen/Speicherung | 15 | 0 | 0 |
| `tests/reader_pipeline.rs` | Integration: Sprungziele → Anker → Satz, Parser, `ReaderView`-Datenfluss | 12 | 0 | 0 |
| `src/main.rs`, Doc-Tests | – | 0 | 0 | 0 |

Abgedeckte-Fixture-Hinweise:

- `encrypted.epub` wird in `tests/epub_index.rs::encrypted_book_is_rejected_as_unsupported_drm`
  und in `tests/reader_pipeline.rs::all_fixture_chapters_parse_consistently`
  ausdrücklich als `ErrorKind::UnsupportedDrm` erwartet und ist **nicht** Teil
  der „alle Fixtures lesbar“-Liste.
- Keines der Testbücher verwendet `linear="no"`-Spine-Einträge; das von
  Subagent 1 ergänzte Verhalten für solche Einträge wird durch die Fixtures
  nicht berührt (weder zugesichert noch ausgeschlossen).
- `bomb.epub` deklariert 40 MiB für `OEBPS/text/big.xhtml` (Archiv selbst
  ~41 KiB) und wird mit `LimitExceeded` inkl. `limit`-Parameter abgelehnt.
- `invalid_image.epub` bleibt lesbar; das kaputte PNG wird als
  `InvalidImage`/nicht dekodierbar behandelt, das fehlende Bild als
  `InvalidImage`; beide erscheinen im Reader als Alternativtext.

## 3. Abnahmekriterien (Bauplan Abschnitt 6)

| Kriterium | Nachweis | Status |
|---|---|---|
| **EPUB 2**: NCX mit Unterkapiteln öffnet richtigen Abschnitt; Kapitelwechsel folgt Spine trotz übersprungenem NCX-Kapitel | Automatisiert: `epub2_nested_index_toc_spine_and_id`, `epub2_ncx_targets_reach_expected_sentences` (Anker `unterkapitel` → `Heading(2)`, Satz `EPUB2-ZIELSATZ-UNTERKAPITEL`), `epub2_spine_next_reaches_chapter_skipped_by_ncx` (Spine 0→1→2, Kapitel 2 fehlt im NCX, Satz `EPUB2-ZIELSATZ-KAPITEL-2-NUR-SPINE`), `reader_view_saved_position_keeps_sentence_at_top`. GUI-Screenshots `02`/`03` (frühere Serie): Klick auf „Kapitel 3 – Schluss“ zeigt Kapitel 3 mit `EPUB2-ZIELSATZ-KAPITEL-3`, aktiver Eintrag markiert. Koordinator im finalen Release-Build: Aufklappen von „Kapitel 1 – Anfang“, Klick auf „Unterkapitel“ (Zielüberschrift und `EPUB2-ZIELSATZ-UNTERKAPITEL` sichtbar, Eintrag aktiv); Wechsel zu Kapitel 2 (im NCX übersprungen) über den Pfeil „›“ in der Kopfzeile zeigt `EPUB2-ZIELSATZ-KAPITEL-2-NUR-SPINE`; im Kapiteltext gibt es keine Kapitelende-Schaltflächen mehr (`koordination/k11`, `k12`; Test `chapter_end_renders_no_buttons_or_labels`). | **bestanden** (automatisiert + interaktive Screenshot-Prüfung) |
| **EPUB 3**: zwei Einträge auf verschiedene IDs derselben Datei, beide Sprünge erreichen erwarteten Satz | Automatisiert: `epub3_two_ids_nav_points_to_two_fragments_in_one_file`, `epub3_two_ids_in_same_file_reach_different_blocks_and_sentences` (Anker A/B/Ende in verschiedenen Blöcken; Text zwischen A und B enthält nur Satz A, zwischen B und Ende nur Satz B), `reader_view_anchor_lookup_and_target_position` (Sprungziel A wird oberster sichtbarer Block; Ziel B nahe Kapitelende bleibt sichtbar). GUI-Screenshots `11`–`13` (frühere Serie) und Koordinator `k08`–`k10`: Kapitel mit Abschnitt A/B/Ende, `EPUB3-ZIELSATZ-A/B/ENDE` sichtbar; Klicks auf „Abschnitt A“, „Abschnitt B“ und (nach Aufklappen) „Ende“ springen jeweils zum erwarteten Satz, der angeklickte Eintrag ist aktiv. | **bestanden** (automatisiert + interaktive Screenshot-Prüfung) |
| **Ohne Inhaltsverzeichnis**: kein leerer Seitenbereich, alle Kapitel vorwärts und rückwärts erreichbar | Automatisiert: `no_toc_book_has_three_spine_chapters_and_no_toc` (kein TOC, 3 Spine-Kapitel, Sätze 1–3 lesbar); `all_fixture_chapters_parse_consistently`. GUI-Screenshots `09`/`10`: kein „Inhalt“-Button, keine Leiste, kein leerer Rand; Klick auf „Next chapter“ führt zu Kapitel 2 (`NOTOC-ZIELSATZ-2`). | **bestanden** (automatisiert); GUI-Klick nur für Schritt 1→2 per Screenshot belegt, 2→3 und rückwärts nur automatisiert |
| **Umbruch**: Schriftgröße 20→32, Leiste einklappen, Fenster verkleinern – vorher oben sichtbarer Satz bleibt im Blick | Automatisiert (Subagent 2, headless egui): `reader::view::tests::same_sentence_stays_at_top_after_font_column_and_window_changes`, `mid_paragraph_line_is_restored_after_reflow`, `theme_and_font_change_preserve_position_and_update_colors`, `invalidate_layout_rebuilds_colours_and_keeps_position` – bestanden. Eigene Layout-Datenfluss-Tests: `reader_view_*`. Interaktive GUI-Prüfung mit realem Testbuch: Schrift 20→31 pt, Serif→Sans, Hell/Dunkel, Leiste einklappen, Fenster 1000→600 pt; derselbe Satz („It was a slower pace of life: …“) blieb oben sichtbar (Screenshots `koordination/k16`–`k18`, Abschnitt 5a). | **bestanden** (automatisiert + interaktive Screenshot-Prüfung; keine menschliche Sichtprüfung) |
| **Sprachen**: EN, DE, FR, ES; unbekannte Sprache → Englisch; fehlender französischer Schlüssel → englischer Text | Automatisiert: `tests/i18n_settings.rs` (`language_preference_and_system_language_resolution`, `four_catalogs_produce_distinct_interface_languages`, `catalogs_share_the_same_non_empty_key_set`, `translations_substitute_placeholders_and_errors`, `missing_single_key_falls_back_to_english_then_to_the_key`), Unit-Tests `platform` (16). GUI: Deutsch, Englisch, Französisch und Spanisch im Einstellungsfenster und in der Kopfzeile/Seitenleiste per Screenshot geprüft (Buchtext unverändert; `koordination/k06`, `k07`, Abschnitt 5a). | **bestanden** (automatisiert + interaktive Screenshot-Prüfung) |
| **Systemfarben**: Hell/Dunkel wechseln, Systemmodus folgt, manuelle Auswahl bleibt; Fokus, Links und aktive Kapitel erkennbar | Automatisiert: Palette-/Theme-Tests in `platform`, `ui`, `reader`. Screenshots: Systemmodus auf dem Prüfrechner dunkel (`01`–`05`), manuelle Wahl „Hell“ (`06`) bleibt erhalten; aktiver TOC-Eintrag hervorgehoben (`02`/`03`), externer Link farbig unterstrichen (`13`). Koordinator: `AppsUseLightTheme` im laufenden Systemmodus 0→1→0 umgeschaltet (Registry-Wert anschließend wiederhergestellt); Oberfläche und Lesetext folgten jeweils, Lesestelle blieb (Screenshots `koordination/k03`, `k04`). Manuell Hell/Dunkel/System ebenso geprüft (`k05`). Dabei gefundener Fehler (Text verschwand nach Systemwechsel) wurde behoben, siehe Abschnitt 5a. | **bestanden** (automatisiert + interaktive Screenshot-Prüfung; keine menschliche Sichtprüfung) |
| **Portabilität**: Paket und Buch verschieben, erneut starten, Buch öffnen – Einstellungen und Lesestelle bleiben; bei Schreibschutz weiter lesbar | Automatisiert: `tests/i18n_settings.rs` (portable/nicht-portable Pfade, atomarer Save/Load-Roundtrip, Neustart-Simulation, verschobener Ordner mit Leerzeichen/Umlauten, Laufzeit-Speicherfehler → In-Memory, schreibgeschützter Ordner), Unit-Tests `settings` (16). Release: `packaging/check-startup.ps1` bestanden (siehe Abschnitt 5): Start aus `Test Ordner Übung`, Zustand in `data\state.json` (mit `portable.flag`) bzw. `<APPDATA>\e-reader\state.json` (ohne), Leseposition unter der Buch-SHA-256 gespeichert. Koordinator: Neustart mit demselben Profil (ohne `portable.flag`) stellte hellen Modus, Sans 29 pt, eingeklappte Leiste und die Lesestelle (Kapitel „One“, Block 11) wieder her; finales Paket aus `Test Ordner Übung` mit realem Buch in beiden Modi gestartet (Abschnitt 5a). | **bestanden** (automatisiert + Startprüfung + Neustart mit sichtbarer Lesestelle); schreibgeschützter Ordner in der echten GUI **nicht ausgeführt** |
| **Fehlerfälle**: defektes ZIP, fehlendes Kapitel, ungültiges Bild, schnelles Öffnen zweier Bücher – kein Absturz, keine Vermischung | Automatisiert: `corrupt_archive_is_rejected_typed`, `plain_text_file_is_not_an_epub`, `missing_chapter_opens_but_chapter_two_fails_typed`, `missing_container_is_rejected_typed`, `encrypted_book_is_rejected_as_unsupported_drm`, `invalid_image_book_is_readable_and_reports_missing_image`, `zip_bomb_is_rejected_with_limit_error`, `nonexistent_file_maps_to_file_not_found`; Reader: `parse_chapter`-Tests mit kaputtem XHTML, `reader_pipeline` (Bildfehler). GUI: `corrupt.epub` zeigt die Fehlerseite mit „Erneut versuchen“/„Andere EPUB-Datei öffnen“ (`koordination/k15`); `invalid_image.epub` bleibt lesbar und zeigt Alternativtexte (`k14`). | **teilweise**: Fehlerfälle automatisiert und Fehlerseite/ungültiges Bild im GUI bestanden; **schnelles Öffnen zweier Bücher** (Wechsel während des Ladens) und ein fehlgeschlagener Buchwechsel mit erhaltenem Altbuch wurden nicht interaktiv durchgespielt (nur Codepfad + Sequenznummern; ältere Ergebnisse werden verworfen) |
| **Offlinebetrieb**: externe Bild- und Linkziele lösen keine automatischen Netzwerkzugriffe aus | Automatisiert: Parser-Tests (externe Bilder → `src = None` mit Alt-Text, externe Links nur `LinkTarget::External`, kein Öffnen), `epub3_two_ids_local_images_and_missing_resource` (Archivzugriff auf `https://…` → `InvalidImage`), `epub3_parsing_covers_formatting_lists_quotes_links_and_images`. Stichprobe: bei geöffnetem `epub3_two_ids.epub` 5 s lang 0 TCP-Verbindungen, 0 UDP-Endpunkte (`Get-NetTCPConnection`/`Get-NetUDPEndpoint -OwningProcess`). | **bestanden** (Code-Tests + Stichprobe); Paketmitschnitt/Firewall-Isolation **nicht ausgeführt** |
| **Release**: ZIP in neuen Ordner entpacken, EXE ohne Rust-Installation starten; Windows-Version, Architektur, Paketgröße, Messbedingungen, Einschränkungen dokumentiert | `packaging/package.ps1` bestanden; ZIP mit `Expand-Archive` in neuen Ordner entpackt und mit `packaging/check-startup.ps1 -PackageDir …` gestartet (bestanden); `docs/MESSUNGEN.md`, `docs/EINSCHRAENKUNGEN.md`, `docs/SYSTEMVORAUSSETZUNGEN.md`, `README.md` (4 Sprachen im ZIP) vorhanden. Modulliste des laufenden Prozesses: nur Windows-System-DLLs, keine Rust-Toolchain-DLLs. | **bestanden**; ein Rechner **ohne** installiertes Rust wurde nicht getestet (Rust ist auf dem Prüfrechner installiert; die EXE lädt keine Rust-DLLs) |

## 4. Testbücher und reproduzierbare Prüfschritte

`tests/fixtures/generate_fixtures.py` (nur Python-Standardbibliothek, feste
ZIP-Zeitstempel, `mimetype` unkomprimiert zuerst) erzeugt:

| Datei | Inhalt | Zielsätze |
|---|---|---|
| `epub2_nested.epub` | EPUB 2, NCX mit verschachteltem `navPoint` (`#unterkapitel`), Spine `ch1, ch2, ch3`, NCX überspringt Kapitel 2 | `EPUB2-ZIELSATZ-KAPITEL-1`, `EPUB2-ZIELSATZ-KAPITEL-2-NUR-SPINE`, `EPUB2-ZIELSATZ-KAPITEL-3`, `EPUB2-ZIELSATZ-UNTERKAPITEL` |
| `epub3_two_ids.epub` | EPUB 3, Nav mit `#abschnitt-a`, `#abschnitt-b` und verschachteltem `#ende` in derselben XHTML-Datei; `em`/`strong`/Listen/Zitat; lokales PNG (64×40), JPEG (8×8); externes Bild und Link `https://example.org/` | `EPUB3-ZIELSATZ-A`, `EPUB3-ZIELSATZ-B`, `EPUB3-ZIELSATZ-ENDE` |
| `no_toc.epub` | EPUB 3 ohne Nav/NCX, 3 Kapitel | `NOTOC-ZIELSATZ-1/2/3` |
| `corrupt.epub` | abgeschnittenes ZIP (`PK\x03\x04…`) | – |
| `missing_chapter.epub` | Kapitel 2 im OPF/Spine referenziert, fehlt im Archiv | `MISSING-CHAPTER-ZIELSATZ-1` |
| `missing_container.epub` | ZIP ohne `META-INF/container.xml` | – |
| `invalid_image.epub` | `images/kaputt.png` (ungültige PNG-Bytes, Alt „Kaputtes Bild“), `images/fehlt.png` fehlt | `INVALID-IMAGE-ZIELSATZ`, `INVALID-IMAGE-ZIELSATZ-ENDE` |
| `encrypted.epub` | `META-INF/encryption.xml` vorhanden | `DRM-ZIELSATZ-1` |
| `epub3_nav_fallback_ncx.epub` | EPUB 3 mit NCX-Fallback (`toc="ncx"`, kein Nav-Dokument) | `FALLBACK-ZIELSATZ-1/2` |
| `bomb.epub` | 40 MiB deklarierter Eintrag, Archiv ~41 KiB | – |

Determinismus: zweimaliges Ausführen des Generators ergab identische
SHA-256 für alle 10 Dateien.

## 5. Start- und Releaseprüfungen

Werkzeug: `packaging/check-startup.ps1` (kopiert das Paket nach
`…\Test Ordner Übung\`, leitet `USERPROFILE`, `APPDATA`, `LOCALAPPDATA` auf
leere Temp-Ordner um – **simuliertes** frisches Profil, das echte Profil bleibt
unberührt –, startet die EXE, misst, schließt per WM_CLOSE und prüft die
Ablageorte). Zusätzlich wurde das finale ZIP mit `Expand-Archive` in einen
neuen Ordner entpackt und daraus gestartet.

| Prüfung | Ergebnis |
|---|---|
| Start **ohne** `portable.flag` (aus `Test Ordner Übung`, umgeleitetes `APPDATA`) | **bestanden**: Prozess läuft, Hauptfenster vorhanden, sauberer Exit (Code 0), `state.json` unter `<APPDATA>\e-reader\state.json` (291 Bytes, Schema 1); kein `data\`-Ordner neben der EXE |
| Start **mit** `portable.flag` | **bestanden**: `state.json` unter `…\Test Ordner Übung\data\state.json` (291 Bytes); nichts unter `<APPDATA>\e-reader\` |
| Start mit Buchargument `epub2_nested.epub` (ohne/mit `portable.flag`, 3 Läufe) | **bestanden**: `state.json` enthält Leseposition zum Buch-Hash `6e7200b1…8cc772e` mit `chapter = OEBPS/text/ch1.xhtml`, `block = 0`, `char_offset = 0`; Exit-Code 0 |
| Start mit Buchargument `epub3_two_ids.epub` | **bestanden**: Leseposition zum Buch-Hash `b920ea1b…512383`, `chapter = OEBPS/text/kapitel.xhtml` |
| Finales ZIP in neuen Ordner entpackt und gestartet (mit `epub2_nested.epub`) | **bestanden**: beide Szenarien, Exit-Code 0, Leseposition gespeichert (Start → Prozess 344–367 ms, → Fenster 381–412 ms bei kaltem Dateicache) |
| Pfad mit Leerzeichen und Umlauten (`Test Ordner Übung`, `Profil Übung`) | **bestanden** in allen Läufen |
| Offline-Stichprobe (5 s, `epub3_two_ids.epub`) | 0 TCP-Verbindungen, 0 UDP-Endpunkte; geladene Module nur Windows-System-DLLs (u. a. `opengl32.dll`, `glu32.dll`, `gdi32.dll`, `d3d11.dll`, `dxgi.dll`, `vcruntime140.dll`, `ucrtbase.dll`) |
| Größen/SHA-256 finales Paket (Details in `MESSUNGEN.md`) | ZIP 7.661.997 Bytes, SHA-256 `ead47e59eeb1e5c6eac7ab4a60b724630ab482edd46f314e773b49ac67463330`; entpackt 15.948.267 Bytes (20 Dateien, alle Pfade mit `/`); EXE 11.014.144 Bytes |
| Finales Paket mit realem Testbuch (`the-stars-revolt.epub`), `check-startup.ps1`, ohne/mit `portable.flag` (25.12.2026) | **bestanden**: Start → Prozess 269/251 ms, → Hauptfenster 314/290 ms, Working Set 138,8/138,7 MiB, Exit-Code 0; `state.json` (Schema 1, 535 Bytes) mit Leseposition `CoverPage.html` unter `<APPDATA>\e-reader\state.json` bzw. `<Paketordner>\data\state.json`; Paketpfad mit Leerzeichen/Umlauten (`Test Ordner Übung`) |

Verhalten der Fenstersteuerung per Screenshot-Serie (`docs/screenshots/`,
automatisiert über synthetische Maus-/Tastatureingaben, gesichtet durch den
Subagenten – **kein menschliches Auge**):

| Screenshot | Inhalt | Beobachtung |
|---|---|---|
| `01-start.png` | Startansicht (Deutsch, Systemmodus = dunkel) | Eingebettetes Programm-Icon `assets/icon/e-reader.png` (112 pt, aktualisiert), „e-reader“, „EPUB öffnen“, Hinweis „oder eine EPUB-Datei hierher ziehen“ |
| `02-reading-with-toc.png` | `epub2_nested.epub`, Kapitel 1, Leiste angedockt | Titel, Kopfzeile („Inhalt“, „Öffnen“, Kapitel 3, `Aa`), Baum „Kapitel 1 – Anfang“ (aktiv) / „Kapitel 3 – Schluss“, Text mit `EPUB2-ZIELSATZ-KAPITEL-1` und `EPUB2-ZIELSATZ-UNTERKAPITEL`, „Nächstes Kapitel“ |
| `03-toc-jump-chapter3.png` | nach Klick auf „Kapitel 3 – Schluss“ | Kapitel 3 mit `EPUB2-ZIELSATZ-KAPITEL-3`, Eintrag „Kapitel 3 – Schluss“ aktiv markiert, „Voriges Kapitel“ / „Ende des Buchs“ |
| `04-sidebar-closed.png` | nach Strg+T | Leiste ausgeblendet, Kapitel 3 bleibt sichtbar, „Inhalt“-Schaltfläche in der Kopfzeile |
| `05-settings-dark.png` | Einstellungsfenster („Leseeinstellungen“) | Farbschema System/Hell/Dunkel, Sprache, Leseschrift, vier Regler mit Werten (20 pt, 1,50×, 720 px, 24 px), „Zurücksetzen“, „Einstellungen schließen“ |
| `06-settings-light.png` | nach Klick auf „Hell“ | Oberfläche wechselt sofort auf helle Palette, „Hell“ markiert |
| `07-settings-english-light.png` | nach Klick auf „English“ | Oberflächentexte auf Englisch („Reading settings“, „Appearance“, „Color scheme“, …), Buchtext unverändert |
| `08-reading-english-light.png` | nach Escape | Einstellungsfenster geschlossen, helle Oberfläche, englische Kopfzeile/Lesezeichen |
| `09-no-toc.png` | `no_toc.epub` (nach Neustart, helle Oberfläche/Englisch aus vorheriger Sitzung erhalten) | kein „Inhalt“-Button, keine Leiste, kein leerer Rand; „Erstes Kapitel“ mit `NOTOC-ZIELSATZ-1` |
| `10-no-toc-next-chapter.png` | nach Klick auf „Next chapter“ | „Zweites Kapitel“ mit `NOTOC-ZIELSATZ-2`, „Previous chapter“/„Next chapter“ sichtbar |
| `11-epub3-start.png` | `epub3_two_ids.epub` | Kapitel mit `EPUB3-ZIELSATZ-A`/`-B`, verschachtelte Listen, Zitat, lokale Bilder, „Abschnitt A“/„Abschnitt B“ im Inhaltsbaum |
| `12-epub3-jump-abschnitt-a.png` | nach Klick auf „Abschnitt A“ im Inhaltsbaum | Kapitel bleibt (fast bildschirmfüllend) oben stehen, Abschnitt A sichtbar; kein Scroll über das Ziel hinaus |
| `13-epub3-images.png` | nach dreimal Bild ab | unterer Kapitelteil: Abschnitt B, nummerierte Liste, Zitat, lokales PNG und JPEG (8×8), „Externes Bild“ als Alternativtext, externer Link farbig unterstrichen, „Ende“ mit `EPUB3-ZIELSATZ-ENDE`, „End of book“ |

Hinweis: Die Screenshot-Serie `01`–`13` entstand vor der Entfernung der
Kapitelende-Schaltflächen auf Nutzerwunsch; `02`/`03`/`09`/`10`/`13` zeigen
daher noch die damaligen Schaltflächen „Voriges/Nächstes Kapitel“. Aktuelle
Aufnahmen ohne diese Schaltflächen stehen in `docs/screenshots/koordination/`
(`k11`–`k14`, `k21`, `k22`; siehe Abschnitt 5a).

Hinweis: In Screenshot `02`/`03` ist Strg+T in `04` wirksam; in der Serie
führte ein zweiter Strg+T-Tastendruck nicht sichtbar zur offenen Leiste
(der Screenshot `08` zeigt die geschlossene Leiste). Vermutliche Ursache:
Fokus/Timing der synthetischen Eingabe. Der Koordinator hat Strg+T in
Abschnitt 5a im schmalen Fenster (Overlay öffnen) und die Unterdrückung bei
offenem Einstellungsfenster erfolgreich geprüft; die Funktion
„Leiste öffnen/schließen“ ist zudem durch `02`→`04` und die UI-Tests belegt.

## 5a. Koordinator-Abnahme am finalen Release-Build (25.12.2026)

Diese Prüfungen liefen mit `target/release/e-reader.exe` (finaler Build)
auf demselben Rechner wie oben, 2560 × 1440 bei 100 %. Eingaben wurden
über echte Mausklicks und Tastatureingaben (SendKeys) ausgelöst; Screenshots
wurden direkt aus dem Fenster aufgenommen (`PrintWindow`). Die Screenshots
liegen unter `docs/screenshots/koordination/` (`k01`–`k19`). **Auch diese
Prüfungen wurden von einem KI-Agenten gesichtet, nicht von einem Menschen.**

### Reales Testbuch `the-stars-revolt.epub`

| Datei | Inhalt / Beobachtung | Screenshot |
|---|---|---|
| `the-stars-revolt.epub` (259.674 Bytes) | EPUB 2 mit NCX und externer DTD (nicht abgerufen), Cover-JPEG, Kapiteldateien `.html` mit Medientyp `application/xhtml+xml`, Cover im Spine mit `linear="no"` | – |
| Start mit Buchargument | Öffnet direkt das Cover; Kopfzeile „The Stars Revolt!“ mit Pfeilen „‹“/„›“ für Kapitelwechsel, Inhaltsbaum „Cover, Title, Table of Contents, One, Two, Three, Epilogue“ (7 Einträge, „Cover“ aktiv), Cover-Bild korrekt skaliert; im Kapiteltext keine Schaltflächen am Kapitelende | `k01`, `k02` |
| Klick „Title“ | Titelseite mit `h1`, `b`/`i`, verschachtelter Liste und Beschreibung; Eintrag „Title“ aktiv | `k21` |
| Klick „One“ | Sprung zu Kapitel 1; Überschrift „One“ oben, `h1`, `b`/`i`-Auszeichnungen, Absätze und `blockquote` lesbar; „One“ im Inhaltsbaum aktiv | `k02` |
| Seite ab (2×) | Scrollt um ca. 1,8 Sichtbereiche; oben steht „It was a slower pace of life: …“ | – |
| Pfeiltasten Hoch/Runter | Scrollen den Text um je eine Zeilenhöhe (Schriftgröße × Zeilenhöhe, begrenzt auf 16–80 pt) nach unten bzw. oben; bei offenem Dialog/Overlay wirkungslos. Automatisiert: `reader::view::tests::arrow_keys_scroll_one_line_and_respect_input_enabled` (inkl. Klemmung am Anfang/Ende). | – |
| Einstellungen: Sans Serif, Schriftgröße 31 pt, „Hell“, schließen | Text wird sofort neu umbrochen; derselbe Satz „It was a slower pace of life: …“ steht weiterhin oben; Oberfläche hell, Schrift Sans | `k16` |
| Leiste einklappen („Inhalt“) | Textspalte wird neu zentriert, derselbe Satz bleibt oben; kein leerer Rand; Schaltfläche „Inhalt“ bleibt in der Kopfzeile | `k17` |
| Fenster auf 600 pt verkleinern | Spalte passt sich an, derselbe Satz bleibt oben; Kopfzeile und Kapitel-Schaltflächen bleiben sichtbar | – (in `k18` sichtbar) |
| „Inhalt“ im schmalen Fenster | Overlay über dem Text mit Abdunklung, Einträge und Schließen-Schaltfläche (Fokusring), Text bleibt vollem Umfang; Klick auf Eintrag springt und schließt das Overlay | `k18` |
| Strg+T / Escape im Overlay | Strg+T öffnet das Overlay im schmalen Fenster; Escape schließt es | – |
| Klick „Three“ im Overlay | Kapitel „Three“ wird geladen, Overlay geschlossen; Alt+Rechts wechselt zu „Epilogue“, Alt+Links zurück | – |
| Strg+Minus (2×) | Schriftgröße sinkt von 31 auf 29 pt (im Einstellungsfenster angezeigt); Schließen per Escape | `k19` |
| Einstellungen offen + Strg+T | Strg+T wird ignoriert (Overlay öffnet sich nicht), Einstellungsfenster bleibt; Eingaben im Dialog haben Vorrang | – |
| Neustart mit demselben Profil | Heller Modus, Sans, 29 pt, Leiste eingeklappt und Lesestelle („One“, Block 11) bleiben erhalten | – |
| `state.json` nach dem Lauf | Schema 1, `theme: "Light"`, `reading_font: "Sans"`, `font_size: 29.0`, `sidebar_open: false`, Leseposition `chapter-1.html`, `block: 11` | – |

### Farbschema-Wechsel (System und manuell)

| Prüfung | Beobachtung | Screenshot |
|---|---|---|
| Systemmodus, Windows-Hell/Dunkel **während des Lesens** umgeschaltet (`AppsUseLightTheme` 0→1→0, Registry-Wert danach wiederhergestellt) | Oberfläche und Lesetext folgten beiden Wechseln; derselbe Satz blieb oben sichtbar, keine Lücke | `k03`, `k04` |
| Manuell „Hell“ bei dunklem System, danach „Dunkel“, danach „System“ | Wechsel sofort; Text bleibt sichtbar; manuelle Auswahl bleibt nach Neustart erhalten | `k05` |
| **Gefundener Fehler und Fix** | In der ersten Integration verschwand nach einem System-Farbwechsel der Text im Lesebereich (Überschrift/Leiste blieben). Ursache: `Context::set_theme` mitten im egui-Pass; die vor dem Theme-Wechsel gebauten Text-Galleys blieben unsichtbar. Fix: Palette/Theme wird erst nach dem Zeichnen des Frames angewandt (`palette_apply_pending` in `src/app.rs`) und der Reader wird danach über `ReaderView::invalidate_layout()` neu aufgebaut; zusätzlich überschreibt ein veralteter roher Systemwert nicht mehr die Registry-Prüfung (`last_raw_theme`). Regressionstest: `reader::view::tests::invalidate_layout_rebuilds_colours_and_keeps_position`; Verifikation am Release-Build: `k03`–`k05`. | – |

### Sprachen in der Oberfläche

| Sprache | Beobachtung | Screenshot |
|---|---|---|
| Deutsch (System) | „Inhalt“, „Öffnen“, „Leseeinstellungen“, „Darstellung“, „Farbschema“, „Typografie“, „Zurücksetzen“, „Einstellungen schließen“ | `k01`–`k05` |
| English | „Contents“, „Open“, „Reading settings“, „Appearance“, „Color scheme“, „Language“, „Typography“, „Reset“, „Close settings“; Buchtext unverändert | `k20` |
| Français | „Sommaire“, „Ouvrir“, „Paramètres de lecture“, „Apparence“, „Thème de couleurs“, „Langue“, „Typographie“, „Réinitialiser“, „Fermer les paramètres“; passt ohne Abschneiden (bei 1000 pt) | `k06` |
| Español | „Contenido“, „Abrir“, „Ajustes de lectura“, „Apariencia“, „Esquema de color“, „Idioma“, „Tipografía“, „Restablecer“, „Cerrar ajustes“ | `k07` |
| Zurück zu Deutsch | Oberfläche wieder deutsch; Buchtext unverändert | – |

### Fixture-Bücher (Release-Build)

| Fixture | Prüfung | Beobachtung | Screenshot |
|---|---|---|---|
| `epub3_two_ids.epub` | Klick „Abschnitt A“ | Überschrift „Abschnitt A“ oben, Satz `EPUB3-ZIELSATZ-A` sichtbar, Eintrag A aktiv | `k08` |
| `epub3_two_ids.epub` | Klick „Abschnitt B“ | Sprung zu Abschnitt B (Kapitel kürzer als Fenster, daher Scroll-Klemmung: Überschrift sichtbar unter der Kopfzeile, davor die letzte Zeile des vorigen Abschnitts); `EPUB3-ZIELSATZ-B` sichtbar; Eintrag B aktiv (TOC-Pin nach explizitem Sprung) | `k09` |
| `epub3_two_ids.epub` | „Abschnitt B“ aufklappen, Klick „Ende“ | Verschachtelter Eintrag „Ende“ erscheint und wird aktiv markiert; `EPUB3-ZIELSATZ-ENDE` sichtbar; Kapitelende ohne Schaltflächen oder „Ende des Buchs“-Text | `k10` |
| `epub3_two_ids.epub` | Formatierung/Bilder | `em`, `strong`, `em+strong`, verschachtelte Listen, nummerierte Liste, Zitat mit Hintergrund/Linie, lokales PNG, fehlendes/externes Bild als Alternativtext, externer Link unterstrichen; kein externer Abruf | `k08`–`k10` |
| `epub2_nested.epub` | Aufklappen von „Kapitel 1 – Anfang“, Klick „Unterkapitel“ | Eintrag „Unterkapitel“ aktiv, Zielüberschrift sichtbar unter der Kopfzeile, Satz `EPUB2-ZIELSATZ-UNTERKAPITEL` sichtbar (Kapitel kürzer als Fenster → Kapitelanfang bleibt oben, Zielüberschrift sichtbar) | `k11` |
| `epub2_nested.epub` | Kopfzeilen-Pfeil „›“ (nächstes Kapitel) in Kapitel 1 | Führt zu Kapitel 2 (im NCX übersprungen), Satz `EPUB2-ZIELSATZ-KAPITEL-2-NUR-SPINE` sichtbar; kein TOC-Eintrag aktiv (Kapitel nicht im TOC); Kapitelende ohne Schaltflächen | `k12` |
| `epub2_nested.epub` | Klick „Kapitel 3 – Schluss“ | Kurzes Kapitel 3 mit `EPUB2-ZIELSATZ-KAPITEL-3`, Eintrag aktiv; keine „Voriges Kapitel“/„Nächstes Kapitel“-Schaltflächen und kein „Ende des Buchs“-Text mehr im Kapitel | `k22` |
| `no_toc.epub` | Öffnen | Kein „Inhalt“-Knopf, keine Leiste, kein leerer Rand; Kapitel 1 mit `NOTOC-ZIELSATZ-1`, Kapitelende ohne Schaltflächen | `k13` |
| `no_toc.epub` | Kopfzeile „›“ (nächstes Kapitel) 2×, danach „‹“ | Kapitel 2 (`NOTOC-ZIELSATZ-2`), Kapitel 3, zurück zu Kapitel 2; Kapitelwechsel ausschließlich über die Kopfzeilen-Pfeile (und Alt+Links/Rechts) | `k13`-Reihe |
| `invalid_image.epub` | Öffnen | Text `INVALID-IMAGE-ZIELSATZ` und `-ENDE` lesbar; kaputtes und fehlendes Bild erscheinen als kursiv-gedämpfte Alternativtexte „Kaputtes Bild“/„Fehlendes Bild“; kein „Ende des Buchs“-Text | `k14` |
| `corrupt.epub` | Öffnen | Fehlerseite „Das Buch konnte nicht geöffnet werden“/„Die Datei ist kein gültiges ZIP-Archiv oder ist beschädigt.“ mit „Erneut versuchen“ (fokussiert) und „Andere EPUB-Datei öffnen“; kein Absturz | `k15` |

Weitere Beobachtungen und Einschränkungen der Koordinator-Prüfung:

- **Startansicht mit Programm-Icon (Nutzerwunsch):** Statt des gezeichneten
  Platzhalter-Symbols zeigt die Startansicht das eingebettete Programm-Icon
  `assets/icon/e-reader.png` (dasselbe Motiv wie Titelleiste und
  Explorer-Ressource) als Textur; die Oberfläche lädt sie beim ersten Start
  einmalig. Screenshot: `k00-start.png` (und aktualisiertes `01-start.png`).
- **Kapitelende-Schaltflächen entfernt (Nutzerwunsch):** Die Schaltflächen
  „Voriges Kapitel“/„Nächstes Kapitel“ und der Text „Ende des Buchs“ am
  Kapitelende wurden aus dem Lesetext entfernt; Kapitelwechsel erfolgen nur
  noch über die Pfeile in der Kopfzeile (Alt+Links/Alt+Rechts) oder das
  Inhaltsverzeichnis. Der reservierte Platz am Kapitelende entfiel ebenfalls.
  Test: `reader::view::tests::chapter_end_renders_no_buttons_or_labels`;
  Screenshots `k10`–`k14`, `k21`, `k22`.
- **Aktive TOC-Markierung:** Bei einem expliziten Sprung bleibt der angeklickte
  Eintrag aktiv, bis sich die sichtbare Lesestelle ändert (`toc_pin` im
  Koordinator); Kapitel ohne TOC-Eintrag (z. B. das vom NCX übersprungene
  Kapitel 2) zeigen keinen aktiven Eintrag. Ohne diesen Pin markierte die rein
  positionsbasierte Berechnung bei kurzen Kapiteln fälschlich den vorherigen
  Eintrag. Test: `app::tests::toc_lookup_finds_nested_keys_and_chapter_coverage`.
- **Dateidialog:** Strg+O öffnet den nativen Windows-Dateidialog (der
  Explorer-Cache im umgeleiteten Profil und das deaktivierte Hauptfenster
  belegen das). Die automatische Pfadeingabe im Dialog gelang mit den
  synthetischen Tastatureingaben nicht zuverlässig; die Auswahl per Dialog und
  ein fehlgeschlagener Buchwechsel mit geöffnetem Altbuch wurden daher nicht
  interaktiv abgeschlossen (Codepfad: Sequence-Nummern verwerfen späte
  Ergebnisse, `fail_open` behält das alte Buch und zeigt eine Retry-Notiz).
- **Drag-and-drop** aus dem Explorer, **schreibgeschützter Paketordner** im
  echten Lauf (Hinweis-Notiz) und **schnelles Öffnen zweier Bücher** wurden
  nicht interaktiv durchgespielt (durch UI-/Settings-Tests bzw. Codepfad
  abgedeckt).
- **Einstellungsfenster im schmalen Fenster (600 pt):** vollständig sichtbar,
  alle Regler und Schaltflächen erreichbar (`k19`).

## 6. GUI-Sichtprüfung mit menschlichem Auge (nicht ausgeführt)

**Status: nicht ausgeführt.** Kein Mensch hat die Oberfläche gesichtet.
Die Screenshot-Serien aus Abschnitt 5 und 5a wurden von KI-Agenten aufgenommen
und gesichtet; das ersetzt keine menschliche Abnahme. Die Punkte 2–5, 7
(Fehlerseite) und 10 (Tastaturkürzel, soweit automatisiert) wurden in
Abschnitt 5a bereits automatisiert durchgespielt; offen bleibt die menschliche
Beurteilung. Folgende manuelle Prüfschritte sind noch offen (Schritte und
erwartetes Ergebnis):

1. **Startansicht**: `e-reader.exe` ohne Buch starten → ruhige zentrierte
   Ansicht mit Symbol, Name, „EPUB öffnen“ und Zieh-Hinweis; Fokus auf der
   Schaltfläche per Tab sichtbar; Enter öffnet den Windows-Dateidialog.
2. **Lesen & Inhaltsverzeichnis**: `epub2_nested.epub` öffnen → Kapitel 1 mit
   angedockter Leiste; Klick „Kapitel 3 – Schluss“ → Kapitel 3 steht oben
   unter der Kopfzeile; Kopfzeilen-Pfeil „‹“ → Kapitel 2
   (`EPUB2-ZIELSATZ-KAPITEL-2-NUR-SPINE`, im NCX nicht vorhanden) →
   „‹“ → Kapitel 1; im Kapiteltext selbst gibt es keine
   Kapitelende-Schaltflächen.
3. **Umbruch**: In Kapitel 2 (Beispielbuch oder `epub3_two_ids.epub`) eine
   Zeile oben sichtbar machen; Schriftgröße per Strg+Plus von 20 auf 32
   erhöhen; Leiste per Strg+T einklappen; Fenster auf ≤ 700 Punkte verkleinern
   → derselbe Satz bleibt am oberen Rand sichtbar; Zurücksetzen behält die
   Lesestelle.
4. **Schmales Fenster**: Fenster ≤ 700 Punkte breit mit geöffneter Leiste →
   Leiste liegt als Overlay über dem Text, Klick auf Abdunklung/Escape oder
   Auswahl schließt sie; ohne Inhaltsverzeichnis bleibt kein leerer Rand.
5. **Systemfarben**: Windows-Farbschema während des Lesens hell ↔ dunkel
   umschalten → Oberfläche folgt im Modus „System“; manuelle Auswahl „Hell“
   oder „Dunkel“ bleibt bestehen; Fokusring, Links und aktiver Eintrag sind in
   beiden Paletten klar erkennbar.
6. **Sprachen**: In den Einstellungen English/Deutsch/Français/Español
   durchschalten → alle Beschriftungen, Tooltips, Fehlermeldungen und
   Hinweise wechseln; Buchtext und Kapitelüberschriften bleiben unverändert.
   Fehlt ein Schlüssel (Testkatalog), erscheint der englische Text.
7. **Fehlerfälle in der Oberfläche**: `corrupt.epub` öffnen → Fehleransicht
   „Buch konnte nicht geöffnet werden“ mit „Erneut versuchen“ und „Anderes
   EPUB öffnen“; danach `epub2_nested.epub` öffnen und schnell eine zweite
   Datei öffnen → kein Absturz, keine Vermischung, das zuletzt erfolgreich
   geöffnete Buch bleibt bei Fehlschlag erhalten.
8. **Schreibschutz**: Paketordner mit `portable.flag` schreibgeschützt machen
   (z. B. Ordnerrechte oder Wechselmedium) → Lesen funktioniert, Hinweis
   „Datenordner ist schreibgeschützt …“ erscheint einmal, Einstellungen gelten
   für die Sitzung.
9. **Skalierung**: Windows-Anzeigeskalierung 125 %, 150 %, 175 %, 200 % sowie
   mehrere Monitore → Oberfläche bleibt lesbar und bedienbar, Texte werden
   nicht abgeschnitten.
10. **Tastatur & Barrierefreiheit**: Nur-Tastatur-Bedienung (Tab/Enter/Space,
    Strg+O/T/Plus/Minus, Bild auf/ab, Alt+Links/Rechts, Escape) sowie ein
    Screenreader-Lauf (Narrator/NVDA) → alle Schaltflächen erreichbar und
    beschriftet, Fokus sichtbar.

## 7. Nicht ausgeführte Prüfungen (Zusammenfassung)

- **GUI-Sichtprüfung mit menschlichem Auge** (alle Punkte in Abschnitt 6).
  Die Automatisierung aus Abschnitt 5a (Screenshots `k01`–`k20`) deckt viele
  Punkte inhaltlich ab, ist aber keine menschliche Abnahme.
- **Echtes frisches Windows-Benutzerprofil**: nur simuliert durch umgeleitete
  `USERPROFILE`/`APPDATA`/`LOCALAPPDATA`-Variablen; kein neues Windows-Konto
  angelegt.
- **Andere DPI-Skalierungen** als 100 % (nur 100 % getestet), mehrere Monitore,
  Auflösungen unter 1024 × 768.
- **Farbschema-Wechsel über die Windows-Einstellungen-App**: getestet wurde das
  Umschalten des Registry-Werts `AppsUseLightTheme` bei laufender App
  (Systemmodus); der Wechsel über die Einstellungen-App selbst wurde nicht
  bedient.
- **Schnelles Öffnen zweier Bücher** (Wechsel während des Ladens),
  **fehlgeschlagener Buchwechsel mit erhaltenem Altbuch** und **Klick auf
  „Erneut versuchen“** auf der Fehlerseite im GUI: Codepfade vorhanden
  (Sequenznummern, `fail_open`, Retry-Aktion), aber nicht interaktiv
  durchgespielt. Die Fehlerseite für `corrupt.epub` selbst ist per Screenshot
  `k15` belegt.
- **Auswahl per nativem Dateidialog**: Strg+O öffnet den Dialog (beobachtet);
  die automatische Pfadeingabe im Dialog gelang nicht zuverlässig, daher wurde
  kein Buch über den Dialog geöffnet.
- **Schreibgeschützter Ordner im echten App-Lauf** (Hinweis-Notiz): nur
  In-Memory-Speicherlogik automatisiert getestet.
- **Drag-and-drop aus dem Explorer** und **Screenreader-Lauf** (Narrator/NVDA);
  Drag-and-drop-Auswahl und Tastaturbedienung sind durch Headless-UI-Tests
  abgedeckt.
- **Große Bücher / Bildlast** (mehrere MiB XHTML, 24 große Bilder):
  gemessen/getestet wurden die kleinen Fixtures und `the-stars-revolt.epub`
  (~15–22 KiB pro Kapitel, ein Cover-JPEG).
- **Netzwerk-Paketmitschnitt oder Firewall-Blockade**; nur Code-Tests und eine
  Verbindungs-Stichprobe mit Bordmitteln.
- **Windows 11, ARM64, VMs, Remotedesktop** sowie ein Rechner ohne
  Rust-Installation (die EXE lädt keine Rust-DLLs).
- **CI-Lauf auf GitHub Actions**: die Workflow-Datei ist vorhanden und die
  lokal ausgeführten Schritte (`fmt --check`, `clippy -D warnings`, `test
  --locked`, `build --locked --release`, `package.ps1 -SkipBuild`) sind grün;
  ein tatsächlicher Lauf auf `windows-latest` wurde nicht ausgelöst (kein
  GitHub-Repository verbunden).
