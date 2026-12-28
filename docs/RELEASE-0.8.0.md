# e-reader 0.8.0 for Windows x64

## Read aloud

- **Continuous playback:** The reader moves to the next chapter with readable
  text and stops at the end of the book. Changing chapters manually stops playback.
- **Starting point:** Right-click a passage and choose **Read aloud from here**
  to start with the sentence under the pointer. **Read aloud selection** stops
  at the end of the selected text, even at a chapter boundary.
- **Sentence controls:** Use **Previous sentence** or **Next sentence** during
  playback or a pause. Next moves across chapters during continuous playback
  and stops at the last sentence of a selection.
- **Speech rate:** In **Settings → Read aloud**, choose 0.5× to 2.0× in steps
  of 0.05 (default 1.0×). The saved rate takes effect on the next start. WSOLA
  time stretching aims to preserve pitch; some voices may produce artifacts.
- **Sleep timer:** Choose 5, 10, 15, 30 or 60 minutes. The header shows `MM:SS`.
  Cancel in the same menu. When time runs out the reader pauses and displays
  a message. Choose **Resume** to continue. The timer survives automatic chapter
  transitions and ends on stop or a manual chapter change.
- **Controls:** Wide windows show labels for Stop, Pause, Resume and Sleep timer.
  Narrow windows use icons with tooltips and accessible names. Sentence buttons
  stay compact. All new controls support English, German, French and Spanish.

## Voices and listening positions

Choosing a voice with a book open saves it for that book. Other books and the
global setting keep their voices. For a book without a saved voice, e-reader
uses the EPUB language (`de` or `en`) to suggest an installed voice. It keeps
a matching choice, falls back to the global setting if necessary and saves
only an explicit selection. A missing saved voice is reported.

The reader remembers the last sentence heard in each book. In this version,
scrolling manually or jumping via search or bookmarks within the chapter takes
priority over automatic tracking. Listening progress continues separately.
Stopping leaves you where you navigated. Without a jump, the spoken sentence
remains the reading position across repeated saves. After restart, start speech
to resume that sentence if the position still matches its chapter and sentence.
Otherwise playback begins at the visible text.

Pocket TTS and manual voice installation are unchanged. See the
[Windows voice evaluation](https://github.com/truekry/e-reader/blob/main/docs/WINDOWS-VOICES.md)
for the decision to keep Pocket TTS as the only engine.

## Upgrading from 0.5.0–0.7.0

1. Close all instances. Back up the program folder, `data`, `portable.flag` and
   any `tts/languages` files separately. Without the flag, the profile is in
   `%APPDATA%\e-reader`. The database and settings are unencrypted.
2. Extract the ZIP to a new writable folder and copy the profile to `data` next
   to the EXE. Keep `portable.flag` and copy voice files separately.
3. Check original exports, edits, positions, settings, bookmarks, pronunciation
   rules and voice selection. `state.json` still uses schema 1. It keeps your
   voice choice, defaults the speech rate to 1.0× and stores book voices and
   listening positions. Pronunciation rules remain in `pronunciation.json`.

To roll back, close 0.8.0, keep its changes separately and start the old EXE
with its original profile. Older builds can drop speech rate, book voices and
listening positions when saving. Version 0.5.0 can also drop bookmarks.
