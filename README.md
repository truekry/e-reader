# e-reader

**Read and edit books offline, and have them read aloud — on Windows 10 and 11.**
Your library, reading positions, and settings stay on your computer.
You can start the reader directly from an extracted folder, even from a USB drive.

[Download Windows ZIP](https://github.com/truekry/e-reader/releases) ·
[Manual (German)](packaging/README-portable.md) ·
[Install voices (German)](packaging/tts/languages/README.md) ·
[What's new in 1.0 (German)](docs/RELEASE-1.0.0.md)

![Reading window with table of contents and a custom-made sample chapter in the sepia color scheme](docs/lesefenster.png)

## Your first book in three steps

1. Under **Releases → Assets**, choose the file `e-reader-…-windows-x64.zip`
   and extract it completely into a writable folder.
2. Start `e-reader.exe`. Drag books onto the shelf or choose **Import book**.
3. Click a cover. The next time you open it, reading resumes from the last position.

You need Windows 10 version 1809 or later, or Windows 11 (x64), and an
OpenGL-capable graphics driver. Reading requires no account, no internet
connection, and no speech models. The interface is available in German, English,
French, and Spanish.

## What you can do with e-reader

| Area | Features |
| --- | --- |
| Library | Search by title, author, or tag. Sort series by volume, create collections, and filter by favorites and reading status. |
| Reading | Scroll, scroll automatically, or turn pages in single-page or two-page view. Adjust font, spacing, and colors per book. |
| Navigation | Search the whole book, add bookmarks, open links and footnotes, and return to previous locations via history. |
| Editing | Right-click a cover → **Book details**. Edit title, author, description, and organization in a full-window view and save them together. Edit chapter text directly in the book. |
| Export | Save the imported original or the current reading version as EPUB. The source file remains unchanged. |
| Read aloud | Start from your reading position or a selection, follow sentence by sentence, choose voices per book, and set a sleep timer. |

**Formats:** DRM-free EPUB 2 and 3, PDF with a text layer, DOCX, ODT, TXT,
Markdown, and HTML. e-reader reflows text to fit the selected window width.
For PDF and Office files, layout, images, and tables may differ.
Scanned pages require OCR beforehand. [All format limitations (German)](docs/EINSCHRAENKUNGEN.md)

## Setting up read aloud

The Windows package includes the local **Pocket TTS engine** and the
configurations for German, English, French, and Spanish.
For each language, you need a model, the matching tokenizer, and at least
one voice (about 220 MB plus voices). This requires a CPU with AVX2 and
a Windows audio device.

1. Open **Settings → Read aloud → ⓘ** and place the files under `tts\languages`
   as described in the [installation guide (German)](packaging/tts/languages/README.md).
2. Choose **Rescan** and try a voice. In the pronunciation dictionary,
   you can see the text preview for all four languages even without installed voices.
3. In a book, press **Ctrl+R**. The reader follows the visible text.
   To scroll or turn pages freely, press **Ctrl+S**. Pause holds the view
   at the current listening position. Targeted jumps via search and bookmarks remain available.

Speech runs locally via `127.0.0.1`. Other programs on the computer can
reach the service while playback is running.

## Key shortcuts

| Key | Action |
| --- | --- |
| `Shift+F10` | Context menu for the book card or reading text |
| `Ctrl+F` · `F3` · `Shift+F3` | Search · next match · previous match |
| `Ctrl+B` · `Ctrl+G` | Add bookmark · jump to chapter or percentage position |
| `Alt+←` · `Alt+→` | Previous or next chapter |
| `Ctrl+R` · `Ctrl+P` · `Ctrl+S` | Read aloud · pause/resume · stop |
| `F11` | Turn full screen on or off |

More shortcuts can be found under **Settings → Keyboard shortcuts**.
In the chapter editor, `Ctrl+S` saves the text.

## Data, backups, and updates

With `portable.flag` next to the EXE, your profile is stored in `data\`. Without
this file, e-reader uses `%APPDATA%\e-reader\`. One reader can be open per data
folder on the same computer. If you start a second instance, import additional
books through the window that is already open.

**Before updating**, choose **Back up library** in the shelf and keep the backup
outside the program folder. Then close the reader and extract the new ZIP into
its own folder. In portable mode, copy `data\` across. Copy your own speech
models and voices from `tts\languages` separately. Keep the bundled
`tts\config` files from the new version.

**Restore backup** replaces the entire current profile. The library and backup
contain your books and are unencrypted.
[Updating from 0.5.0 and returning to the previous version (German)](docs/RELEASE-1.0.0.md#update-und-sicherung)

## Building from source

Windows x64, Rust 1.95 or later with the MSVC toolchain, Visual Studio Build
Tools for C++, and the Windows SDK:

```powershell
cargo test --locked
cargo build --locked --release
powershell -NoProfile -ExecutionPolicy Bypass -File packaging\package.ps1 -SkipBuild
```

The portable package is then created in `dist\`. Packaging checks the included
files and displays the SHA-256 checksum.

[System requirements (German)](docs/SYSTEMVORAUSSETZUNGEN.md) ·
[Test report (German)](docs/TESTPROTOKOLL-1.0.0.md) ·
[Windows build](https://github.com/truekry/e-reader/actions/workflows/windows.yml) ·
[MIT License](LICENSE) · [Third-party notices](docs/LICENSES.md)
