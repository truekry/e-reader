# e-reader 1.0.0 for Windows x64

The first stable release lets you organize, read, edit and listen to books
offline. The interface and read-aloud support English, German, French and Spanish.

[User guide](https://github.com/truekry/e-reader/blob/main/packaging/README-portable.md) ·
[Install voices](https://github.com/truekry/e-reader/blob/main/packaging/tts/languages/README.md) ·
[System requirements](https://github.com/truekry/e-reader/blob/main/docs/SYSTEM-REQUIREMENTS.md)

## Getting started

1. Download `e-reader-1.0.0-windows-x64.zip` from **Assets**. Extract the entire
   archive into a writable folder and run `e-reader.exe`. You need Windows 10
   version 1809 or later or Windows 11 (x64) and an OpenGL graphics driver.
2. Drag books onto the shelf or choose **Import book**. Supported formats include
   DRM-free EPUB, PDF with a text layer, DOCX, ODT, TXT, Markdown and HTML.
3. Click a cover to read. Press `Ctrl+F` to search, `Ctrl+B` to bookmark a
   passage and `F11` for full screen. The ZIP includes a manual in `README.md`.

## What's in 1.0

- **Library:** Search by title, author, series or tag. Mark favorites, create
  collections and export the original file or the edited EPUB separately.
- **Reading:** Scroll manually or automatically, turn one or two pages at a time
  and choose whether to continue across chapters. Each book remembers its own
  fonts, layout and colors.
- **Read aloud:** Follow the highlighted sentence, move between sentences,
  listen to a selection, adjust pronunciation and set a sleep timer in minutes
  or for the end of the chapter. Pocket TTS runs locally. It requires AVX2,
  an audio device and about 220 MB per language plus voices. Install the model,
  tokenizer and voices separately using the guide above.

## Changes since 1.0.0-rc.1

- **Book details** fills the window. Save the title, author, description,
  tags and collections together.
- Preview pronunciation in all four languages. The ZIP adds French and Spanish
  configurations. The reader suggests an installed voice for the book's language.
- Manual scrolling and page turns stay locked during playback and pauses.
  Choose **Stop** to move freely. Search and bookmark jumps still work.
- A second launch using the same data folder displays a notice. Import more
  books through the window that is already open.

## Updating and backups

1. In 0.10.0 or later, choose **Back up library**. The ZIP contains
   `library.sqlite3`, `state.json` and optional `pronunciation.json`. With
   earlier versions, close the reader and back up the entire data folder manually.
2. Close all older versions and keep their program folders and profiles for
   rollback. Extract 1.0.0 to a **new folder**.
3. For portable use, copy `data` beside the new EXE and keep `portable.flag`.
   If you used `%APPDATA%\e-reader`, remove the **new** `portable.flag` before
   the first launch. Copy your folders under `tts\languages` separately. Keep
   the new engine and all four configuration files under `tts\config`.
4. Check your books, positions and voices. **Restore backup replaces the entire
   current profile.** The previous files move to `e-reader-previous-…` beside
   the data folder. To roll back, use the older version with its saved profile.

## Known limitations

The reader reflows text. Fixed layouts, full CSS, DRM and OCR for scanned
pages are unsupported. The profile lock applies on the same computer starting
with 1.0.0. Close older versions first. Human listening checks for screen readers
and speech, and tests at high display scaling on physical monitors, are pending.
See [known limitations](https://github.com/truekry/e-reader/blob/main/docs/LIMITATIONS.md)
and the [test report](https://github.com/truekry/e-reader/blob/main/docs/TEST-REPORT-1.0.0.md).
