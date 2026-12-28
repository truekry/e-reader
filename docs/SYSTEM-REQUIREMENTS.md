# System requirements

| Component | Requirement |
| --- | --- |
| Windows | Windows 10 version 1809 or later, or Windows 11 |
| Architecture | x64. This release has no ARM64, x86 or Linux build. |
| Graphics | An OpenGL-capable driver |
| Permissions | Standard user account with write access to the profile folder |
| Disk space | Extracted program, original books, reading copies and temporary writes |
| Optional read-aloud | x86-64-v3 CPU with AVX2, Windows audio output and about 220 MB per language plus voices |

Extract the ZIP and run `e-reader.exe`. No installer, elevation, Microsoft
Store account, separate library manager or internet connection is required.
The executable statically links the MSVC runtime. You can run it without
installing Rust, Visual Studio, .NET, WebView2 or a Visual C++ redistributable.

## Display and input

The `eframe`/`egui` interface uses OpenGL through `glow`. The window cannot
open without an OpenGL context. This can affect remote desktops, server VMs
and guests without 3D acceleration.

The recommended starting size is 1000 × 720 logical points. The minimum is
360 × 420. In narrow windows the contents panel overlays the page. A keyboard
and mouse are recommended; keyboard navigation is available. AccessKit is
enabled. Touch, pen, voice control and actual NVDA or Narrator use still need
verification.

## Offline operation

Reading works offline. The reader does not fetch external images or links from
books. The optional speech engine runs on the CPU and communicates over
`127.0.0.1`. The model catalog opens in your browser on request. See
`tts\languages\README.md` in the program folder for voice installation.
No firewall, proxy or certificate configuration is required.

## Storage

- With `portable.flag` beside the EXE, allow writes to `data\` in the program folder.
- Without it, allow writes to `%APPDATA%\e-reader\` (usually
  `%USERPROFILE%\AppData\Roaming\e-reader\`).
- A read-only profile limits library operations. Settings and positions may
  last only for the current session. Back up the library before deleting the program folder.

## Tested configuration

Windows 10 Home 22H2 x64, build 19045.7943, NVIDIA GeForce RTX 2070 SUPER,
driver 32.0.16.1714. Tests used a portable path containing spaces and a
non-ASCII character (`dist\Test Ordner Übung\e-reader.exe`) and a simulated
fresh profile with redirected `APPDATA` and `USERPROFILE`.

egui simulated 100%, 125%, 150%, 175% and 200% scale. Physical screens were
at 100% (96 DPI). Other GPUs, VMs, remote sessions, multi-monitor behavior,
high physical display scaling and a newly created Windows account remain unverified.
