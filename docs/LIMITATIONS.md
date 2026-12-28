# Known limitations · e-reader 1.0.0 for Windows x64

## Books and file formats

Imports are limited to **128 MiB per file**. Archives and chapters have
additional limits. Word counts approximate length using whitespace-separated
words. The reader reflows text to fit the window.

| Content | What to expect |
| --- | --- |
| EPUB 2 and 3 | DRM-free books only. Supports headings, paragraphs, lists, quotations, bold, italics and inline `font-weight` and `font-style`. Stylesheets and fixed layouts are unsupported. Tables become consecutive text blocks. |
| PDF | Requires a text layer. Run OCR on scans first. Columns, tables, special characters and reading order may change. |
| PDF, Office, HTML and Markdown | Conversion may omit images or formatting. Original page layout is not preserved. |
| Embedded fonts | One family of valid local, unencrypted TTF/OTF files, at most eight files and 16 MiB total. Available system fonts selected by the user take priority. Missing styles use substitutes or synthetic italics. Invalid or obfuscated fonts fall back to the built-in serif font. |
| Images | Up to 24 local PNG, JPEG or SVG images per chapter. Raster images: at most 4,096 pixels on either edge and 8 million pixels total. SVG: up to 2 MiB, depth 64, no DOCTYPE. The reader rasterizes SVG without loading referenced external or embedded images. |
| External resources | The reader does not retrieve remote book resources. DRM, MOBI and AZW are unsupported. |

Chapter editing uses plain text. The editor tries to retain existing headings
and inline formatting. New paragraphs are unformatted. Major or unusual edits
can remove formatting, links, images or anchors in changed paragraphs. You
can export the complete original separately.

## Page layout and colors

Scroll, single-page and two-page layouts use the current font and window.
Pages break at line or block boundaries. An oversized line or image gets
its own page. The last spread may show one page. Changes to the font, mode
or width keep the passage visible but can change the page count.

- **Auto-scroll** is available in Scroll mode at 10–300 px/s (default 40).
  It pauses for image zoom, footnotes and pointer interaction. The lower right
  slider and volume shortcuts then control speed. Starting speech ends auto-scroll.
- **Switch chapters automatically** defaults to on. When disabled, scrolling
  and page turns stop at chapter boundaries, as do auto-scroll and speech.
  Chapter controls and explicit resume after a chapter timer remain available.
- **Hyphenation** uses a rule for Latin-script words of at least five letters,
  excluding acronyms and numbers. It has no language dictionary. Very wide
  words can break at any position.
- **Book profiles** start with global defaults. Each saves mode, font, size,
  line height, width, margins, justification, hyphenation, paragraph and
  letter spacing and custom book colors. Theme (including Sepia), cover size,
  interface language, general speech settings, auto-scroll and shortcuts are global.
- Custom colors affect only the reading surface. The chosen background stays
  fixed. Text, links and highlights may change for contrast. Text targets at
  least 4.5:1 and highlights 3:1. Automatic text color aims for 7:1.

## Search, navigation and progress

- Search works within individual paragraphs, skips unreadable chapters and
  shows up to 10,000 hits. Back and Forward keep up to 256 entries each for
  the open book. Switching books or restarting clears history.
- Chapter weights use word counts, with a minimum of one for empty or unreadable
  chapters. The percentage slider in **Go to** waits for background counting.
  A chapter jump opens the start of the chapter.
- The strip along the bottom of the title bar uses 220 words/minute for
  reading and 150 times the speech rate for listening. The title uses whole
  minutes. The tooltip and **Go to** show complete chapter and book estimates
  in all four languages even in narrow windows: zero, under one minute,
  rounded-up minutes or hours and minutes from 60 minutes.
- Local footnote links marked `noteref` or `doc-noteref` preview the target
  paragraph as text. Loaded text stays visible. Missing or unreadable targets
  show a notice. Other internal links jump directly.
- Click an image to zoom. `Esc` or a click in the reading area dismisses zoom
  without activating controls, links or page turns underneath.

## Keyboard and accessibility

`Tab` reaches the reading area, links, footnotes, images, search results and
bookmark actions. `Enter` activates them. Use `Shift+Tab` to go back. Confirm
bookmark renames and deletions or cancel with `Esc`. Use `Enter` or `Space` to
open a focused book and `Shift+F10` or the Menu key for the book or text menu.
Arrows, `Enter` and `Esc` navigate filters, sorting, menus and dialogs. `Esc`
closes the top menu before Settings and returns focus to the document.

Selection stays within the loaded chapter's displayed text. `Ctrl+A` selects it,
`Ctrl+C` copies it and **Read aloud selection** plays it. Hold `Shift` with
Left/Right for characters (including combined characters), Up/Down for lines
or Home/End for paragraphs. Add `Ctrl` to select by word or to the chapter
boundaries. `Alt+Shift+Left/Right` navigates history.

At 360 × 420 during playback, the chapter timer uses an icon with a localized
tooltip and accessible name. Use `Alt+Left/Right` or **Contents** for chapters
until there is room for the arrows. Windows accessibility uses egui's AccessKit
integration. Real screen readers, high Windows display scaling and listening
quality still need human verification.

## Read aloud

Pocket TTS supports `english`, `german`, `french` and `spanish`. It requires
AVX2, an audio device and separately installed voice files. No audio export,
voice cloning or Windows system voice integration is available.

- Sentence detection is approximate. Abbreviations and long sentences may
  cause unexpected pauses. Isolated quotes, ellipses and selections containing
  only punctuation are skipped. Adjacent sentences keep their positions and
  pauses. Pronunciation depends on the voice.
- The reader applies the chosen speed (0.5×–2.0×) at playback start. WSOLA
  time stretching aims to preserve pitch but can produce artifacts.
- Book voices are independent of the global choice. The EPUB language can
  preselect a matching installed voice without saving it. The reader retains
  and reports a missing saved voice. It cannot reliably detect compatible
  voices filed under the wrong language.
- Manual scrolling and page turns are locked during playback and pauses until
  **Stop**. Search and bookmark jumps take priority for reading while listening
  progress continues. Without a jump, repeated saves preserve the spoken
  sentence. Playback resumes there if the reading position still matches its
  chapter and sentence. Otherwise it starts at the visible text.
- Playback normally skips unreadable or empty chapters and continues into the
  next readable chapter. It ends at the end of the book or selection and on a
  manual chapter change.
- A timed sleep interval counts down from its start. **Stop at chapter end**
  replaces the 5–60 minute choice and pauses before an automatic transition
  without loading the next chapter. **Resume** advances once to the next
  readable chapter. Normal continuation then applies. Stop, jumps and errors
  cancel the one-time pause. Neither timer setting survives restart.

## Profile and library

The **unencrypted** database holds imported originals and any additional
reading copies. Changes require temporary space. Back up the profile before
upgrading. Starting with 1.0.0, only one instance on the same Windows computer
can use a given data folder. A second launch shows a notice and skips any
file argument. Other computers, older versions and external tools bypass this lock.

Deleting a book removes the stored copies, reading and listening positions,
bookmarks, voice choice, reading profile and library record. The original source
file and accumulated global reading time and word counts remain.

**Book details** saves title, author and description to the database first,
then organization to the profile. If the second step fails, the book changes
remain saved. The editor stays open and reports the error. Changes to
organization alone leave the EPUB intact.

### Organization and migration

- Favorites, genre, series, volume, language, tags and collections live in
  `state.json` and stay out of exported EPUBs. Only language is populated from
  EPUB metadata. Genre, series and language are trimmed free text up to 80
  characters; control characters become spaces.
- Tags and collection names allow 40 characters and 40 entries of each kind
  per book, with case-insensitive duplicate removal. The global collection list
  has no fixed limit. Empty collections disappear. Volumes run from 0 to 9999.
  Unnumbered volumes (0) follow numbered ones.
- Status is automatic. **Unread** means no opening or progress. **In progress**
  follows opening or positive progress. **Read** starts at 99.5% or on recorded
  completion and persists across reopening.
- Filters combine. Language matches exactly, ignoring case. Search covers
  title, author, series, genre, tags and collections, excluding description and
  language. Filters, search and sorting last only for the session.
- The first library synchronization adds `book_language` to `library.sqlite3`.
  For each missing row it reads the edited copy or original once, saving
  trimmed lowercase `dc:language` up to 32 characters. Missing values and
  unreadable books get an empty marker to avoid repeated reads. A language
  already in `state.json` wins. No ISO list validation is performed.
- For books from 0.5.0–0.9.0, a positive `books.last_read` supplies a missing
  `opened` date regardless of language metadata. Those books start in progress.
  Unopened books remain unread. Earlier reading time, words, speed and completion
  are unknown. Progress starts at zero; organization, collections and statistics
  start empty. Other data is retained.

## Reading statistics

The app stores global `reading_seconds` and `words_read`, plus progress,
opening and completion dates per book. There is no daily breakdown, separate
listening total or reset command.

1. Counting requires a focused window, a loaded book and an idle library.
   The editor, Settings, tools, **Go to**, notes, image zoom, library errors,
   dialogs, popups and menus suspend counting. Losing focus resets the reference
   position. Returning establishes a new baseline without crediting skipped words.
2. Any input, including mouse movement, refreshes the 120-second limit. Each
   interval ends at `min(now, last_activity + 120 s)`. Fractional time accumulates
   in nanoseconds. After the limit, no more time, words or progress count until
   input resumes. The active portion up to the limit counts once.
3. During `Playback::Paused`, a key, click or wheel event enables counting again
   from the following evaluation. Mouse movement alone is insufficient. Leaving
   the pause or reading area clears this override. Active speech tracks like reading.
4. `words_between` counts whitespace-separated words traversed across blocks
   within one chapter. Backward or stationary movements and jumps of more
   than 500 words add zero. Moving back never subtracts words. A jump still
   establishes a new baseline. Opening a book, changing chapters or becoming
   inactive clears the baseline and progress tracking state.
5. Average speed is `words_read × 60 / reading_seconds`, rounded to the nearest
   integer and capped at `u32`. It appears after 60 seconds; until then the
   display shows a dash. Time uses seconds, whole minutes, then hours and minutes.
6. Progress uses the word-weighted position. A short chapter that fits entirely
   on screen can report 100% immediately. While the visible position is at the
   start, this alone cannot complete it. Progress tracking needs a forward
   change above 0.0001 and at most 35%, or an explicit key, click or wheel
   event. Larger jumps alone are insufficient. Status can lag behind navigation
   via search, contents or scrollbar. Finished books count once per book with
   a completion date or **Read** status.

## Backup, validation and recovery

The unencrypted ZIP contains at most three entries. `library.sqlite3` is an
uncompressed, consistent `VACUUM INTO` snapshot. `state.json` and optional
`pronunciation.json` use Deflate. The archive and database are each limited
to 2 GiB and each JSON file to 16 MiB, with a corresponding total extraction
limit. Models, voices and unrelated files are excluded.

Close older versions first and close the current app before copying files by
hand. Backups and restores require a writable profile, an idle library and
no pending saves or dialogs. Restore also requires the shelf with no book,
editor or opening operation active.

- **Space:** There is no advance disk-space check. A temporary
  `e-reader-backup-work-*` folder holds the snapshot and ZIP before cleanup.
  Allow roughly twice the profile size at the destination. Restore needs space
  beside the data folder for `e-reader-restore-*` and `e-reader-previous-*`.
- **Archive checks:** Encrypted entries, duplicates, directories, links and
  unexpected names are rejected. The state must use version 1 with valid fields,
  the dictionary must load and the database must pass integrity, foreign key
  and schema checks (`books`, `files`, optional `book_language`, no views or
  triggers). Backups from 0.9.0 without a dictionary or language table work.
- **Preconditions:** Existing SQLite sidecars (`library.sqlite3-journal`,
  `library.sqlite3-wal`, `library.sqlite3-shm`) stop restore before changes.
  They are never automatically deleted. Nonregular files at managed paths
  also stop replacement.
- **Replacement:** Restore replaces the entire managed profile, including
  preferences, positions, bookmarks, voices, reading profiles, organization,
  collections, statistics and pronunciation. Unrelated files stay in place.
  A missing dictionary in the ZIP moves the old dictionary to the previous
  folder and leaves the new profile without rules.
- **After success:** The previous profile remains in `e-reader-previous-*`
  until manually removed. To return to it, close the app, set aside the
  current managed files and copy back the database, state and any dictionary.
  Verify before deleting the previous folder.
- **Incomplete rollback:** On replacement failure the app tries to reverse
  the swap. If that fails, `backup::install` supplies a structured
  `recovery_path` pointing to `e-reader-previous-*`. The app uses that field
  to set `persist_locked` and stop automatic writes. Old and new files may
  be split between folders. **Back up and inspect the data folder, the named
  previous folder and all restore folders separately before replacing anything.**
