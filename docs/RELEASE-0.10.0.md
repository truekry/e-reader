# e-reader 0.10.0 for Windows x64

## Organizing your library

- On the shelf, **⋯ → More actions** gives access to **Statistics**, **Back up
  library** and **Restore backup**. Wait for imports, saves and backup operations
  to finish before using these commands. The app warns about read-only profiles.
- Right-click a book and choose **Book details → Organization**. Set a favorite,
  genre, series, volume (0 means unnumbered), language and comma-separated tags.
  Check existing collections or use **New collection → Add**. **Save organization**
  keeps progress and opening and completion dates intact. Details also show
  status, progress, language, series, volume and genre.
- Combine author, language, status, collection and favorites filters, or choose
  **Clear filters**. Search also covers series, genre, tags and collections.
  Sort by **Last read** or **Series**. Series sort alphabetically, volumes
  numerically and books without a series come last.
- Books start **Unread**, become **In progress** when opened or advanced and stay
  **Read** after reaching 99.5%. Covers show a favorite star, progress bar,
  percentage and last-read date.

## Statistics and older books

**⋯ → Statistics** shows reading time, estimated words per minute and finished
books. Time counts while the window is active and the reading area is clear.
Menus, dialogs, Settings, chapter editing and image zoom suspend counting.
Each input counts for up to 120 seconds. New input restarts counting without
adding skipped words. Paused speech only counts if you actively continue reading.

Only forward reading counts, capped at 500 words per step. Search, contents
and scrollbar jumps, backward movement and chapter changes add no words. The
reader avoids recounting from the chapter start. The rounded average speed
appears after one minute. See [limits](https://github.com/truekry/e-reader/blob/main/docs/LIMITATIONS.md).

New imports read the EPUB language. For books from 0.5.0–0.9.0, the library
fills missing languages once without reimporting. Existing values win. Missing
or unreadable metadata leaves the language blank. A last-read date counts as
a prior opening even without language metadata. Unopened books remain unread.
Organization, collections and statistics start empty. The app makes no
estimates for past progress, time, words, speed or completion. Reading and
speech work as in 0.9.0.

## Backing up and restoring

1. Close other instances. Check disk space yourself. Allow about twice the
   profile size at the backup destination for temporary files and the ZIP.
   Restoring needs room beside the data folder for extracted files and the old
   profile. Store backups outside the profile, preferably on another drive.
2. Choose **⋯ → Back up library** and select a folder. The reader saves the
   current state first, so the profile must be writable. It creates
   `e-reader-backup-<PID>-<…>.zip`.
3. The **unencrypted** ZIP contains `library.sqlite3` (a consistent snapshot
   of originals, edits, metadata and covers), `state.json` (settings, profiles,
   positions, bookmarks, voice choices, organization, collections and statistics)
   and, if present, `pronunciation.json` (custom and edited rules). Copy
   `tts\languages` separately. Unrelated files and folders are excluded.
4. Close the book and editor and wait for any opening operation. On the shelf,
   choose **⋯ → Restore backup**, select the ZIP and confirm. **This replaces
   the entire current profile.** The reader extracts to a new sibling folder
   and rejects invalid, unexpected, encrypted or oversized entries before
   activation. The ZIP and database can each be up to 2 GiB and each JSON
   file up to 16 MiB.
5. Only managed files move. After a successful restore, `e-reader-previous-<…>`
   beside the data folder holds the old profile until you remove it. If the
   backup lacks a dictionary, the previous dictionary stays there and the new
   profile starts without pronunciation rules. The reader reloads language,
   theme, library and dictionary and confirms completion.
6. If replacement fails, the reader tries to put the old files back. **If
   rollback is incomplete**, the app reports the previous folder, locks the
   profile and suspends automatic writes. Back up and inspect the data folder,
   the named `e-reader-previous-<…>` folder and any `e-reader-restore-<…>`
   folders separately before replacing anything.
7. **Undoing a successful restore:** Close the app. Set aside the current
   database and JSON files, then copy their counterparts from the previous
   folder. Leave unrelated files and speech models in place. Restart and verify
   the result before deleting the previous folder.

## Upgrading from 0.5.0–0.9.0 or rolling back

Close all instances and back up the old program folder, `data`, `portable.flag`
and `tts\languages` manually. Without the flag, back up `%APPDATA%\e-reader`.
Those versions lack a backup menu. Extract the ZIP into a new writable folder,
keep `portable.flag`, place a **copy** of the profile in `data` beside the EXE
and copy voice files separately.

Version 0.9.0 profiles work directly. A manual backup ZIP must contain only the
two required files and optional dictionary listed above. Check original exports,
edits, reading positions, preferences, bookmarks, pronunciation, voices and book
profiles against the old installation.

To roll back, close 0.10.0 and save its data separately. Start the previous EXE
with its original or restored profile. Older versions ignore `book_language`
in SQLite and can discard favorites, organization, collections, progress and
statistics from `state.json`. Version 0.5.0 also lacks bookmarks and reading
profiles. Pronunciation rules and speech models stay separate.
