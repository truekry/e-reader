# Test report · 0.6.0-alpha.3 · Windows x64 · December 26, 2026

The preview adds search, bookmarks and full screen. As in 0.5.0,
double-clicking text opens the chapter editor.

| Check | Result |
| --- | --- |
| `cargo test --locked` | 417 passed, 4 ignored by default (helper process, two audio tests and performance test). |
| `cargo fmt --all -- --check` and `cargo clippy --locked --all-targets -- -D warnings` | Passed. |
| Release `million_word_search_and_chapter_load` | 100 hits in 100 chapters and one million words in 284 ms, without a GUI. |
| `packaging/check-startup.ps1` with `the-stars-revolt.epub` | Window visible in 396 ms (AppData) and 293 ms (portable). Both saved the position and exited with code 0. |
| `python tests/fullscreen.py dist/e-reader-0.6.0-alpha.3-windows-x64/e-reader.exe` | Normal and maximized windows recovered identical bounds after F11/Esc and F11/F11. |
| Upgrade of a copied portable 0.5.0 test profile | Original and edited sample EPUB preserved byte for byte. Position, volume and pronunciation entry retained. |
| egui input tests in DE/EN/FR/ES | Cross-chapter search in both directions, focus return, bookmarks and Escape priority passed at simulated scales from 100% to 200%. |

Pending: full mouse and keyboard checks at physical Windows display scales
in all four languages including full screen, bookmark persistence after edits
and restart, and navigation with active and paused speech. Highlight and jump
tests ran without sound because the workspace lacked models.
