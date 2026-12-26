# Licenses (source tree)

- **Project license:** MIT, see [`../LICENSE`](../LICENSE).
- **Bundled fonts:** Noto Serif and Noto Sans (eight TTF files in
  `assets/fonts/`) under the SIL Open Font License 1.1, see
  [`../assets/fonts/OFL.txt`](../assets/fonts/OFL.txt).
- **Pocket TTS:** [Kyutai release v4.0.1](https://github.com/kyutai-labs/pocket-tts/releases/tag/v4.0.1),
  Windows CLI 3.3.0, [MIT license](../packaging/tts/LICENSE-pocket-tts.txt).
  Local configurations use relative paths. See [engine provenance](tts-engine.md).
  Model files, tokenizers and voices are excluded from the ZIP.
- **Third-party Rust crates:** the complete list of the crates linked into
  `e-reader.exe` (name, version, license expression, repository), taken from
  `cargo metadata --locked --filter-platform x86_64-pc-windows-msvc`, is
  generated at packaging time. `packaging/package.ps1` writes it into
  `LICENSES.md` inside the portable ZIP
  (`dist/e-reader-<version>-windows-x64/LICENSES.md`), together with the
  project license text and the font OFL text. The crate metadata is pinned by
  `Cargo.lock`.
