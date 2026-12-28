# e-reader 0.7.0 for Windows x64

## Selecting, copying and editing text

- Drag across lines or paragraphs. Double-click a word or triple-click a
  paragraph to select it. Press `Esc` to clear the selection.
- Right-click inside the selection to keep it selected. **Copy** and `Ctrl+C`
  copy plain text with paragraph breaks and without display line wraps.
  **Search** and **Bookmark** remain available.
- To edit text, right-click and choose **Edit chapter**. Double-clicking in the
  book now selects a word. Double-clicking a bookmark still opens its location.
- A gear replaces the **Aa** buttons in the reading toolbar and narrow library
  view. Tooltips and accessible names are available in English, German, French
  and Spanish.
- **Settings → Read aloud → Preview** accepts up to 120 characters, including
  pasted text. An umlaut counts as one character.

## Upgrading from 0.6.0 or 0.5.0

1. Close all instances. Back up the old program folder, `data`, `portable.flag`
   and any `tts/languages` files separately. Without the flag, the profile is
   in `%APPDATA%\e-reader`. Keep the backup safe outside the new folder:
   `library.sqlite3` and `state.json` are unencrypted.
2. Extract the ZIP to a new writable folder. Put a **copy** of the profile in
   `data` next to the new EXE. Keep `portable.flag` and copy voice files separately.
3. Compare original exports, edited chapters, reading positions, settings,
   bookmarks and pronunciation rules with the old installation.

To roll back, close 0.7.0, keep its changes separately and start the old EXE
with its original profile. Saving in 0.5.0 can remove bookmarks.
