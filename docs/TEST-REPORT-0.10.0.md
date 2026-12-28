# Test report · 0.10.0 · Windows x64 · December 27, 2026

The focused Windows workflow checks (`--lib` and `--test i18n_settings`)
passed locally in Rust and headless egui.

| Area | Coverage |
| --- | --- |
| Backup and restore | Restored a real SQLite library with two test EPUBs into a fresh profile. Compared original exports, edits, metadata, language, series volumes 2 and 10, favorites, tags, genre, collection, status, progress, statistics, 0.9 reading profile, reading and listening positions, voice, bookmarks and pronunciation dictionary. |
| Shelf | Separate ordering and combined filter tests. |
| Interface | Shelf down to 360 × 420 px, statistics, menu and organization through egui/AccessKit in DE/EN/FR/ES. |
| Migration and limits | Imported 0.9 data, more than 40 collections across books, inactivity and reading statistics. Covered corrupt backups, SQLite sidecars, rollback, protected previous files, and backup messages and placeholders in all four catalogs. After incomplete rollback, Save and Drop preserved the locked profile. |

Native Windows dialogs, desktop checks and full acceptance remained for the
1.0 release candidate.
