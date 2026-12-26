# EPUB test fixtures

Deterministic test books for the e-reader project. Regenerate (and verify) with
only the Python standard library:

```powershell
python tests/fixtures/generate_fixtures.py
```

The script uses fixed ZIP timestamps/order and fixed compression settings, so
reruns produce byte-identical files with the same Python/zlib version. Every
book starts with an uncompressed `mimetype` entry, followed by
`META-INF/container.xml` and `OEBPS/content.opf`.

| File | Purpose | Unique target sentences |
|---|---|---|
| `epub2_nested.epub` | EPUB 2, NCX with nested `navPoint` + `#unterkapitel` fragment; spine `ch1, ch2, ch3`; NCX skips chapter 2 | `EPUB2-ZIELSATZ-KAPITEL-1`, `EPUB2-ZIELSATZ-KAPITEL-2-NUR-SPINE`, `EPUB2-ZIELSATZ-KAPITEL-3`, `EPUB2-ZIELSATZ-UNTERKAPITEL` |
| `epub3_two_ids.epub` | EPUB 3 nav with two entries (`#abschnitt-a`, `#abschnitt-b`) and nested `#ende` in the same XHTML file; em/strong/list/blockquote; local PNG `OEBPS/images/bild.png` (64×40) and JPEG `OEBPS/images/bild.jpg` (8×8); external image and link `https://example.org/` | `EPUB3-ZIELSATZ-A`, `EPUB3-ZIELSATZ-B`, `EPUB3-ZIELSATZ-ENDE` |
| `no_toc.epub` | EPUB 3 without nav or NCX, 3 spine chapters | `NOTOC-ZIELSATZ-1/2/3` |
| `corrupt.epub` | Truncated/invalid ZIP bytes | — |
| `missing_chapter.epub` | Valid EPUB; spine references `OEBPS/text/ch2.xhtml`, which is absent from the ZIP | `MISSING-CHAPTER-ZIELSATZ-1` |
| `missing_container.epub` | Valid ZIP without `META-INF/container.xml` | — |
| `invalid_image.epub` | Chapter references `OEBPS/images/kaputt.png` (invalid PNG bytes) and `OEBPS/images/fehlt.png` (missing); text stays readable | `INVALID-IMAGE-ZIELSATZ`, `INVALID-IMAGE-ZIELSATZ-ENDE` |
| `encrypted.epub` | Valid EPUB plus `META-INF/encryption.xml` (expect `UnsupportedDrm`) | `DRM-ZIELSATZ-1` |
| `epub3_nav_fallback_ncx.epub` | EPUB 3 with NCX only (`spine toc="ncx"`, no nav document) | `FALLBACK-ZIELSATZ-1`, `FALLBACK-ZIELSATZ-2` |
| `bomb.epub` | Small archive (~41 KiB) whose `OEBPS/text/big.xhtml` declares 40 MiB uncompressed (above the 32 MiB entry limit) | — |

Integration tests: `tests/fixtures.rs`, `tests/epub_index.rs`,
`tests/reader_pipeline.rs`.
