# e-reader 0.6.0 for Windows x64

## Search, bookmarks and full screen

- Press `Ctrl+F` or right-click and choose **Search** to search the reading copy.
  Limit results to the current chapter, match whole words or match case.
  `F3` and `Shift+F3` cross chapter boundaries. The arrow keys stay in the
  input field. Expand the result count to see the list.
- Press `Ctrl+B` or right-click and choose **Bookmark** to mark the first visible
  passage. Give it a name if you like. Under **Contents → Bookmarks**, double-click
  to jump or right-click to jump, rename or delete with confirmation. Each book
  has its own bookmarks.
- Press `F11` or use the full-screen button to switch between full screen and
  the previous view. Move the pointer to the top edge for the toolbars. `Esc`
  closes any open menu or dialog first.

This build includes the five layout fixes from the release candidate: a shared
sidebar header, a floating dialog that avoids search matches, two-column shortcut
and dictionary layouts on wide screens, and equally sized voice and preview
panels that stack in narrow windows. Dictionary entries have a delete icon and
tooltip beside the checkbox.

## Upgrading from 0.5.0 or a preview

1. Close all instances. Back up the program folder, `data`, `portable.flag`
   and any `tts/languages` files. Without the flag, back up `%APPDATA%\e-reader`.
2. Extract the ZIP to a new writable folder. Put a **copy** of the profile in
   `data` next to the new EXE. Keep `portable.flag` and copy voice files separately.
3. Check original exports, edited chapters, reading positions, preferences,
   bookmarks and pronunciation rules against the old installation.
4. To roll back, close this version, save changes separately and run the old EXE
   with its untouched profile. Saving in 0.5.0 can remove new bookmarks.

## Verification

Since the [candidate report](https://github.com/truekry/e-reader/blob/main/docs/TEST-REPORT-0.6.0-rc.1.md),
search and bookmark jumps have passed with `english/alba` playing and paused.
Playback remained stable after resuming for 12 and 15 seconds respectively.
App volume was zero; sound quality was not assessed.

Windows UI Automation checks after restart passed twice in all four languages.
`F11` passed from normal and maximized windows. egui simulated 100–200% scaling;
both physical displays stayed at 100%. Full keyboard and mouse checks at high
DPI, including narrow windows and full screen, remain for the 1.0 candidate.
