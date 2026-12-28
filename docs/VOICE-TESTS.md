# Read-aloud tests · e-reader 0.5.0

Version 0.5.0, data schema 1, approved December 26, 2026. Testing covered
German and English without elevation or additional firewall rules.

## Windows probe

Intel Core i7-8700K, 12 logical processors, AVX2. See [engine and checksums](tts-engine.md)
and [model revision and filenames](../packaging/tts/languages/README.md).
The probe complemented source review. Models and empty test profiles were
kept outside the repository and distribution.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tests/tts-probe.ps1 -EngineDir $env:READER_TTS_ROOT
cargo test --locked --lib windows_speech_ -- --ignored --nocapture --test-threads=1
```

`READER_TTS_ROOT` points to a separate `tts` folder with the engine,
configurations and sample files. The second command plays audible sentences.

| Voice | Launch to /health | POST to PCM | CPU during POST | Peak working set | Duration |
|---|---:|---:|---:|---:|---:|
| english/alba | 622 ms | 151 ms | 37.0% | 639.5 MiB | 3.48 s |
| english/anna | 517 ms | 80 ms | 37.5% | 639.6 MiB | 3.88 s |
| german/juergen | 510 ms | 98 ms | 36.7% | 640.0 MiB | 4.92 s |

One run per voice. CPU is process time across all logical processors. PCM
timing ends at the first nonzero samples received by the HTTP client. Audible
output adds device latency.

All three responses used HTTP 200, `audio/wav`, chunked transfer, a 44-byte
header and mono 16-bit PCM at 24 kHz. Actual payloads were 167,040, 186,240
and 236,160 bytes. The `data` field contains a 2,000,000,000-byte placeholder,
so clients must read through the end of the HTTP transfer.

In a separate run, `psutil` sampled sockets 54, 63 and 46 times respectively
after process start. Only loopback (`127.0.0.1`) appeared and the empty caches
stayed empty. Brief external connections between samples cannot be excluded.
**A run with internet access blocked remained pending for this release.**

## Playback timing

The reader played two sentences per voice through WinMM with a 300 ms pause
after the first sentence began, then resumed to the final frame. The English
rule `Pegasi → pegasee` was off for `alba`, on for `anna` and outside the
language scope for `juergen`. WinMM reported the six sentence events at 100,
24, 83, 65, 114 and 53 frames after their respective starts (1.00–4.75 ms).
A separate stop during pause terminated the worker in 28.4 ms.

A repeat used `***` for Alba, an explicit line break for Anna and a paragraph
for Juergen. Offsets were 44, 109, 57, 10, 101 and 105 frames (0.42–4.54 ms).
Stop took 26.0 ms. Both device tests passed. Display and speaker latency and
pronunciation quality still need human assessment.

The three raw recordings ended with 4,801, 4,800 and 4,800 zero samples. The
reader removes up to 4,800 trailing zeros per request and inserts the chosen
silence between segments (0–5,000 ms; defaults 200/350/600 ms). Speech rate
and loading affect the audible interval. Explicit breaks such as EPUB `<br>`
trigger line pauses. Merged input lines and visual wraps do not.

## Build and interface results

- Formatting, Clippy with warnings denied and `cargo build --locked --release`
  passed. `cargo test --locked` passed 329 unit and 55 integration tests.
  The two device tests passed separately; the server helper was also ignored by default.
- Four catalogs shared 212 unique keys each. With no voices installed, tests
  checked egui's URL output on click and Tab/Enter without launching a browser.
- `packaging/package.ps1 -SkipBuild` produced `dist/e-reader-0.5.0-windows-x64.zip`,
  17,869,901 bytes, SHA-256 `6dcaf0b8c5841d5ed324073195bc56c07c3616feed11f4efe9e3a276f8da469d`.
  CRC and byte comparisons passed for all 26 entries. Only `README.md` was
  under `tts/languages/`. File and product versions were `0.5.0`. Version
  0.4.1 (`CED235EE…1B356`) and its library remained intact.
- `packaging/check-startup.ps1` passed with a test EPUB, an empty profile,
  spaces and an umlaut in the path, with and without `portable.flag`. Both
  saved a schema 1 position and exited cleanly.
- [Font selection](screenshots/voice-fonts.png): Arial rendered and persisted.
  Newly installed fonts appeared after restart. Missing selections used Serif.
- Windows checks covered [appearance](screenshots/voice-preview-settings.png),
  [shortcuts](screenshots/voice-keys.png) and [voice and dictionary controls](screenshots/voice-controls.png).
  Installation status opened and closed. A custom test sentence started
  `pocket-tts.exe`; Stop left no child process. All four tabs fit at 360 × 480.
- EPUB and TXT: `Ctrl+R` started speech and highlighted the sentence, `Ctrl+P`
  toggled pause and resume, `Ctrl+S` stopped speech and terminated the child.
  The bindings were customizable and ignored key repeat. `Ctrl+S` still saved edits.
- A new start restored tracking after manual scrolling.
  `speech_follow_scrolls_earlier_and_centers_the_highlight` checks that tracking
  starts at 60% of the window height, aims for 45% and keeps the beginning of
  exceptionally tall sentences visible.
- Both dictionary fields retained stable IDs. The pronunciation field kept
  focus when the first valid character removed a validation hint.
- The [settings slider](screenshots/voice-volume-settings.png) ran from quiet
  to loud under Rescan. The [chapter overlay](screenshots/voice-volume-chapter.png)
  appeared near the bottom right, louder at the top. Clicking 17% saved it in
  schema 1. Moving away hid the overlay. Software volume scales new PCM buffers
  from silence to unchanged output. Queued audio can delay changes by up to 0.5 s.
- In the final package, pressing `Ctrl+Down` twice and `Ctrl+Up` once changed
  playback volume from 100% to 95%. The slider and saved state matched. Each
  shortcut changes volume by 5% and can be reassigned. `Ctrl+S` ended playback.
- An earlier `english/alba` run confirmed automatic selection after installation
  and restart, [highlighting](screenshots/voice-preview-reading.png) and shutdown
  on opening Settings. Preview also worked without `portable.flag` with the
  program and `tts` folders read-only. No speech process remained after exit.

## Remaining checks at release

Compare English pronunciation with the same voice before and after a rule,
cross-check German, start mid-chapter and compare audio, highlights and volume
changes by ear. Review maximized and full-screen behavior at high scaling,
color choice and reset in all three themes, and the model link in a real
browser. Repeat with empty caches and blocked internet for strict offline
verification. The original run made no firewall changes.
