# e-reader 0.5.0 for Windows x64

Released on December 26, 2026 as `e-reader-0.5.0-windows-x64.zip`.
Extract the ZIP into a writable folder and run `e-reader.exe`.

## What's new

- **Local read-aloud:** Pocket TTS detects installed English and German voices.
  The reader highlights the current sentence and scrolls ahead to keep it near
  the center. Scrolling manually suspends tracking until you restart playback.
- **Appearance:** Choose a language, a theme (System, Light, Dark or OLED),
  a highlight color and an installed Windows font. The bundled serif font
  serves as a fallback. Find cover size under **Settings → Typography**.
- **Voice settings:** Choose a voice, check installation status with the info
  button and listen to a test sentence. The pronunciation dictionary previews
  changes immediately and keeps the input focused when hints change. Set
  sentence, line and paragraph pauses separately in milliseconds. Separators
  such as `***`, `- - -` and `...` count as sentence endings and are skipped.
- **Controls:** Use `Ctrl+R` to start, `Ctrl+P` to pause or resume and `Ctrl+S`
  to stop. `Ctrl+Up/Down` changes volume in 5% steps. Use the volume slider in
  Settings or at the bottom right of the chapter (louder at the top). You can
  reassign all shortcuts in Settings.

## Installation and updates

The ZIP includes the reader, the original Pocket TTS engine, local configurations,
licenses and instructions. For read-aloud you need AVX2 and must install the
model, tokenizer and voices yourself. See `tts/languages/README.md` in the ZIP
or the [English voice guide](https://github.com/truekry/e-reader/blob/main/packaging/tts/languages/README.md).
Reading and settings work without voice files. Nothing downloads automatically.

Keep the 0.4.1 installation and its archive. Copy the old `data` folder into
the new program folder and keep `portable.flag`. Settings and reading positions
continue to use schema 1.

## Verification

See the [speech test report](https://github.com/truekry/e-reader/blob/main/docs/VOICE-TESTS.md)
for automated results and pending listening checks. Testing at high Windows
display scaling, in full screen and with network access strictly blocked was
incomplete. No firewall rules were changed.
