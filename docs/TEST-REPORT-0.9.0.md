# Test report · 0.9.0 · Windows x64 · December 27, 2026

Focused Windows workflow tests for the library, `i18n_settings` and
`reader_pipeline` passed locally in Rust and headless egui.

| Area | Coverage |
| --- | --- |
| Reader | Single and double pages with keys, wheel and edge clicks. Position across mode, font and width changes. Auto-scroll speed and chapter boundaries. Highlights, selection, hyphenation, plain text, image zoom and footnotes. |
| App | Back, forward and return to reading position. Unequal chapter weights, percentage jumps and reverse calculation, book end, time estimates and speech rate. Two independent profiles, deletion and book voices. |
| Interface | Sepia, custom colors, font, spacing and modes at 400 px. Navigation shortcuts at narrow and wide sizes. Translation keys in DE/EN/FR/ES. |
| EPUB display and editing | Tables, inline CSS, local SVG and its limits, valid and damaged embedded fonts, fallback and edited copies. |

Desktop checks and full acceptance remained for the 1.0 release candidate.
