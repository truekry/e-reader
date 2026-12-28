# Test report · 0.7.0 · Windows x64 · December 26, 2026

Focused library and internationalization tests from the Windows workflow
passed locally. Headless checks examined egui's `CopyText` output.

| Check | Result |
| --- | --- |
| Selection | Dragged across visible lines, an umlaut, links and paragraphs. Double-click selected a word, triple-click a paragraph. |
| Context menu | Right-click retained the selection and access to Search, Bookmark and Edit chapter. |
| Copy | Menu, `Ctrl+C` and `Event::Copy` produced identical plain text without display wraps. Text fields kept their own copy action. |
| Clear selection | `Esc` cleared selection before exiting full screen. Chapter changes and `clear` reset it. |
| Voice preview | Typing and pasting accepted up to 120 Unicode characters. |
| Settings | Gear on the toolbar and narrow shelf, localized names and clicks in DE/EN/FR/ES. Wide shelf retained its text button. |

This was a focused run. Native clipboard, desktop mouse and high-DPI checks
remained for the full 1.0 release candidate review.
