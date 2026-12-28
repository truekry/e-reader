# Test report · 0.6.0-rc.1 · Windows x64 · December 26, 2026

The candidate covers full-text search, bookmarks, full screen, the sidebar
header, responsive shortcuts and sentence highlighting.

| Check | Result |
| --- | --- |
| `cargo test --locked` | 427 passed, 4 ignored (helper, two audio tests and performance test) before switching to focused tests. |
| `cargo fmt --all -- --check` and `cargo clippy --locked --all-targets -- -D warnings` | Passed. |
| Focused UI and app tests | At 256 pt in German both sidebar tabs and close button fit one row with full labels and accessible names. Focus order, panel retention and two-column shortcuts from 720 pt passed. Simulated `Control`, `Playing`, `SegmentStarted` and pause events preserved search and bookmark jumps despite new sentence notifications. |
| Release `million_word_search_and_chapter_load` | One million words in 100 chapters in 280.5 ms without a GUI. |
| Windows release ZIP | 26 files. SHA-256 `6a0b0318af169719cf7275f82b1f9b09e03fdbb4960ee9b8d08148d93ac30f61`. |
| `packaging/check-startup.ps1` with `epub2_nested.epub` | 325 ms (AppData) and 323 ms (portable). Both saved the position and exited with code 0. |
| `python tests/fullscreen.py` | Normal and maximized windows recovered identical bounds. |
| `windows_acceptance.py` twice in DE/EN/FR/ES | Passed via UI Automation with remapped single keys and no physical right-clicks. Bookmark survived restart. Sidebar and chapter bounds stayed stable with the result list open (1 of 4). |
| Windows debug build, German, 100%, 1650 × 1200 | Shortcuts: 2 × 780 pt. Dictionary: 2 × 776 pt. Delete icon: 24 × 24 beside checkbox. Voice panels: 791 × 428 each, both 653 high with a long sentence. |

Pending: audible playback and pause checks with an installed voice, and
high display scaling on Windows. Local tests simulated speech without models.
