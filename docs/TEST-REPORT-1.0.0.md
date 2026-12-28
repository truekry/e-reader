# Test report · e-reader 1.0.0 · December 27, 2026

Windows 10 x64, build 19045, 100% scaling. Windows checks used temporary
profiles and synthetic books. See the [release candidate report](TEST-REPORT-1.0.0-rc.1.md)
for earlier upgrade and performance tests.

## Changes since the candidate

| Area | Result |
| --- | --- |
| Profile lock | Tested two installations sharing `%APPDATA%` and two launches of one portable copy. The second process showed a notice and skipped the supplied book. The first window stayed usable. Separate portable profiles ran simultaneously. |
| Lock release | Restart worked after normal exit and forced termination. `PRAGMA integrity_check` returned `ok` for all three databases. With a blocked data path the first window could read the sample and the second launch was blocked. |
| Book details | Windows UI Automation in DE/EN/FR/ES: combined editor at 1600 × 900 and 360 × 420, title and favorite saved together. Rust tests also covered focus return, discard confirmation, unchanged metadata and separate SQLite and `state.json` failures. |
| Read aloud | egui tests covered wheel, scrollbar dragging and keyboard. The view followed the next spoken sentence. Scrolling and page turns resumed after stop. Keyboard coverage included scrolling, single and double pages. |
| Languages | Four preview rows in each UI language. French and Spanish rules applied independently to the same term. Compared the new YAML files with Kyutai v4.0.1 after adjusting local paths. |
| Windows | Startup with and without `portable.flag`, full screen, window size restoration, search, bookmarks and restart passed. Restore checks covered cancellation, confirmation, the previous profile and restored data. |

## Speech checks

With `french/alba`, `spanish/alba` and `english/alba`, the reader launched
the bundled engine with the corresponding local configuration and voice file.
At app volume zero, switching from auto-scroll to read-aloud, pausing, resuming,
stopping, terminating the speech process and saving the listening position worked.

These Windows results come from release preparation. After the final focus
and error message changes, the profile lock was checked again with the EXE
below. In an interrupted repeat of the speech check, French and Spanish
playback started but automation could not find the volume overlay in unfocused
windows. The complete Windows suite was not repeated.

## Build and published package

- `cargo test --locked`: **616 passed, 0 failed, 4 ignored** by default
  (helper process, two device-dependent audio tests and a performance test).
- `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`
  and `cargo build --locked --release` passed.
- `e-reader-1.0.0-windows-x64.zip`: **18,753,734 bytes**, 28 files,
  45,352,851 bytes extracted. Windows file and product version `1.0.0`.
  CRC and every file were checked against the staging folder. The EXE matched
  the release build. All four YAML files matched the sources and embedded
  copies byte for byte. The ZIP contained no models or profiles.
- SHA-256: `d515eed613bc68774f25a3351988bf73ef9ab41641e6981975392b35f7ea3992`

## Pending manual checks

- High Windows display scaling on a physical screen.
- Focus and announcements with NVDA or Windows Narrator.
- Listening quality, sentence pauses and synchronization of audio and highlights.
