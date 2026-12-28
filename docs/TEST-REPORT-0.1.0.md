# Test report · e-reader 0.1.0 · December 25, 2026

This historical report covers the final 0.1.0 build. It includes the system
theme fix, active contents entry, removal of chapter-end controls, line scrolling
with arrow keys and the application icon on the start screen. Earlier captures
show some controls that changed before delivery. Automated agents captured and
reviewed both screenshot series. Human visual review remained pending.

## Test environment

| Component | Configuration |
| --- | --- |
| Windows | Windows 10 Home 22H2, 10.0.19045.7943, x64 |
| CPU and memory | Intel Core i7-8700K (6 cores, 12 threads), 32 GB |
| Graphics | NVIDIA GeForce RTX 2070 SUPER, driver 32.0.16.1714 |
| Display | 2560 × 1440 at 100% (96 DPI) |
| Tools | Rust 1.99.1, Windows PowerShell 5.1, Python 3.13.5 |
| Workspace at the time | `D:\Tools\e-reader`, before Git initialization |

## Automated results

| Command | Result |
| --- | --- |
| `rustfmt --edition 2021 --check tests\common\mod.rs tests\fixtures.rs tests\epub_index.rs tests\reader_pipeline.rs tests\i18n_settings.rs` | Passed without differences. |
| `cargo fmt --all -- --check` | Passed after formatting, exit 0. |
| `cargo clippy --locked --all-targets -- -D warnings` | Passed, exit 0, no warnings. |
| `cargo test --locked` | **185 passed, 0 failed, 0 ignored**, exit 0. |
| `cargo build --locked --release` | Passed, exit 0. EXE: 11,014,144 bytes. |
| `python tests\fixtures\generate_fixtures.py` | Verified all ten books, properties and target sentences. A repeat produced identical SHA-256 values. |

| Suite | Coverage | Passed |
| --- | --- | ---: |
| `src/lib.rs` | EPUB 22, model 7, platform 16, reader 43, sample 1, settings 16, UI 24, app 1 | 130 |
| `tests/epub_index.rs` | Opening, indexing, contents, chapters, resources, errors and limits | 15 |
| `tests/fixtures.rs` | Fixture structure, target sentences and images | 13 |
| `tests/i18n_settings.rs` | Languages, catalogs, fallback, settings and storage | 15 |
| `tests/reader_pipeline.rs` | Navigation targets, anchors, sentences, parser and `ReaderView` | 12 |
| `src/main.rs` and documentation tests | No cases | 0 |

### Fixtures and reproducibility

The [fixture inventory](../tests/fixtures/README.md) lists the ten files,
literal target sentences, image dimensions and internal paths. The standard
library generator uses fixed ZIP timestamps and stores `mimetype` first without
compression. The synthetic fixtures have no `linear="no"` spine entries.

- `epub2_nested.epub` has nested NCX entries and a second chapter accessible
  only through the spine. `epub3_two_ids.epub` includes three anchors in the
  same document, formatting, lists, quotations, local images and external references.
- `no_toc.epub` has three spine chapters. `epub3_nav_fallback_ncx.epub`
  uses an NCX fallback with no navigation document.
- `encrypted.epub` explicitly expects `ErrorKind::UnsupportedDrm` in
  `encrypted_book_is_rejected_as_unsupported_drm` and
  `all_fixture_chapters_parse_consistently`. It is excluded from readable fixtures.
- `bomb.epub` is about 41 KiB and declares 40 MiB for `OEBPS/text/big.xhtml`.
  The reader returned `LimitExceeded` with the `limit` parameter.
- `invalid_image.epub` remained readable. Invalid PNG bytes and missing images
  produced `InvalidImage` or a decode failure and displayed alternative text.
- `corrupt.epub`, `missing_chapter.epub` and `missing_container.epub` covered
  a truncated ZIP, absent spine resource and missing container.

## Acceptance results

### EPUB navigation — passed

For EPUB 2, `epub2_nested_index_toc_spine_and_id`,
`epub2_ncx_targets_reach_expected_sentences` and
`epub2_spine_next_reaches_chapter_skipped_by_ncx` verified the `unterkapitel`
anchor, level-two heading and spine order 0→1→2. The NCX omits chapter two.
`reader_view_saved_position_keeps_sentence_at_top` covered position retention.
Screenshots 02–03 and k11–k12 show chapter three, nested navigation and the
spine-only chapter. The final build removed chapter-end buttons and labels.

For EPUB 3, `epub3_two_ids_nav_points_to_two_fragments_in_one_file`,
`epub3_two_ids_in_same_file_reach_different_blocks_and_sentences` and
`reader_view_anchor_lookup_and_target_position` verified distinct blocks for
A, B and the end. Each interval contained its own target sentence. A appeared
at the top and B remained visible near the end. Screenshots 11–13 and k08–k10
show the corresponding jumps and active entries.

`no_toc_book_has_three_spine_chapters_and_no_toc` and
`all_fixture_chapters_parse_consistently` verified three readable chapters.
The early screenshot series recorded the first transition. The final build
also covered forward to chapter three and back to chapter two. No empty
sidebar, contents button or blank margin appeared.

### Reflow, themes and languages — passed

`same_sentence_stays_at_top_after_font_column_and_window_changes`,
`mid_paragraph_line_is_restored_after_reflow`,
`theme_and_font_change_preserve_position_and_update_colors`,
`invalidate_layout_rebuilds_colours_and_keeps_position` and `reader_view_*`
covered layout changes, including 20→32 pt. In Windows, the same sentence
remained visible through 20→31 pt, Serif→Sans, light/dark transitions,
sidebar collapse and resizing from 1000 to 600 pt (k16–k18).

Language tests covered system preferences, distinct interfaces, identical
nonempty catalog keys, placeholders and translated errors. An unknown language
fell back to English; a missing French key fell back to English and then to
the key itself. Tests included `language_preference_and_system_language_resolution`,
`four_catalogs_produce_distinct_interface_languages`,
`catalogs_share_the_same_non_empty_key_set`,
`translations_substitute_placeholders_and_errors` and
`missing_single_key_falls_back_to_english_then_to_the_key`.
All four interface languages were observed with the book text unchanged.

Palette tests covered platform, UI and reader code. System mode followed both
Windows color changes. Manual Light persisted on a dark system. The active
contents entry and underlined external link were visible. See the theme fix below.

### Profiles and portability — passed within the tested scope

The 16 settings unit tests and `tests/i18n_settings.rs` covered portable
and AppData paths, atomic save/load, simulated restart, moving folders with
spaces and umlauts, runtime write errors and in-memory fallback. Startup
checks confirmed SHA-256-based positions. A Windows restart recovered Light,
Sans 29 pt, the closed sidebar and chapter one, block 11. The read-only
fallback was tested outside the real Windows GUI.

### Error handling — partial

Typed failures covered corrupt archives, plain text passed as EPUB, missing
chapters, absent containers, encryption, broken images, oversized resources
and nonexistent files. `parse_chapter` covered malformed XHTML; pipeline
tests covered images. Windows showed the error screen for `corrupt.epub`
and readable text for `invalid_image.epub`. Rapid switching and recovery
from an unsuccessful switch were not completed interactively. The source
used sequence numbers to discard stale results and `fail_open` to retain
the old book and offer retry.

### Offline behavior and distribution — passed within the tested scope

Parser tests kept alternative text and set `src = None` for external images.
External links became `LinkTarget::External` without opening them. Archive
access to an HTTPS resource returned `InvalidImage`. Checks included
`epub3_two_ids_local_images_and_missing_resource` and
`epub3_parsing_covers_formatting_lists_quotes_links_and_images`.
The five-second Windows sample found zero TCP connections and UDP endpoints.
Packet capture and firewall isolation were outside the run.

Packaging and `Expand-Archive` to a new folder passed. The package included a
four-language manual and system and limitation notes. Only Windows system
libraries loaded. The test machine had Rust installed, so a separate machine
without Rust remained untested.

## Startup and release package

`packaging/check-startup.ps1` copied the package to `Test Ordner Übung`,
redirected `USERPROFILE`, `APPDATA` and `LOCALAPPDATA` to empty temporary
folders, launched the EXE, measured it, sent `WM_CLOSE` and checked state paths.
All runs passed with spaces and umlauts, including `Profil Übung`.

| Case | Result |
| --- | --- |
| Without `portable.flag` | Window opened and exited with code 0. Schema 1 `state.json`, 291 bytes, under `%APPDATA%\e-reader`. No `data` folder beside the EXE. |
| With `portable.flag` | 291-byte state under `data\state.json`. No files in the AppData profile. |
| `epub2_nested.epub` as argument | Three runs per mode. Hash `6e7200b1…8cc772e`, chapter `OEBPS/text/ch1.xhtml`, block and character offset 0. Exit code 0. |
| `epub3_two_ids.epub` as argument | Hash `b920ea1b…512383`, chapter `OEBPS/text/kapitel.xhtml`. |
| Fresh ZIP extraction with EPUB 2 | Both modes exited with code 0 and saved the position. Cold-cache process: 344–367 ms. Window: 381–412 ms. |
| Offline sample with EPUB 3 | `Get-NetTCPConnection` and `Get-NetUDPEndpoint` filtered by process found no connections or endpoints. No Rust runtime DLLs loaded. |
| Final package | ZIP: 7,661,997 bytes. Extracted: 15,948,267 bytes, 20 paths with forward slashes. EXE: 11,014,144 bytes. SHA-256 `ead47e59eeb1e5c6eac7ab4a60b724630ab482edd46f314e773b49ac67463330`. |
| Final package with `the-stars-revolt.epub` | AppData/portable: process 269/251 ms, window 314/290 ms, working set 138.8/138.7 MiB. Both exited 0 with a 535-byte schema 1 state at `CoverPage.html` in the expected folder. |

See [measurements](MEASUREMENTS.md) for counts, timings and measurement limits.

## Screenshot records

### Earlier build

The [numbered captures](screenshots/) used synthetic mouse and keyboard input.
Captures 02, 03, 09, 10 and 13 predate removal of the chapter-end controls.

| Capture | Observation |
| --- | --- |
| 01 | German start screen in dark System mode. Updated 112 pt application icon, name, Open EPUB and drag hint. |
| 02–03 | Docked EPUB 2 contents, chapter one and nested target visible. Clicking chapter three changed the active entry and displayed its sentence. |
| 04 | `Ctrl+T` hid the sidebar while chapter three and the toolbar button stayed visible. |
| 05–06 | Settings showed theme, language, reading font, 20 pt, 1.50×, 720 px, 24 px, Reset and Close. Choosing Light changed the palette immediately. |
| 07–08 | Switching to English changed labels and preserved book text. `Esc` closed Settings. |
| 09–10 | Restart preserved English and Light. A book without contents used the full area. Next chapter opened chapter two. |
| 11–12 | EPUB 3 showed A and B, nested lists, quotation and local images. Jumping to A kept the target visible without overshoot. |
| 13 | Three Page Down inputs showed B, a numbered list, quotation, PNG, 8 × 8 JPEG, external image alternative text, underlined link, end target and the old end label. |

A second synthetic `Ctrl+T` did not visibly reopen the sidebar in this series,
possibly due to focus or timing. Later checks covered opening the narrow overlay
and blocking the shortcut while Settings was open.

### Final release build

The [final captures](screenshots/koordination/) used `target/release/e-reader.exe`
at 2560 × 1440 and 100% scaling, mouse clicks, SendKeys and `PrintWindow`.

| Capture | Observation |
| --- | --- |
| k00 | The start screen loaded `assets/icon/e-reader.png` once as a texture matching the title bar and Explorer resource. |
| k01–k02, k21 | The 259,674-byte EPUB 2 sample had NCX with an external DTD, a JPEG cover, `.html` chapters with XHTML media type and a nonlinear cover. It opened directly to the scaled cover. The seven entries were Cover, Title, Table of Contents, One, Two, Three and Epilogue. Title and One showed headings, emphasis, nested lists, description, paragraphs and quotation as applicable. |
| k03–k05 | With System selected, `AppsUseLightTheme` changed 0→1→0 and was restored. Text stayed visible in place. Manual Light, Dark and System took effect immediately. Manual choice survived restart. |
| k06–k07, k20 | French, Spanish and English settings and toolbar labels appeared correctly. French fit at 1000 pt. Switching back to German preserved the book text. |
| k08–k10 | EPUB 3 jumps to A, B and nested end selected the expected targets. Near the end, scrolling was clamped and a line of the preceding section remained visible. Emphasis, bold, combined styles, nested and numbered lists, quotation, PNG, alternative text and underlined external link appeared. |
| k11–k12, k22 | EPUB 2 nested target visible and active. The header arrow reached the spine-only second chapter with no active contents entry. Chapter three had the correct active entry. No chapter-end buttons or end label. |
| k13 | No contents panel or margin. Header arrows traversed chapters 1→2→3→2. |
| k14 | Both target sentences remained readable. The broken and missing images displayed muted italic alternative text. |
| k15 | Corrupt ZIP displayed an error page with focused Retry and an action to open another EPUB. No crash. |
| k16–k18 | After two Page Down inputs (about 1.8 viewports), the top sentence stayed in place through Sans 31 pt, Light, sidebar collapse and resizing to 600 pt. The narrow contents overlay dimmed the text and showed a focused close control. |
| k19 | All narrow Settings controls were reachable. Two `Ctrl+Minus` inputs changed 31 to 29 pt. `Esc` closed Settings. |

Additional keyboard checks:

- Up/Down moved one line (font size times line height, clamped to 16–80 pt)
  and respected overlays and boundaries. Covered by
  `arrow_keys_scroll_one_line_and_respect_input_enabled`.
- In the narrow window, `Ctrl+T` opened contents and `Esc` dismissed it.
  Selecting Three closed it. `Alt+Right` reached Epilogue and `Alt+Left`
  returned. Settings suppressed `Ctrl+T`.
- Restart restored `theme: "Light"`, `reading_font: "Sans"`, `font_size: 29.0`,
  `sidebar_open: false` and `chapter-1.html`, block 11 in schema 1.

### Issues found and corrected

- **Theme switch:** Calling `Context::set_theme` mid-pass made prebuilt text
  layouts disappear while headings and the sidebar remained. `palette_apply_pending`
  deferred the change until after drawing. `ReaderView::invalidate_layout()`
  rebuilt the layout and `last_raw_theme` prevented stale system values from
  overriding the registry check. Covered by
  `invalidate_layout_rebuilds_colours_and_keeps_position` and k03–k05.
- **Active contents entry:** In short chapters the position alone could select
  the preceding entry. `toc_pin` kept the selected entry active until the
  visible position changed. Chapters absent from the contents had no active
  entry. Covered by `toc_lookup_finds_nested_keys_and_chapter_coverage`.
- **Chapter end:** Removed buttons, end label and reserved space. Header
  arrows, `Alt+Left/Right` and contents remained. Covered by
  `chapter_end_renders_no_buttons_or_labels` and k10–k14, k21 and k22.

## Outstanding human checks for 0.1.0

These are historical acceptance steps. Some behavior has changed since 0.1.0.

1. Launch without a book. Check the centered icon, name, open button, drag
   hint and visible Tab focus. Enter should open the Windows file picker.
2. Open `epub2_nested.epub`, choose chapter three and go back twice. Verify
   the spine-only chapter and absence of controls at the end of chapter text.
3. Keep a sentence near the top, increase 20→32 pt with `Ctrl+Plus`, collapse
   the sidebar and resize to 700 pt or narrower. The sentence should remain
   visible through reflow and Reset.
4. In a narrow window, check that clicking the dimmed area, choosing an entry
   or pressing Escape dismisses the overlay. A book without contents should
   leave no blank margin.
5. Switch themes in Windows Settings while reading. Check automatic and manual
   modes, focus rings, links and active entries. Automation used the registry.
6. Cycle through all four languages. Check labels, tooltips, errors and notices.
   The book and its headings should stay unchanged. Remove a key in a test
   catalog to check English fallback.
7. Open `corrupt.epub`, try Retry and open a valid book. Open two files quickly.
   Check for mixed content and confirm that a failed switch retains the old book.
8. Use a read-only portable test folder. Check the single warning, session-only
   preferences and continued reading.
9. Check 125%, 150%, 175% and 200% Windows scaling, multiple monitors and
   resolutions below 1024 × 768 for clipping and legibility.
10. Use Tab, Enter, Space, `Ctrl+O`, `Ctrl+T`, zoom shortcuts, Page Up/Down,
    chapter shortcuts and Escape. Check focus and button names with Narrator or NVDA.

## Other coverage gaps at the time

`Ctrl+O` opened the native dialog, as shown by Explorer cache activity and
the disabled parent window. Simulated path entry was unreliable. File selection,
Explorer drag-and-drop, rapid switching, failed switching with an existing
book, Retry and read-only Windows operation remained unverified interactively.

Testing excluded a newly created account, physical scales other than 100%,
large or image-heavy chapters, Windows 11, ARM64, VMs, remote sessions and
machines without Rust. The larger sample had roughly 15–22 KiB per chapter
and one JPEG. There was no packet capture, firewall isolation or GitHub Actions
run. The workflow's format, lint, test, build and package steps passed locally.
