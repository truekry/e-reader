# Test report · e-reader 1.0.0-rc.1 · December 27, 2026

Release candidate for Windows x64. Tests ran on Windows 10 Home 22H2, build
19045, Intel Core i7-8700K, Rust 1.99.1 (`x86_64-pc-windows-msvc`). Both
monitors reported 96 DPI. Tests used separate profiles. The ZIP excluded
profiles and speech models.

## Automation and packaging

- `cargo fmt --all -- --check` and `cargo clippy --locked --all-targets -- -D warnings` passed.
- `cargo test --locked`: **612 passed, 0 failed, 4 ignored** (a helper process,
  two device-dependent audio tests and a separately run performance test).
  An early EPUB test depended on a local book. The final test built a book
  with a cover and seven contents entries in memory, allowing fresh checkouts.
- `packaging/package.ps1` prevented overwriting an installation in use. A
  separate directory with the release build and files from the Git index was
  used with `-SkipBuild`. `e-reader-1.0.0-rc.1-windows-x64.zip` contained
  26 files in 18,752,868 bytes. CRC, entry list, contents against staging,
  Windows file and product version `1.0.0-rc.1` were verified.
  SHA-256: `a53a0b16e9550dd5a397b986b65c99e3cc349398ee0ec3a6b76e5517f47f8394`.
- The first speech run from this directory missed the voice because Git had
  written CRLF in the two YAML files while the EXE embedded LF. `.gitattributes`
  now enforces LF for `packaging/tts/config/*.yaml`. With `core.autocrlf=true`
  both files matched the EXE byte for byte. The repeat with `english/alba`
  passed without changing the strict comparison.

## Coverage

| Area | Checks |
| --- | --- |
| Upgrade | Imported profiles from Git versions 0.5.0, 0.6.0, 0.7.0, 0.8.0, 0.9.0 and 0.10.0. Preserved original exports, edits, metadata, positions, settings, bookmarks, book voices, profiles and pronunciation where present. Missing `auto_chapter` defaults to on. Storage tests also covered off. |
| Search and bookmarks | Cross-chapter results, umlauts, empty searches, rapid typing, book changes, keyboard access, rename, delete, restart and focus return. |
| Text and keyboard | Drag, word and paragraph selection, copy without visual line wraps, `Ctrl+A`, partial keyboard selection, context menus, links, notes, zoom, dialogs, focus changes and the 120-character voice sample limit. |
| Speech | Sentence navigation, selection, listening position, two chapter changes, empty chapters, both timers, cancellation, pause, deliberate resume, selection and book end. With `english/alba`, WinMM and app volume 0, no standalone punctuation requests for `" ...`. Paragraph and sentence delays were about 600 and 200 ms. |
| Reading modes | Auto-scroll with and without automatic chapter changes, speed, volume, manual navigation, history, progress, profiles and fonts. Reproduced a position loss after repeated layout changes. The regression test follows a match at block 6, character 137 through scrolling, single and double pages, font and window changes and a deliberate page turn. |
| Library | Title and author search, combined filters, volume order, status and statistics. Restored a two-book SQLite backup into a fresh profile and compared originals, edits, profiles, statistics and dictionary. Tested invalid archives, SQLite sidecars, rollback and locked profiles. |
| Interface | egui/AccessKit in DE/EN/FR/ES down to 360 × 420, simulated 100–200% scaling. At 1600 × 900: single search/filter row, centered Reset, two columns for Appearance, Typography and dictionary entries. |

Review found an 11 px offset in Typography. A wrapped French shortcut label
shifted subsequent panels by 29 px. Tests in all four languages now compare
adjacent panel edges, gaps and sliders at 1600 × 900 and shortcut rows at
820 px. Both final-row buttons must fit without scrolling at 1600 × 900.

## End-to-end check without speech models

A fresh portable profile imported `epub2_nested.epub` and `epub3_two_ids.epub`.
The first book received a chapter edit and a bookmark at a search match in
chapter two. Moving back through history initially lost keyboard focus during
loading. After the fix, `Ctrl+A` and copying the changed text worked immediately
after the jump. `document_selection_works_after_a_slow_chapter_change` covers it.

The check continued forward, set two pages and 28 pt, disabled automatic chapter
changes and added a favorite and collection. The second book kept 20 pt and
inherited the global chapter toggle. After restart and restore into a fresh
profile, saved data, dictionary, chapter, edits and original export matched.
egui copy output was inspected before transfer to the Windows clipboard.

## Packaged Windows app at 100% scaling

The following checks passed in isolated profiles using Windows UI Automation
(UIA) and messages directed to the test windows.

| Check | Result |
| --- | --- |
| `packaging/check-startup.ps1` with `epub2_nested.epub` | Path with spaces and an umlaut. Window visible in 430/358 ms without/with `portable.flag`. Working set after four seconds: 146.0/146.1 MiB. Both exited with code 0 and saved positions correctly. |
| `tests/windows_acceptance.py` | All four languages: added bookmark, closed name field, searched, checked four results, list and stable heading position. Document accessible after dismissal; bookmark persisted after restart. Test keys: F and B. |
| `tests/fullscreen.py` | `F11` from normal and maximized windows to 2560 × 1440. `Esc` or `F11` restored window size and maximized state. |
| Additional UIA checks in four languages | At 1600 × 900: chapter auto-scroll button, centered Reset, aligned headings and sliders, complete final shortcut row, adjacent dictionary rules and combined search/filter row. Reset and Auto-scroll accessible at 400 × 620. Disabled chapter changes persisted after exit. |
| Native backup dialogs (German) | Selected a folder with spaces. Verified ZIP database, state and dictionary. Cancellation preserved the profile. Confirmation kept the previous profile and restored positions and rules. |

## Performance

- Synthetic EPUB, about one million words in 100 chapters: **1.60 s** from
  launch to UIA detection of the reading area, 144.85 MiB working set. Read
  aloud to Pause button: **2.36 s**, including UIA overhead. Reader: 155.86 MiB;
  separate Pocket TTS process: 555.59 MiB. With `english/alba` at volume zero,
  checked auto-scroll speed, switch to volume, pause, resume, stop, process
  exit and saved listening position.
- `cargo test --locked --release --lib million_word_search_and_chapter_load -- --ignored --nocapture`:
  one million words, 100 chapters, 100 hits in 335 ms. Average chapter read
  and parse time: 1.56 ms.
- Earlier synthetic-book measurements: repeated page turns with cached layout
  averaged 0.26–0.30 ms CPU time, chapter changes 32.6 ms. Peak test working
  set was 41.29 MiB. These figures exclude GPU output and the speech process.

## Pending checks

- Mouse and keyboard search, bookmarks and full screen in all four languages
  at high Windows scaling, including narrow windows.
- NVDA or Narrator focus, announcements and operation of the shelf, text,
  dialogs and read-aloud.
- Human listening for dialogue, quotes, ellipses, selections, chapter transitions
  and highlight synchronization at different speeds. Muted runs cannot assess these.
