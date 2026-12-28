# Test report · 0.8.0 · Windows x64 · December 27, 2026

Focused Windows workflow tests, `cargo fmt --all -- --check` and
`cargo clippy --locked --all-targets -- -D warnings` passed locally.
Three temporary Pocket TTS checks ran separately from CI.

| Check | Result |
| --- | --- |
| Sleep timer | Keyboard operation and cancellation worked in headless egui. |
| Sentence controls | Playing and paused states at widths 360–1000 in DE/EN/FR/ES, including the corrected narrow pause controls. |
| Preview and selection | Preview limited to 120 characters. Selection covered umlauts, links, chapter sentences and selected sentences. |
| Isolated rate tests | 220 and 440 Hz tones at 0.5×–2×, bit-identical at 1×. Output blocks up to 2,400 frames. |
| Pocket TTS, `english/alba`, WinMM, app volume 0 | Three windowless tests passed. Start index 1 emitted events 1 and 2. Playback from the second sentence took 6.750 s at 1× and 3.450 s at 2×. No events during a 1.2 s pause; resume worked. |
| Headless ReaderApp with a real worker | Two automatic transitions (1→2→3). Simulated timer expiry held progress for 1.410 s before resume. After normal drop and reopening with Storage, speech resumed at chapter 3, sentence 2. Selection played two of five sentences, then returned to Idle in that chapter. |
| `stop_keeps_last_heard_sentence_and_resume_survives_storage_roundtrip` | Passed after correction. The last sentence survived multiple frames, repeated saves, closing and restart. Deliberate jumps took precedence. |

Listening quality, screen/audio synchronization, desktop checks and the full
1.0 candidate review remained pending.
