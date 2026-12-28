# e-reader 1.0.0 · Windows user guide

[System requirements](../docs/SYSTEM-REQUIREMENTS.md) ·
[Release notes](../docs/RELEASE-1.0.0.md) ·
[Install voices](tts/languages/README.md) ·
[Known limitations](../docs/LIMITATIONS.md)

## Start reading

1. Extract the entire ZIP into a folder you can write to. To use an existing
   profile, read [Updates and recovery](#updates-and-recovery) before launching.
2. Run `e-reader.exe`. Drag one or more books onto the shelf or choose
   **Import book**. The reader accepts DRM-free EPUB, PDF with text, DOCX,
   ODT, TXT, Markdown and HTML. It stores a copy in the library.
3. Click a cover to open the book at your last reading position. Choose
   **Library** to return to the shelf.

You can also pass a file path to `e-reader.exe` to import and open a book.
If another instance already has this data folder open, a notice appears and
the second launch skips the import. Drop the book onto the open shelf instead.

Drag the title bar to move the window. Double-click it to maximize or restore.
`F11` toggles full screen. Move the pointer to the top edge to reveal the
toolbars. `Esc` closes the top menu first, then Settings and returns focus to
the book. With no menu open, it clears the selection before leaving full screen.

## Organize your library

Search by title, author, series, genre, tag or collection. Combine **Language**,
**Status**, **Collection** and **Favorites** filters. Choose **Clear filters**
to start over. Sort by title, word count, date added, series or last read.
Series volumes sort numerically. Change cover size in **Settings → Typography**.

Right-click a cover and choose **Book details**. You can edit the title,
author and description alongside **Organization**:

- Mark a **Favorite**, enter a genre and set the series and volume. Use 0
  for an unnumbered volume.
- Enter a language and separate tags with commas. New imports use the EPUB
  language when available. Existing books pick it up once unless you've set it.
- Check collections or enter a name under **New collection** and click **Add**.
- Choose **Save** to apply everything together. Your progress and dates stay
  intact. If saving the organization fails after saving the book details,
  the editor stays open so you can retry.

Covers show favorites, progress and the last-read date. Books start **Unread**.
Opening a book or making progress changes its status to **In progress**.
At 99.5%, the book becomes **Read** and keeps that status when reopened.
For older libraries, a last-read date counts as a previous opening, even
without language metadata. The reader makes no estimates for past reading
time, words, speed, progress or completion.

### Statistics

Choose **Statistics** on the shelf to see active reading time, estimated
words per minute and finished books. The reader counts while the window has
focus and the book is unobstructed. Menus, dialogs, Settings, editing and
image zoom suspend counting. After 120 seconds without input, counting stops
until the next input. Skipped words are excluded. Paused speech only counts
if you actively continue reading.

Only forward reading counts, up to 500 words per step. Jumps, backward
movements and chapter changes add no words. The reader avoids recounting from
the chapter start. Average speed appears after one minute of reading.

## Adjust the reading view

Open the gear icon. Under **Typography**, select **Scroll**, **Single page**
or **Two pages**. Choose a reading font, size, line height, column width,
margin, justification, hyphenation, paragraph spacing and letter spacing.
If the selected Windows font is unavailable, the reader tries embedded
TTF/OTF fonts and then the bundled serif font.

- **Scroll:** Use Up/Down for smooth line scrolling or Page Up/Down for
  larger steps. Toggle **Auto-scroll** in the chapter toolbar. The lower
  right slider and `Ctrl+Up/Down` then control speed (10–300 px/s).
  Starting speech disables auto-scroll and restores volume control.
- **Pages:** Use the wheel, arrows, Page Up/Down or click near either page edge.
- **Chapters:** Turn off **Switch chapters automatically** under **Typography**
  to stop scrolling, page turns and playback at chapter boundaries. The chapter
  buttons and `Alt+Left/Right` still work.

Under **Appearance**, choose System, Light, Dark, OLED or Sepia and set the
highlight color. Custom text and background colors affect the reading area.
The app adjusts contrast when necessary. Font, layout, mode and book colors
are saved per book. Theme, cover size, interface language, auto-scroll,
general speech settings and shortcuts apply across the library.

## Find your place

| Action | How |
| --- | --- |
| Search | `Ctrl+F` searches the reading copy. Use `F3` or `Shift+F3` to move between matches. Use `Tab` and `Enter` to open the result list and individual hits. |
| Add a bookmark | Press `Ctrl+B` at the passage you want to keep. You can give it a name. |
| Manage bookmarks | In **Contents → Bookmarks**, double-click a bookmark to jump, even with text selected. Right-click for actions or use `Tab`/`Shift+Tab` to reach Rename and Delete. Press `Enter`, confirm the name or deletion, or cancel with `Esc`. |
| Go to a chapter or percentage | Press `Ctrl+G` or right-click the progress strip at the bottom of the title bar. Left-click the strip to jump directly. |
| Retrace your steps | `Alt+Shift+Left/Right` moves back or forward through jumps via search, contents, bookmarks, links, footnotes and progress. **Return to reading position** returns to the place before the first jump. |
| Open a footnote | Follow the reference to preview the linked paragraph. Choose **Go to** to visit it. Missing targets show a notice. |
| Enlarge an image | Click the image. Click the reading area or press `Esc` to close it. The closing click cannot activate a link, page turn or button beneath it. |

Hover over the progress strip or open **Go to** for chapter and book progress,
including on narrow screens. Estimated remaining times use 220 words/minute
for reading and 150 words/minute multiplied by speech rate for listening.

## Select, edit and export text

Drag across lines and paragraphs. Double-click to select a word or triple-click
for a paragraph. Right-click the selection and choose **Copy**, or press
`Ctrl+C`. Plain text keeps paragraph breaks and omits visual line wraps.

Right-click in a book and choose **Edit chapter**. Separate paragraphs with
a blank line. The editor preserves existing headings and inline formatting
where possible. New paragraphs use plain text. `Ctrl+S` saves the chapter and
returns to reading. `Esc` cancels and asks before discarding changes.

In **Book details**, choose **Export original** for the imported file in its
original format, or **Current EPUB** for the reading copy with your edits.
Deleting a book removes both library copies and its saved positions, bookmarks
and reading profile. Your source file remains unchanged.

## Keyboard navigation

Use **Settings → Keyboard shortcuts** to change bindings. Use `Tab` or
`Shift+Tab` to move focus, arrows to navigate and `Enter` to activate a control.
On the shelf, `Enter` or `Space` opens a focused book. Sorting and filters also
work from the keyboard. `Shift+F10` or the Menu key opens the context menu
for the focused book or reading area.

Tab to the reading area, links, footnotes and images. Press `Enter` to
activate and `Esc` to dismiss zoom. With the reading text focused:

| Shortcut | Selection |
| --- | --- |
| `Ctrl+A` | Readable text in the current chapter |
| `Shift+Left/Right` | One character, including combined characters |
| `Ctrl+Shift+Left/Right` | One word |
| `Shift+Up/Down` | One line |
| `Shift+Home/End` | To the start or end of the paragraph |
| `Ctrl+Shift+Home/End` | To the start or end of the chapter |

Windows accessibility uses AccessKit. Screen reader announcements, listening
quality and high display scaling on physical monitors still need human review.

## Read aloud

Follow the [voice installation guide](tts/languages/README.md) first. The ZIP
includes Pocket TTS. Download models, tokenizers and voices separately. You'll
need AVX2 and an audio device.

1. Open **Settings → Read aloud**. The info button shows installation status.
   Choose **Rescan**, select a voice and enter a test sentence of up to
   120 characters, including pasted text. An umlaut counts as one character.
   The preview includes unsaved dictionary rules. Text previews for all four
   languages and the dictionary work without installed voices.
2. Set **Speech rate** from 0.5× to 2.0× in steps of 0.05. Pitch is kept as
   close as possible to the original. Some voices can produce artifacts.
   Set pauses for sentences, explicit line breaks and paragraphs separately.
3. Choose a voice with a book open to save it for that book. For books without
   a saved choice, the reader suggests a matching installed English, German,
   French or Spanish voice. The global voice stays unchanged.
4. Press `Ctrl+R` to start. Right-click a passage for **Read aloud from here**,
   or choose **Read aloud selection** to stop at the selection end. Isolated
   punctuation, including quotes and ellipses, is skipped while neighboring
   sentences retain their positions and pauses.

Use `Ctrl+P` to pause or resume and `Ctrl+S` to stop. Adjust volume in Settings,
at the lower right of the chapter or in 5% steps with `Ctrl+Up/Down`. Use the
sentence arrows even when paused. Narrow windows show icons with tooltips.
Manual scrolling and page turns remain locked during pauses until you stop.
Search and bookmark jumps take priority over the listening position. Each book
remembers its last spoken sentence. After restart, speech resumes there if
the reading position still matches that chapter and sentence.

### Sleep timer

Playback normally continues into the next readable chapter. It stops at the
end of a book or selection, on a manual chapter change or when you open Settings.

- Choose **Sleep timer** and 5, 10, 15, 30 or 60 minutes. The toolbar shows
  the remaining time. Playback pauses when the timer expires.
- **Stop at chapter end** pauses before the next automatic chapter change.
  The next chapter stays unloaded until you choose **Resume**. Playback then
  starts in the next readable chapter and continues normally.
- Cancel either choice in the timer menu. At 360 × 420 the timer appears as
  an icon with a localized tooltip and accessible name. Use `Alt+Left/Right`
  or **Contents** for chapters until the window is wide enough for the arrows.

## Back up and restore your library

**The library and backup ZIP are unencrypted and contain your books.** Keep
backups outside the program and profile folders, ideally on another drive.
Close other versions and check available space yourself. Allow roughly twice
the profile size at the backup destination. Restore needs room beside the data
folder for extracted files and the previous profile.

Choose **Back up library** on the shelf and select a folder. The reader creates
`e-reader-backup-<PID>-<…>.zip`. Both backup and restore require a writable
profile. Wait for imports and saves to finish.

| File | Contents | Limit |
| --- | --- | --- |
| `library.sqlite3` | Original and edited books, metadata and covers in a consistent snapshot | 2 GiB |
| `state.json` | Preferences, reading profiles, bookmarks, reading and listening positions, voice choices, organization, collections and statistics | 16 MiB |
| `pronunciation.json` | Custom and edited pronunciation rules, if present | 16 MiB |

The archive limit is 2 GiB and three entries. Copy models and voices under
`tts\languages` separately. Unrelated files are excluded.

**Restore backup replaces the entire current profile.** Close the book and
editor, return to the shelf, select the ZIP and confirm. After validation,
the app moves previous profile files to `e-reader-previous-…` beside the data
folder. Unrelated files and `tts` stay in place. If the ZIP lacks a dictionary,
the previous dictionary moves to the old folder and the restored profile
starts without rules.

## Updates and recovery

- **Profile location:** Keep `portable.flag` beside `e-reader.exe` for `data\`
  in the program folder. Without it, the reader uses `%APPDATA%\e-reader`.
  To move a portable installation, close the reader and copy the whole folder.
- **Update from 0.5.0 or later:** Save the old installation and profile. In
  0.10.0 use **⋯ → Back up library**; in 1.0 use **Back up library**. Versions
  0.5.0–0.9.0 require a manual copy after closing all instances. A manual restore
  ZIP must contain only the files listed above. A 0.10.0 profile works directly.
- **Install:** Close the app and extract the ZIP to a new folder. Copy `data\`
  for portable use. For AppData, remove the new `portable.flag` before launching.
  Copy your own `tts\languages` folders separately and keep the new engine and
  configurations. Check books, edits, positions and voices.
- **Return to an older version:** Save the current profile separately and run
  the old EXE with its saved profile. Versions through 0.9.0 may discard
  favorites, organization, collections, status and statistics when saving.
- **Undo a successful restore:** Close the app. Set aside the current managed
  files, then copy `library.sqlite3`, `state.json` and any `pronunciation.json`
  from `e-reader-previous-…` back into the data folder. Restart and verify the
  result before deleting the previous folder.

**If the app reports an incomplete rollback**, automatic writes are locked.
The previous folder may hold only part of the old profile. Back up the data
folder, the named `e-reader-previous-…` folder and any `e-reader-restore-…`
folders separately. Inspect all copies before replacing any files.
