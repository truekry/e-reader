# e-reader 0.6.0-alpha.3 for Windows x64

This preview introduces search, bookmarks and full screen. Tests during active
and paused speech and at different Windows display scales are still pending.

- `Ctrl+F` searches the reading copy. `F3` and `Shift+F3` move between matches.
  Arrow keys move the cursor in the search field.
- `Ctrl+B` bookmarks the first visible passage. Under **Contents → Bookmarks**,
  double-click to return there. Right-click to rename or delete with confirmation.
- `F11` toggles full screen. Move the pointer to the top edge to reveal the
  toolbars. `Esc` closes the active menu or dialog first.

You can also right-click the text to search or add bookmarks. Existing keyboard
bindings take priority. Assign unused keys in Settings.

## Upgrading from 0.5.0 and rolling back

1. Close all instances. Back up the program folder, `data`, `portable.flag`
   and any `tts/languages` files. Without the flag, back up `%APPDATA%\e-reader`.
2. Extract the ZIP to a new writable folder. Put a **copy** of the profile in
   `data` next to the new EXE. Keep `portable.flag` and copy voice files separately.
3. Check original exports, edited chapters, reading positions, preferences and
   pronunciation rules against the old installation.
4. To roll back, close the preview, save its changes separately and run the old
   EXE with its untouched profile. Saving in 0.5.0 can remove new bookmarks.
