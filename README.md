# e-reader

**A portable, offline ebook reader for Windows 10 and 11.** Keep your books,
edits and reading positions on your PC or a USB drive. Read at your own pace
or listen as e-reader highlights each sentence.

**[Download for Windows x64](https://github.com/truekry/e-reader/releases/latest)** ·
[User guide](packaging/README-portable.md) ·
[Install voices](packaging/tts/languages/README.md) ·
[What's new in 1.0](docs/RELEASE-1.0.0.md)

> **AI disclosure:** e-reader was built with GPT-6.3 Astra and DeepSeek 4.1 Flash.

![The library in light mode with 14 illustrated sample books, favorite stars, reading progress and filters](docs/screenshots/library.png)

## Open your first book

1. Under **Assets** on the [latest release](https://github.com/truekry/e-reader/releases/latest),
   download the Windows x64 ZIP. Extract the entire archive to a writable folder.
2. Run `e-reader.exe`. Drag files onto the shelf or choose **Import book**.
3. Click a cover. When you reopen the book, e-reader picks up where you left off.

Reading works without an account, internet access or speech models. You'll need
64-bit Windows 10 (version 1809 or later) or Windows 11 and an OpenGL graphics
driver. The interface is available in English, German, French and Spanish.

**Supported formats:** DRM-free EPUB 2 and 3, PDFs with a text layer, DOCX,
ODT, TXT, Markdown and HTML. Text reflows to fit the window. Images, tables
and reading order can change during conversion. Run OCR on scans before import.
[Format and size limits](docs/LIMITATIONS.md#books-and-file-formats)

## Make each book comfortable to read

| [**Scroll with the contents open**](docs/screenshots/reading.png) | [**Turn two pages at a time**](docs/screenshots/pages.png) |
| :---: | :---: |
| [![A chapter of The Morning Ferry in Sepia with the table of contents open](docs/screenshots/reading.png)](docs/screenshots/reading.png) | [![The same chapter in dark mode across two pages](docs/screenshots/pages.png)](docs/screenshots/pages.png) |

Choose **Scroll**, **Single page** or **Two pages**. Set the font, margins,
line spacing and colors for each book. For hands-free reading, turn on
**Auto-scroll** and adjust the speed with `Ctrl+Up/Down`.

Search across chapters, open a footnote or follow an internal link. Use
`Alt+Shift+Left` to retrace a jump, or choose **Return to reading position**
to go straight back to where you were reading.

## Organize and edit your library

| [**Book details**](docs/screenshots/details.png) | [**Typography and page layout**](docs/screenshots/typography.png) |
| :---: | :---: |
| [![Book details with title, cover, series, tags, collections and export options](docs/screenshots/details.png)](docs/screenshots/details.png) | [![Typography settings for fonts, spacing, page layout and automatic chapter changes](docs/screenshots/typography.png)](docs/screenshots/typography.png) |

- Find books by title, author, genre, series or tag. Sort volumes in order,
  filter by reading status or create a collection for your next trip.
- Right-click a cover and choose **Book details** to update the title,
  author, description and organization together.
- To fix a typo, right-click the text and choose **Edit chapter**. Export
  the original file or save your edited copy as an EPUB. The source file stays intact.

## Listen offline

| [**Follow the current sentence**](docs/screenshots/listening.png) | [**Choose a voice and pace**](docs/screenshots/voices.png) |
| :---: | :---: |
| [![Dark reading view with the spoken sentence highlighted and sleep timer, pause and stop controls](docs/screenshots/listening.png)](docs/screenshots/listening.png) | [![Read-aloud settings with an English voice, speech rate, pauses, preview and pronunciation dictionary](docs/screenshots/voices.png)](docs/screenshots/voices.png) |

The ZIP includes **Pocket TTS** and configurations for English, German, French
and Spanish. Read-aloud requires an AVX2 processor, a Windows audio device and
about 220 MB per language plus voices.

1. Follow the [voice installation guide](packaging/tts/languages/README.md)
   to put a model, tokenizer and at least one voice in `tts\languages`.
2. Open **Settings → Read aloud**, select **Rescan**, then try a test sentence.
   The pronunciation dictionary previews all four languages even before you install voices.
3. Press `Ctrl+R` in a book or right-click a selection to hear just that passage.
   Choose a voice per book and set a sleep timer for a few minutes or the end of the chapter.

The view follows the spoken sentence and holds its place when paused. Press
`Ctrl+S` to stop and scroll freely. Search and bookmark jumps still work during
playback. Other programs on the same PC can reach the local speech service
at `127.0.0.1` while it runs.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Shift+F10` | Open the context menu for a book or the reading area |
| `Ctrl+F` · `F3` · `Shift+F3` | Search · next match · previous match |
| `Ctrl+B` · `Ctrl+G` | Add a bookmark · jump to a chapter or percentage |
| `Alt+Left` · `Alt+Right` | Previous chapter · next chapter |
| `Ctrl+R` · `Ctrl+P` · `Ctrl+S` | Read aloud · pause or resume · stop |
| `F11` | Toggle full screen |

Change bindings in **Settings → Keyboard shortcuts**. In the chapter editor,
`Ctrl+S` saves the text.

## Backups and updates

With `portable.flag` beside `e-reader.exe`, your profile lives in `data\`.
Without it, the reader uses `%APPDATA%\e-reader`. Only one window can use a
given profile on the same PC. Import additional books through that window.

**Before updating**, choose **Back up library** on the shelf. Keep the backup
outside the program folder and close the reader. Extract the new ZIP to a
separate folder. In portable mode, copy `data\` into it. If you use AppData,
remove the new `portable.flag` before launching. Copy `tts\languages` separately
and keep the new `tts\config` files.

**Restore backup replaces the entire profile.** The library and backup contain
your books and are unencrypted. See [updates and recovery](packaging/README-portable.md#updates-and-recovery)
for older versions and rollback instructions.

## Build from source

On Windows x64, install Rust 1.95 or later with the MSVC toolchain, Visual
Studio Build Tools for C++ and the Windows SDK. From the repository root, run:

```powershell
cargo test --locked
cargo build --locked --release
powershell -NoProfile -ExecutionPolicy Bypass -File packaging\package.ps1 -SkipBuild
```

The packaging script checks the files in `dist\` and prints the ZIP's SHA-256 checksum.

[System requirements](docs/SYSTEM-REQUIREMENTS.md) ·
[Test report](docs/TEST-REPORT-1.0.0.md) ·
[Performance](docs/MEASUREMENTS.md) ·
[Windows build](https://github.com/truekry/e-reader/actions/workflows/windows.yml) ·
[MIT license](LICENSE) · [Third-party notices](docs/LICENSES.md)
