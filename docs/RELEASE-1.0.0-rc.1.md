# e-reader 1.0.0-rc.1 for Windows x64

This is a **release candidate**. It includes the features of 0.10.0 and the
changes below. Install models and voices separately under `tts\languages`.
Listening checks with screen readers and speech voices, and checks at high
Windows display scaling on physical monitors, are still pending.

## Reading and listening

- Toggle **Auto-scroll** in the chapter toolbar in Scroll mode. Use the lower
  right slider or `Ctrl+Up/Down` to adjust speed (10–300 px/s). Starting
  read-aloud turns off auto-scroll and switches the control back to volume.
- Under **Settings → Typography**, turn off **Switch chapters automatically**
  to stop scrolling, page turns and playback at chapter boundaries. The chapter
  buttons and `Alt+Left/Right` remain available.
- Your place stays visible when changing modes repeatedly, resizing the
  window or changing fonts.
- **Sleep timer → Stop at chapter end** pauses before an automatic transition
  without loading the next chapter. **Resume** advances once to the next
  readable chapter and restores normal continuation. Playback still stops at
  the end of a selection or book and on a manual chapter change.
- The timer icon marks the active choice. Cancel in the same menu or replace
  it with 5, 10, 15, 30 or 60 minutes. Cancel, stop, manual chapter changes,
  jumps and errors clear the chapter timer. At 360 × 420, the compact control
  has a localized tooltip and AccessKit name. Use `Alt+Left/Right` or **Contents**
  for chapters until the window is wide enough for the arrow buttons.
- Speech skips isolated quotation marks, ellipses and selections containing
  only punctuation. Dialogue, adjacent sentence positions and pauses are preserved.

## Interface and keyboard

- Selection outlines match **Contents**. Settings has a centered **Reset**
  button and aligned rows even when shortcut labels wrap. Wide windows show
  two columns for appearance, typography and pronunciation rules.
- The shelf has a gear and separate statistics and backup buttons. Search,
  sorting and filters share a row in wide windows. Search for authors by name;
  the separate author filter and sort option have been removed.
- Press `Enter` or `Space` to open a focused book. Use `Shift+F10` or the Menu
  key on a book or the reading area to open its context menu. Visible focus,
  arrows, `Enter` and `Esc` support cards, sorting, filters, menus and dialogs.
- In search, use `Tab` and `Enter` to open the result list and individual hits.
  Under **Contents → Bookmarks**, use `Tab` or `Shift+Tab` to reach Rename and
  Delete, `Enter` to activate, then confirm or press `Esc`. Right-click also works.
- Tab to the reading area, links, footnotes and images. Press `Enter` to
  activate and `Esc` to close zoom. Text keeps focus during slow chapter changes.
- `Ctrl+A` selects chapter text and `Ctrl+C` copies it. With `Shift`, use
  Left/Right for characters (including combined characters), Up/Down for
  lines and Home/End for paragraphs. Add `Ctrl` to Left/Right for words or
  Home/End for chapter boundaries. Choose **Read aloud selection** in the menu.
- `Esc` closes the top menu first, then Settings, returning focus to the
  document. `Alt+Shift+Left/Right` navigates history.

## Backup and recovery

1. Close other instances and check space manually. Allow about twice the profile
   size for backup and space beside the data folder for extracted files and the
   old profile during restore. Store backups outside the profile, ideally on
   another drive.
2. **Back up library** creates `e-reader-backup-<PID>-<…>.zip` with only
   `library.sqlite3`, `state.json` and optional `pronunciation.json`. Copy
   your models and voices separately.
3. Close the book and editor and wait for pending operations. On the shelf,
   **Restore backup** asks for confirmation, validates the ZIP and **replaces
   the entire profile**. The previous files move to `e-reader-previous-<…>`
   beside the data folder. Unrelated files and `tts` stay in place.
4. To undo a successful restore, close the app, set aside the current managed
   files and copy their counterparts back from the previous folder. Restart and
   check the result before deleting the old folder. **If rollback was incomplete**,
   the profile is locked. Back up and inspect the data folder, the reported
   previous folder and any `e-reader-restore-<…>` folders separately first.

See the [backup limits](https://github.com/truekry/e-reader/blob/main/docs/LIMITATIONS.md)
and the manual in the ZIP.

## Upgrading from 0.5.0–0.10.0 or rolling back

Keep the old installation and profile. Version 0.10.0 offers **⋯ → Back up
library**. For 0.5.0–0.9.0, close all instances and manually back up the
program folder, `data`, `portable.flag` and `tts\languages`. Without the flag,
back up `%APPDATA%\e-reader`.

Extract the ZIP to a new writable folder. Keep `portable.flag`, place a **copy**
of your profile in `data` beside the EXE and copy voice files separately.
Profiles from 0.10.0 work directly. A restore ZIP may contain only the files
listed above. Check original exports, edits, positions, preferences, bookmarks,
pronunciation, voices and reading profiles against the old installation.

To roll back, close the candidate, save its changes separately and start the
previous EXE with its original or restored profile. Versions through 0.9.0
ignore `book_language` and can discard favorites, organization, collections,
status and statistics. Version 0.5.0 also lacks bookmarks and reading profiles.
Pronunciation rules and speech models stay separate.
