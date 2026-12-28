# e-reader 0.9.0 for Windows x64

## Reading and navigation

- **Page layout:** Under **Settings → Typography → Reading mode**, choose
  **Scroll** (default), **Single page** or **Two pages**. Turn pages with the
  wheel, arrow keys, Page Up/Down or a click near either edge. A final spread
  may contain just one page. Turning past a boundary opens the beginning of
  the next chapter or the end of the previous one. Changing the mode, font
  or window width keeps your place as the pages reflow. Links, footnotes,
  images and dragging to select take priority over page turns.
- **Auto-scroll:** In Scroll mode, enable it under **Settings → Typography**.
  Choose 10–300 px/s (default 40). It continues across chapters, stops at
  the end of the book and pauses for zoom, footnotes, dragging and read-aloud.
- **Go to:** Press `Ctrl+G` or right-click the progress strip at the bottom of
  the title bar. Enter a chapter number or percentage (0–100%). Left-click
  the strip to jump directly. **Back** and **Forward** (`Alt+Shift+Left/Right`)
  track jumps via search, contents, bookmarks, internal links, footnotes and
  progress. **Return to reading position** returns to the point before the
  first jump. History lasts while that book is open. `Alt+Left/Right` still
  changes chapters. Reassign commands under **Settings → Keyboard shortcuts**.
- **Progress:** Chapters contribute according to word count. The title bar
  shows the chapter, percentage and remaining reading and listening time for
  the chapter and book. Estimates use 220 words/min for reading and 150 words/min
  multiplied by speech rate for listening. The title bar uses whole minutes.
  The tooltip and **Go to** show full details even in narrow windows: zero,
  under one minute, rounded-up minutes or hours and minutes from one hour.
- **Footnotes:** Local `epub:type="noteref"` and `role="doc-noteref"` links
  preview the target paragraph. **Go to** adds the jump to history. **Close**
  or `Esc` dismisses the preview. Loaded text stays visible. Missing or
  unreadable targets show a notice. Other internal links jump directly.
- **Images:** Click an image to fit it to the window. Press `Esc` or click the
  reading area to close it. The background stays still and the closing click
  cannot activate controls underneath. Unreadable images show alternative text
  or a placeholder.

## Typography and book profiles

**Settings → Typography** adds justification, hyphenation, paragraph spacing
(0.5×–2.5× in steps of 0.05, default 1.0×) and letter spacing (0–4 px in steps
of 0.1). Hyphenation uses a conservative rule for words of at least five letters
and may differ from language-specific conventions. **Appearance** adds Sepia
and custom reading-area colors. The reader adjusts text, links and highlights
for contrast without changing dialogs or toolbars. All four interface languages
include the new controls.

An available system font takes priority over an unencrypted embedded TTF or
OTF family (up to eight files, 16 MiB total). The built-in serif font is the
fallback. Local SVG rendering is limited to rasterization. Inline CSS supports
`font-weight` and `font-style`. Stylesheets are ignored and table cells appear
as consecutive passages. See [format limits](https://github.com/truekry/e-reader/blob/main/docs/LIMITATIONS.md).

Each book saves its mode, font, size, line height, width, margins, justification,
hyphenation, spacing and text/background colors. Books start with the current
global defaults and keep independent profiles until deletion. Theme, cover
size, language, global speech controls, auto-scroll and shortcuts remain global.
Pocket TTS works as in 0.8.0. Install models, tokenizers and voices separately.

## Upgrading from 0.5.0–0.8.0

1. Close all instances. Back up the old program folder, `data`, `portable.flag`
   and `tts\languages`. Without the flag, back up `%APPDATA%\e-reader`.
   Keep the unencrypted database and settings outside the new program folder.
2. Extract the ZIP to a new writable folder. Put a **copy** of the profile in
   `data` beside the EXE. Keep `portable.flag` and copy your language folders
   separately. `state.json` still uses schema 1. Missing fields take defaults;
   a missing `reading_profiles` map starts empty.
3. Compare original exports, edited chapters, reading positions, preferences,
   bookmarks, pronunciation rules and voice choices. Existing books inherit
   the old settings when first opened. New shortcuts preserve prior bindings.

To roll back, close 0.9.0, save the new profile separately and run the previous
EXE with its original profile. Older versions can discard profiles, layout,
colors, auto-scroll and Sepia or reset settings entirely. Version 0.5.0 can also
drop bookmarks. `pronunciation.json` and your models remain separate.
