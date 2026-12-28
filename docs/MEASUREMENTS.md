# Performance and package measurements

See the [1.0.0 test report](TEST-REPORT-1.0.0.md#build-and-published-package)
for the published ZIP and the [1.0 release candidate measurements](TEST-REPORT-1.0.0-rc.1.md#performance)
for million-word search, page turns and Pocket TTS memory usage.

## Historical baseline: e-reader 0.1.0

December 25, 2026, Windows x64. Package sizes refer to the final build after
the theme fix, removal of chapter-end buttons, arrow-key scrolling and start
screen icon. The 08:40 build and final startup measurements are separate.

| Component | Test system |
| --- | --- |
| OS | Windows 10 Home 22H2, 10.0.19045.7943, x64 |
| CPU | Intel Core i7-8700K, 6 cores / 12 threads, 3.70 GHz |
| Memory | 32 GB (34,293,264,384 bytes) |
| Graphics | NVIDIA GeForce RTX 2070 SUPER, driver 32.0.16.1714, OpenGL via `glow` |
| Display | 2560 × 1440 at 100% (96 DPI) |
| Tools | Rust 1.99.1 (`x86_64-pc-windows-msvc`), Windows PowerShell 5.1, Python 3.13.5 |
| Release profile | `opt-level = "s"`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = true` |

### Package sizes

| Item | Bytes | Size |
|---|---:|---:|
| `dist/e-reader-0.1.0-windows-x64.zip` | 7,661,997 | 7.31 MiB |
| Extracted, 20 files | 15,948,267 | 15.21 MiB |
| `e-reader.exe` | 11,014,144 | 10.50 MiB |
| Eight TTF fonts and `OFL.txt` | 4,844,273 | 4.62 MiB |
| Four JSON catalogs | 15,914 | 15.5 KiB |
| `assets/icon/e-reader.ico` | 27,227 | 26.6 KiB |
| Manual, licenses and two documents | 46,469 | 45.4 KiB |
| `portable.flag` | 240 | 240 B |

`packaging/package.ps1` produced SHA-256
`ead47e59eeb1e5c6eac7ab4a60b724630ab482edd46f314e773b49ac67463330`.
Python `zipfile` confirmed 20 entries under `e-reader-0.1.0-windows-x64/`,
valid CRCs, forward slashes and fixed timestamps (2020-01-01).
`cargo metadata --locked --filter-platform x86_64-pc-windows-msvc` listed 189
transitive third-party crates in `LICENSES.md`. Most came from egui, eframe,
winit and windows-sys. Direct dependencies also included image (PNG/JPEG),
quick-xml, rfd, serde, serde_json, sha2, zip and winresource for the build.

### Startup: first package at 08:40

`packaging/check-startup.ps1` used `System.Diagnostics.Process.Start` with
`USERPROFILE`, `APPDATA` and `LOCALAPPDATA` redirected to simulate a fresh
profile. The working directory was the extracted package under `Test Ordner Übung`.
The first measurement ended when `Start` returned. The second checked
`MainWindowHandle` every 25 ms. Both include PowerShell/.NET overhead.

| Case | Process created | Window handle |
| --- | --- | --- |
| No book, 2 runs | 253–255 ms | 286–307 ms |
| `epub2_nested.epub`, 3 runs per profile mode | 251–270 ms (first after build: 314 ms) | 282–308 ms (first: 358 ms) |
| `epub3_two_ids.epub`, 2 runs | 257–263 ms | 290–308 ms |
| Fresh extraction with `epub2_nested.epub`, 4 runs including one cold cache | 251–367 ms | 299–412 ms |

### Memory: first package

After four seconds, `Process.Refresh()` collected `WorkingSet64`,
`PeakWorkingSet64` and `PrivateMemorySize64`. A saved chapter position
confirmed loading. There were 15 threads and 381–392 handles.

| Case | Working set | Private commit | Runs |
| --- | --- | --- | ---: |
| No book | 134.7–134.8 MB (128.5–128.6 MiB) | 126.4–127.1 MB (120.5–121.3 MiB) | 2 |
| `epub2_nested.epub`, one of three chapters loaded | 141.45–141.65 MB (134.9–135.1 MiB) | 135.9–137.6 MB (129.6–131.3 MiB) | 6 |
| `epub3_two_ids.epub`, one chapter with two images | 141.91–141.94 MB (135.3–135.4 MiB) | 138.4–139.2 MB (132.0–132.7 MiB) | 2 |
| Fresh extraction with `epub2_nested.epub` | 141.5–146.5 MB (134.9–139.7 MiB) | 135.9–142.3 MB (129.6–135.7 MiB) | 4 |

The roughly 128 MiB baseline includes eframe/winit, the OpenGL driver context
and embedded fonts. Opening these small fixtures added about 6–7 MiB. The two
images (64 × 40 and 8 × 8) made less than 0.5 MiB difference.

### Offline sample

After five seconds with `epub3_two_ids.epub`, which references an external
image and link at `https://example.org/`, `Get-NetTCPConnection -OwningProcess`
and `Get-NetUDPEndpoint -OwningProcess` returned zero connections and endpoints.
Loaded libraries were Windows modules including `opengl32`, `glu32`, `gdi32`,
`dwmapi`, `d3d11`, `dxgi`, `winmm`, `vcruntime140`, `msvcp_win` and `ucrtbase`.
No Rust toolchain DLLs appeared. This sample used neither packet capture nor
firewall isolation. See the [original test report](TEST-REPORT-0.1.0.md).

### Final package

The same startup script ran on the final `dist/e-reader-0.1.0-windows-x64`
package with `the-stars-revolt.epub`, a copied folder and redirected profile.

| Mode | Process | Window | Working set at 4 s | Private | Exit |
|---|---:|---:|---:|---:|---:|
| AppData | 269 ms | 314 ms | 145,551,360 B (138.8 MiB) | 145,879,040 B (139.1 MiB) | 0 |
| Portable | 251 ms | 290 ms | 145,461,248 B (138.7 MiB) | 145,268,736 B (138.5 MiB) | 0 |

Both runs had 15 threads and 381 handles. The 535-byte schema 1 `state.json`
saved `CoverPage.html`, block 0, character 0 under `%APPDATA%\e-reader` or
the portable `data` folder. The 259,674-byte book had seven spine items
(nonlinear cover, title, contents and four chapters) and a JPEG cover. Only
the cover loaded on startup.

A separate warm-cache measurement used three runs per case and empty temporary
`APPDATA` and `USERPROFILE` folders. Method and filesystem cache affected the
observed timings and working sets.

| Case | Window handle | Working set | Private |
|---|---:|---:|---:|
| No book | 25–29 ms (first: 393 ms) | 120.2–120.3 MB | 120.6–121.6 MB |
| With the same book | 19–31 ms | 131.0–131.1 MB | 138.4–139.5 MB |

### Measurement limits

One machine, OS version, resolution and scale. No Windows 11, ARM64, VM,
remote desktop, physical high-DPI or newly created Windows account tests.
This baseline excludes large or image-heavy books, long-term memory growth
and comparisons with other readers. Startup ends at process or window creation.
First frame and interactivity were unmeasured. Memory figures are snapshots.
