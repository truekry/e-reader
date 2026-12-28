# e-reader 0.6.0-rc.1 for Windows x64

Release candidate for search, bookmarks and full screen.

## Fixes since 0.6.0-alpha.3

- The contents and bookmarks tabs now share a header with the close button.
  Long labels shorten with an ellipsis in narrow windows. Search preserves both panels.
- The floating search dialog keeps the reading area in place and moves out of
  the way of the active match.
- Wide windows show two columns of shortcuts and two dictionary entries per row.
  Each entry has a delete icon with a tooltip beside its checkbox.
- The voice and preview panels have matching dimensions and stack in narrow windows.

Testing with an installed voice during active and paused playback is pending.
The full mouse and keyboard checks in English, German, French and Spanish at
different Windows display scales, including full screen, are also pending.

## Upgrading from 0.6.0-alpha.3 or 0.5.0 and rolling back

1. Close all instances. Back up the program folder, `data`, `portable.flag`
   and any `tts/languages` files. Without the flag, back up `%APPDATA%\e-reader`.
2. Extract the ZIP to a new writable folder. Put a **copy** of the profile in
   `data` next to the new EXE. Keep `portable.flag` and copy voice files separately.
3. Check original exports, edited chapters, reading positions, preferences,
   bookmarks and pronunciation rules against the old installation.
4. To roll back, close the candidate, save its changes separately and run the
   old EXE with its untouched profile. Saving in 0.5.0 can remove new bookmarks.
