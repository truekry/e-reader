#!/usr/bin/env python3
"""Generate deterministic EPUB test fixtures for the e-reader project.

Standard library only. Every generated archive uses fixed ZIP timestamps and
fixed entry order, so reruns produce byte-identical files for the same Python
and zlib version. Run:

    python tests/fixtures/generate_fixtures.py

The script regenerates all ``*.epub`` files next to itself and then verifies
structure (mimetype first and uncompressed, valid ZIP) and that every unique
target sentence is present. Exits non-zero if any check fails.

Unique target sentences (used by tests and docs):

- epub2_nested.epub:
    EPUB2-ZIELSATZ-KAPITEL-1, EPUB2-ZIELSATZ-KAPITEL-2-NUR-SPINE,
    EPUB2-ZIELSATZ-KAPITEL-3, EPUB2-ZIELSATZ-UNTERKAPITEL
- epub3_two_ids.epub:
    EPUB3-ZIELSATZ-A, EPUB3-ZIELSATZ-B, EPUB3-ZIELSATZ-ENDE
- no_toc.epub:
    NOTOC-ZIELSATZ-1, NOTOC-ZIELSATZ-2, NOTOC-ZIELSATZ-3
- missing_chapter.epub:
    MISSING-CHAPTER-ZIELSATZ-1
- invalid_image.epub:
    INVALID-IMAGE-ZIELSATZ, INVALID-IMAGE-ZIELSATZ-ENDE
- encrypted.epub:
    DRM-ZIELSATZ-1
- epub3_nav_fallback_ncx.epub:
    FALLBACK-ZIELSATZ-1, FALLBACK-ZIELSATZ-2
"""

from __future__ import annotations

import struct
import sys
import zipfile
import zlib
from pathlib import Path

OUT_DIR = Path(__file__).resolve().parent
FIXED_DT = (1980, 1, 1, 0, 0, 0)
MIMETYPE = b"application/epub+zip"
CONTAINER_XML = """<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"""


# ---------------------------------------------------------------------------
# ZIP / EPUB helpers
# ---------------------------------------------------------------------------


def write_zip(path: Path, entries: list[tuple[str, bytes | str]]) -> None:
    """Write a deterministic EPUB ZIP. `mimetype` is always first and stored."""
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        first_name, first_data = entries[0]
        if first_name != "mimetype" or first_data != MIMETYPE:
            raise ValueError("first entry must be the uncompressed mimetype")
        for index, (name, data) in enumerate(entries):
            raw = data.encode("utf-8") if isinstance(data, str) else data
            info = zipfile.ZipInfo(name, date_time=FIXED_DT)
            info.create_system = 0
            info.external_attr = 0o644 << 16
            info.compress_type = zipfile.ZIP_STORED if index == 0 else zipfile.ZIP_DEFLATED
            zf.writestr(info, raw, compresslevel=9)


def epub_entries(body: list[tuple[str, bytes | str]]) -> list[tuple[str, bytes | str]]:
    """Prepend mimetype and META-INF/container.xml to an EPUB entry list."""
    return [
        ("mimetype", MIMETYPE),
        ("META-INF/container.xml", CONTAINER_XML),
        *body,
    ]


def xhtml(title: str, body: str) -> str:
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="de" lang="de">\n'
        f"<head><title>{title}</title></head>\n"
        f"<body>\n{body}\n</body>\n</html>\n"
    )


# ---------------------------------------------------------------------------
# Tiny images (stdlib only, deterministic)
# ---------------------------------------------------------------------------


def make_png(width: int, height: int) -> bytes:
    """RGB PNG gradient, 8-bit, filter type 0."""
    raw = bytearray()
    for y in range(height):
        raw.append(0)
        for x in range(width):
            raw += bytes((30 + x * 3 % 200, 90 + y * 4 % 150, 140 + (x + y) % 100))

    def chunk(tag: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )


# Standard JPEG Annex K Huffman tables (counts per code length, then symbols).
DC_LUMA_BITS = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0]
DC_LUMA_VALS = list(range(12))
DC_CHROMA_BITS = [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0]
DC_CHROMA_VALS = list(range(12))
AC_LUMA_BITS = [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125]
AC_LUMA_VALS = [
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06,
    0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xA1, 0x08,
    0x23, 0x42, 0xB1, 0xC1, 0x15, 0x52, 0xD1, 0xF0, 0x24, 0x33, 0x62, 0x72,
    0x82, 0x09, 0x0A, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x25, 0x26, 0x27, 0x28,
    0x29, 0x2A, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x43, 0x44, 0x45,
    0x46, 0x47, 0x48, 0x49, 0x4A, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59,
    0x5A, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6A, 0x73, 0x74, 0x75,
    0x76, 0x77, 0x78, 0x79, 0x7A, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
    0x8A, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9A, 0xA2, 0xA3,
    0xA4, 0xA5, 0xA6, 0xA7, 0xA8, 0xA9, 0xAA, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6,
    0xB7, 0xB8, 0xB9, 0xBA, 0xC2, 0xC3, 0xC4, 0xC5, 0xC6, 0xC7, 0xC8, 0xC9,
    0xCA, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA, 0xE1, 0xE2,
    0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xF1, 0xF2, 0xF3, 0xF4,
    0xF5, 0xF6, 0xF7, 0xF8, 0xF9, 0xFA,
]
AC_CHROMA_BITS = [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119]
AC_CHROMA_VALS = [
    0x01, 0x00, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41,
    0x51, 0x07, 0x61, 0x71, 0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91,
    0xA1, 0xB1, 0xC1, 0x09, 0x23, 0x33, 0x52, 0xF0, 0x15, 0x62, 0x72, 0xD1,
    0x0A, 0x16, 0x24, 0x34, 0xE1, 0x25, 0xF1, 0x17, 0x18, 0x19, 0x1A, 0x26,
    0x27, 0x28, 0x29, 0x2A, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x43, 0x44,
    0x45, 0x46, 0x47, 0x48, 0x49, 0x4A, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58,
    0x59, 0x5A, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6A, 0x73, 0x74,
    0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87,
    0x88, 0x89, 0x8A, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9A,
    0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xA8, 0xA9, 0xAA, 0xB2, 0xB3, 0xB4,
    0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xBA, 0xC2, 0xC3, 0xC4, 0xC5, 0xC6, 0xC7,
    0xC8, 0xC9, 0xCA, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA,
    0xE2, 0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xF2, 0xF3, 0xF4,
    0xF5, 0xF6, 0xF7, 0xF8, 0xF9, 0xFA,
]


def _huffman_codes(bits: list[int], values: list[int]) -> dict[int, tuple[int, int]]:
    codes: dict[int, tuple[int, int]] = {}
    code = 0
    k = 0
    for length in range(1, 17):
        for _ in range(bits[length - 1]):
            codes[values[k]] = (code, length)
            code += 1
            k += 1
    return codes


def _dht(tc_th: int, bits: list[int], values: list[int]) -> bytes:
    body = bytes([tc_th]) + bytes(bits) + bytes(values)
    return b"\xff\xc4" + struct.pack(">H", len(body) + 2) + body


def _dqt(tq: int, value: int) -> bytes:
    body = bytes([tq]) + bytes([value] * 64)
    return b"\xff\xdb" + struct.pack(">H", len(body) + 2) + body


def make_jpeg() -> bytes:
    """Minimal valid baseline JPEG (8x8, uniform mid-gray, 4:4:4)."""
    dc_l = _huffman_codes(DC_LUMA_BITS, DC_LUMA_VALS)
    ac_l = _huffman_codes(AC_LUMA_BITS, AC_LUMA_VALS)
    dc_c = _huffman_codes(DC_CHROMA_BITS, DC_CHROMA_VALS)
    ac_c = _huffman_codes(AC_CHROMA_BITS, AC_CHROMA_VALS)

    # One MCU: every component has DC difference 0 and an end-of-block symbol.
    symbols = [
        (dc_l, 0x00),
        (ac_l, 0x00),
        (dc_c, 0x00),
        (ac_c, 0x00),
        (dc_c, 0x00),
        (ac_c, 0x00),
    ]
    bits = 0
    nbits = 0
    for table, symbol in symbols:
        code, length = table[symbol]
        bits = (bits << length) | code
        nbits += length
    # Pad with 1-bits to a byte boundary (JPEG requirement).
    while nbits % 8:
        bits = (bits << 1) | 1
        nbits += 1
    scan = bits.to_bytes(nbits // 8, "big")

    out = bytearray(b"\xff\xd8")
    out += b"\xff\xe0" + struct.pack(">H", 16) + b"JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00"
    out += _dqt(0x00, 16)
    out += _dqt(0x01, 16)
    sof = bytes([8]) + struct.pack(">HH", 8, 8) + bytes([3])
    sof += bytes([1, 0x11, 0x00, 2, 0x11, 0x01, 3, 0x11, 0x01])
    out += b"\xff\xc0" + struct.pack(">H", len(sof) + 2) + sof
    out += _dht(0x00, DC_LUMA_BITS, DC_LUMA_VALS)
    out += _dht(0x10, AC_LUMA_BITS, AC_LUMA_VALS)
    out += _dht(0x01, DC_CHROMA_BITS, DC_CHROMA_VALS)
    out += _dht(0x11, AC_CHROMA_BITS, AC_CHROMA_VALS)
    sos = bytes([3]) + bytes([1, 0x00, 2, 0x11, 3, 0x11]) + bytes([0, 63, 0])
    out += b"\xff\xda" + struct.pack(">H", len(sos) + 2) + sos
    out += scan
    out += b"\xff\xd9"
    return bytes(out)


# ---------------------------------------------------------------------------
# Fixture definitions
# ---------------------------------------------------------------------------


def build_epub2_nested() -> list[tuple[str, bytes | str]]:
    opf = """<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    <dc:title>Verschachteltes Testbuch (EPUB 2)</dc:title>
    <dc:language>de</dc:language>
    <dc:identifier id="bookid">urn:uuid:epub2-nested-fixture</dc:identifier>
  </metadata>
  <manifest>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch2" href="text/ch2.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch3" href="text/ch3.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine toc="ncx">
    <itemref idref="ch1"/>
    <itemref idref="ch2"/>
    <itemref idref="ch3"/>
  </spine>
</package>
"""
    ncx = """<?xml version="1.0" encoding="UTF-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <head>
    <meta name="dtb:uid" content="urn:uuid:epub2-nested-fixture"/>
    <meta name="dtb:depth" content="2"/>
    <meta name="dtb:totalPageCount" content="0"/>
    <meta name="dtb:maxPageNumber" content="0"/>
  </head>
  <docTitle><text>Verschachteltes Testbuch (EPUB 2)</text></docTitle>
  <navMap>
    <navPoint id="np-1" playOrder="1">
      <navLabel><text>Kapitel 1 – Anfang</text></navLabel>
      <content src="text/ch1.xhtml"/>
      <navPoint id="np-2" playOrder="2">
        <navLabel><text>Unterkapitel</text></navLabel>
        <content src="text/ch1.xhtml#unterkapitel"/>
      </navPoint>
    </navPoint>
    <navPoint id="np-3" playOrder="3">
      <navLabel><text>Kapitel 3 – Schluss</text></navLabel>
      <content src="text/ch3.xhtml"/>
    </navPoint>
  </navMap>
</ncx>
"""
    ch1 = xhtml(
        "Kapitel 1",
        """  <h1 id="kapitel-1">Kapitel 1 – Anfang</h1>
  <p>Dies ist der erste Zielsatz des Testbuchs: EPUB2-ZIELSATZ-KAPITEL-1.</p>
  <p>Ein zweiter Absatz vor dem Unterkapitel erklärt, dass das Inhaltsverzeichnis das mittlere Kapitel überspringt.</p>
  <h2 id="unterkapitel">Unterkapitel</h2>
  <p>Hier steht der Zielsatz des Unterkapitels: EPUB2-ZIELSATZ-UNTERKAPITEL.</p>""",
    )
    ch2 = xhtml(
        "Kapitel 2",
        """  <h1 id="kapitel-2">Kapitel 2 – Nur im Spine</h1>
  <p>Dieses Kapitel fehlt im NCX und ist nur über die Lesereihenfolge erreichbar: EPUB2-ZIELSATZ-KAPITEL-2-NUR-SPINE.</p>""",
    )
    ch3 = xhtml(
        "Kapitel 3",
        """  <h1 id="kapitel-3">Kapitel 3 – Schluss</h1>
  <p>Der letzte Zielsatz des EPUB-2-Testbuchs: EPUB2-ZIELSATZ-KAPITEL-3.</p>""",
    )
    return epub_entries(
        [
            ("OEBPS/content.opf", opf),
            ("OEBPS/toc.ncx", ncx),
            ("OEBPS/text/ch1.xhtml", ch1),
            ("OEBPS/text/ch2.xhtml", ch2),
            ("OEBPS/text/ch3.xhtml", ch3),
        ]
    )


def build_epub3_two_ids() -> list[tuple[str, bytes | str]]:
    opf = """<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="bookid" xml:lang="de">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Zwei Anker, ein Kapitel (EPUB 3)</dc:title>
    <dc:language>de</dc:language>
    <dc:identifier id="bookid">urn:uuid:epub3-two-ids-fixture</dc:identifier>
    <meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="kapitel" href="text/kapitel.xhtml" media-type="application/xhtml+xml"/>
    <item id="bild-png" href="images/bild.png" media-type="image/png"/>
    <item id="bild-jpg" href="images/bild.jpg" media-type="image/jpeg"/>
  </manifest>
  <spine>
    <itemref idref="kapitel"/>
  </spine>
</package>
"""
    nav = """<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="de" lang="de">
<head><title>Inhalt</title></head>
<body>
  <nav epub:type="toc" id="toc">
    <h1>Inhalt</h1>
    <ol>
      <li><a href="text/kapitel.xhtml#abschnitt-a">Abschnitt A</a></li>
      <li><a href="text/kapitel.xhtml#abschnitt-b">Abschnitt B</a>
        <ol>
          <li><a href="text/kapitel.xhtml#ende">Ende</a></li>
        </ol>
      </li>
    </ol>
  </nav>
</body>
</html>
"""
    chapter = xhtml(
        "Ein Kapitel mit zwei Ankern",
        """  <h1 id="anfang">Ein Kapitel mit zwei Ankern</h1>
  <p>Vorwort mit <em>Kursivschrift</em>, <strong>fettem Text</strong> und <em><strong>fett-kursivem</strong></em> Text.</p>
  <h2 id="abschnitt-a">Abschnitt A</h2>
  <p>Der erste Zielabschnitt enthält den Satz EPUB3-ZIELSATZ-A.</p>
  <ul>
    <li>Erster Listenpunkt
      <ul>
        <li>Verschachtelter Listenpunkt</li>
      </ul>
    </li>
    <li>Zweiter Listenpunkt</li>
  </ul>
  <h2 id="abschnitt-b">Abschnitt B</h2>
  <p>Der zweite Zielabschnitt enthält den Satz EPUB3-ZIELSATZ-B.</p>
  <ol>
    <li>Erster nummerierter Punkt</li>
    <li>Zweiter nummerierter Punkt</li>
  </ol>
  <blockquote><p>Ein kurzes Zitat, das die Zitatdarstellung prüft.</p></blockquote>
  <p><img src="../images/bild.png" alt="Lokales PNG-Bild" /></p>
  <p><img src="../images/bild.jpg" alt="Lokales JPEG-Bild" /></p>
  <p><img src="https://example.org/fremd.png" alt="Externes Bild" /></p>
  <p>Ein <a href="https://example.org/">externer Link</a> darf nie automatisch abgerufen werden.</p>
  <h2 id="ende">Ende</h2>
  <p>Der letzte Zielsatz des EPUB-3-Testbuchs: EPUB3-ZIELSATZ-ENDE.</p>""",
    )
    return epub_entries(
        [
            ("OEBPS/content.opf", opf),
            ("OEBPS/nav.xhtml", nav),
            ("OEBPS/text/kapitel.xhtml", chapter),
            ("OEBPS/images/bild.png", make_png(64, 40)),
            ("OEBPS/images/bild.jpg", make_jpeg()),
        ]
    )


def build_no_toc() -> list[tuple[str, bytes | str]]:
    opf = """<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="bookid" xml:lang="de">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Buch ohne Inhaltsverzeichnis</dc:title>
    <dc:language>de</dc:language>
    <dc:identifier id="bookid">urn:uuid:no-toc-fixture</dc:identifier>
    <meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="k1" href="text/k1.xhtml" media-type="application/xhtml+xml"/>
    <item id="k2" href="text/k2.xhtml" media-type="application/xhtml+xml"/>
    <item id="k3" href="text/k3.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="k1"/>
    <itemref idref="k2"/>
    <itemref idref="k3"/>
  </spine>
</package>
"""
    chapters = [
        ("k1", "Erstes Kapitel", "NOTOC-ZIELSATZ-1", "Der erste Satz ohne Inhaltsverzeichnis."),
        ("k2", "Zweites Kapitel", "NOTOC-ZIELSATZ-2", "Der zweite Satz ohne Inhaltsverzeichnis."),
        ("k3", "Drittes Kapitel", "NOTOC-ZIELSATZ-3", "Der dritte Satz ohne Inhaltsverzeichnis."),
    ]
    entries: list[tuple[str, bytes | str]] = [("OEBPS/content.opf", opf)]
    for key, title, sentence, intro in chapters:
        body = f"""  <h1 id="{key}">{title}</h1>
  <p>{intro}</p>
  <p>Zielsatz: {sentence}.</p>"""
        entries.append((f"OEBPS/text/{key}.xhtml", xhtml(title, body)))
    return epub_entries(entries)


def build_missing_chapter() -> list[tuple[str, bytes | str]]:
    opf = """<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="bookid" xml:lang="de">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Buch mit fehlendem Kapitel</dc:title>
    <dc:language>de</dc:language>
    <dc:identifier id="bookid">urn:uuid:missing-chapter-fixture</dc:identifier>
    <meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch2" href="text/ch2.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
    <itemref idref="ch2"/>
  </spine>
</package>
"""
    ch1 = xhtml(
        "Kapitel 1",
        """  <h1 id="kapitel-1">Kapitel 1 – vorhanden</h1>
  <p>Das erste Kapitel ist vorhanden: MISSING-CHAPTER-ZIELSATZ-1.</p>""",
    )
    # OEBPS/text/ch2.xhtml is listed in the manifest and spine but absent from the ZIP.
    return epub_entries(
        [
            ("OEBPS/content.opf", opf),
            ("OEBPS/text/ch1.xhtml", ch1),
        ]
    )


def build_missing_container() -> list[tuple[str, bytes | str]]:
    opf = """<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="bookid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Ohne Container</dc:title>
    <dc:language>de</dc:language>
    <dc:identifier id="bookid">urn:uuid:missing-container-fixture</dc:identifier>
  </metadata>
  <manifest>
    <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
  </spine>
</package>
"""
    return [
        ("mimetype", MIMETYPE),
        ("OEBPS/content.opf", opf),
        ("OEBPS/text/ch1.xhtml", xhtml("Kapitel 1", "<p>Kein Container.</p>")),
    ]


def build_invalid_image() -> list[tuple[str, bytes | str]]:
    opf = """<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="bookid" xml:lang="de">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Buch mit kaputtem Bild</dc:title>
    <dc:language>de</dc:language>
    <dc:identifier id="bookid">urn:uuid:invalid-image-fixture</dc:identifier>
    <meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="kapitel" href="text/bilder.xhtml" media-type="application/xhtml+xml"/>
    <item id="img-kaputt" href="images/kaputt.png" media-type="image/png"/>
    <item id="img-fehlt" href="images/fehlt.png" media-type="image/png"/>
  </manifest>
  <spine>
    <itemref idref="kapitel"/>
  </spine>
</package>
"""
    nav = """<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="de" lang="de">
<head><title>Inhalt</title></head>
<body>
  <nav epub:type="toc" id="toc">
    <h1>Inhalt</h1>
    <ol>
      <li><a href="text/bilder.xhtml">Kapitel mit defekten Bildern</a></li>
    </ol>
  </nav>
</body>
</html>
"""
    chapter = xhtml(
        "Kapitel mit defekten Bildern",
        """  <h1 id="anfang">Kapitel mit defekten Bildern</h1>
  <p>Der Text bleibt lesbar: INVALID-IMAGE-ZIELSATZ.</p>
  <p><img src="../images/kaputt.png" alt="Kaputtes Bild" /></p>
  <p><img src="../images/fehlt.png" alt="Fehlendes Bild" /></p>
  <p>Nach den Bildern folgt noch ein Satz: INVALID-IMAGE-ZIELSATZ-ENDE.</p>""",
    )
    # images/kaputt.png declares a PNG signature but carries no valid chunks;
    # images/fehlt.png is listed in the manifest but absent from the archive.
    corrupt_png = b"\x89PNG\r\n\x1a\nkaputte-bilddaten-kein-gueltiges-png"
    return epub_entries(
        [
            ("OEBPS/content.opf", opf),
            ("OEBPS/nav.xhtml", nav),
            ("OEBPS/text/bilder.xhtml", chapter),
            ("OEBPS/images/kaputt.png", corrupt_png),
        ]
    )


def build_encrypted() -> list[tuple[str, bytes | str]]:
    opf = """<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="bookid" xml:lang="de">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Verschlüsseltes Testbuch (DRM)</dc:title>
    <dc:language>de</dc:language>
    <dc:identifier id="bookid">urn:uuid:encrypted-fixture</dc:identifier>
    <meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
  </spine>
</package>
"""
    encryption = """<?xml version="1.0" encoding="UTF-8"?>
<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container"
            xmlns:enc="http://www.w3.org/2001/04/xmlenc#">
  <enc:EncryptedData>
    <enc:EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes128-cbc"/>
    <enc:CipherData>
      <enc:CipherReference URI="OEBPS/text/ch1.xhtml"/>
    </enc:CipherData>
  </enc:EncryptedData>
</encryption>
"""
    ch1 = xhtml(
        "Kapitel 1",
        """  <h1 id="kapitel-1">Kapitel 1 – verschlüsselt</h1>
  <p>Dieser Inhalt darf nie sichtbar werden: DRM-ZIELSATZ-1.</p>""",
    )
    return [
        ("mimetype", MIMETYPE),
        ("META-INF/container.xml", CONTAINER_XML),
        ("META-INF/encryption.xml", encryption),
        ("OEBPS/content.opf", opf),
        ("OEBPS/text/ch1.xhtml", ch1),
    ]


def build_fallback_ncx() -> list[tuple[str, bytes | str]]:
    opf = """<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="bookid" xml:lang="de">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>EPUB 3 mit NCX-Fallback</dc:title>
    <dc:language>de</dc:language>
    <dc:identifier id="bookid">urn:uuid:fallback-ncx-fixture</dc:identifier>
    <meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch2" href="text/ch2.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine toc="ncx">
    <itemref idref="ch1"/>
    <itemref idref="ch2"/>
  </spine>
</package>
"""
    ncx = """<?xml version="1.0" encoding="UTF-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <head>
    <meta name="dtb:uid" content="urn:uuid:fallback-ncx-fixture"/>
    <meta name="dtb:depth" content="1"/>
  </head>
  <docTitle><text>EPUB 3 mit NCX-Fallback</text></docTitle>
  <navMap>
    <navPoint id="np-1" playOrder="1">
      <navLabel><text>Erstes Kapitel</text></navLabel>
      <content src="text/ch1.xhtml"/>
    </navPoint>
    <navPoint id="np-2" playOrder="2">
      <navLabel><text>Zweites Kapitel</text></navLabel>
      <content src="text/ch2.xhtml"/>
    </navPoint>
  </navMap>
</ncx>
"""
    ch1 = xhtml(
        "Erstes Kapitel",
        """  <h1 id="kapitel-1">Erstes Kapitel</h1>
  <p>Zielsatz über den NCX-Fallback: FALLBACK-ZIELSATZ-1.</p>""",
    )
    ch2 = xhtml(
        "Zweites Kapitel",
        """  <h1 id="kapitel-2">Zweites Kapitel</h1>
  <p>Zweiter Zielsatz über den NCX-Fallback: FALLBACK-ZIELSATZ-2.</p>""",
    )
    return epub_entries(
        [
            ("OEBPS/content.opf", opf),
            ("OEBPS/toc.ncx", ncx),
            ("OEBPS/text/ch1.xhtml", ch1),
            ("OEBPS/text/ch2.xhtml", ch2),
        ]
    )


BOMB_ENTRY_SIZE = 40 * 1024 * 1024  # 40 MiB declared, above the 32 MiB entry limit


def build_bomb() -> list[tuple[str, bytes | str]]:
    opf = """<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="bookid" xml:lang="de">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>ZIP-Bombe (Limit-Test)</dc:title>
    <dc:language>de</dc:language>
    <dc:identifier id="bookid">urn:uuid:bomb-fixture</dc:identifier>
    <meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="ch1" href="text/big.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
  </spine>
</package>
"""
    head = '<?xml version="1.0" encoding="UTF-8"?>\n<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Bomb</title></head><body><p>'
    tail = "</p></body></html>\n"
    padding_len = BOMB_ENTRY_SIZE - len(head.encode("utf-8")) - len(tail.encode("utf-8"))
    big = head + ("A" * padding_len) + tail
    assert len(big.encode("utf-8")) == BOMB_ENTRY_SIZE
    return epub_entries(
        [
            ("OEBPS/content.opf", opf),
            ("OEBPS/text/big.xhtml", big),
        ]
    )


CORRUPT_BYTES = b"PK\x03\x04\x14\x00\x00\x00\x08\x00" + b"corrupt: not a complete ZIP central directory " * 4 + b"\x00\x01\x02"

FIXTURES = {
    "epub2_nested.epub": build_epub2_nested,
    "epub3_two_ids.epub": build_epub3_two_ids,
    "no_toc.epub": build_no_toc,
    "missing_chapter.epub": build_missing_chapter,
    "missing_container.epub": build_missing_container,
    "invalid_image.epub": build_invalid_image,
    "encrypted.epub": build_encrypted,
    "epub3_nav_fallback_ncx.epub": build_fallback_ncx,
    "bomb.epub": build_bomb,
}

EXPECTED_SENTENCES = {
    "epub2_nested.epub": [
        "EPUB2-ZIELSATZ-KAPITEL-1",
        "EPUB2-ZIELSATZ-KAPITEL-2-NUR-SPINE",
        "EPUB2-ZIELSATZ-KAPITEL-3",
        "EPUB2-ZIELSATZ-UNTERKAPITEL",
    ],
    "epub3_two_ids.epub": [
        "EPUB3-ZIELSATZ-A",
        "EPUB3-ZIELSATZ-B",
        "EPUB3-ZIELSATZ-ENDE",
    ],
    "no_toc.epub": ["NOTOC-ZIELSATZ-1", "NOTOC-ZIELSATZ-2", "NOTOC-ZIELSATZ-3"],
    "missing_chapter.epub": ["MISSING-CHAPTER-ZIELSATZ-1"],
    "invalid_image.epub": ["INVALID-IMAGE-ZIELSATZ", "INVALID-IMAGE-ZIELSATZ-ENDE"],
    "encrypted.epub": ["DRM-ZIELSATZ-1"],
    "epub3_nav_fallback_ncx.epub": ["FALLBACK-ZIELSATZ-1", "FALLBACK-ZIELSATZ-2"],
}


# ---------------------------------------------------------------------------
# Verification
# ---------------------------------------------------------------------------


def verify_fixture(name: str) -> list[str]:
    problems: list[str] = []
    path = OUT_DIR / name
    if name == "corrupt.epub":
        try:
            with zipfile.ZipFile(path) as zf:
                zf.namelist()
            problems.append("corrupt.epub unexpectedly opens as a ZIP archive")
        except zipfile.BadZipFile:
            pass
        return problems

    try:
        with zipfile.ZipFile(path) as zf:
            infos = zf.infolist()
            if not infos:
                problems.append("archive has no entries")
                return problems
            first = infos[0]
            if first.filename != "mimetype":
                problems.append(f"first entry is {first.filename!r}, expected 'mimetype'")
            if first.compress_type != zipfile.ZIP_STORED:
                problems.append("mimetype entry is not stored uncompressed")
            if first.extra:
                problems.append("mimetype entry has an extra field")
            if zf.read("mimetype") != MIMETYPE:
                problems.append("mimetype content is wrong")
            bad = zf.testzip()
            if bad is not None:
                problems.append(f"CRC error in {bad}")
            if name == "missing_container.epub":
                if "META-INF/container.xml" in zf.namelist():
                    problems.append("missing_container.epub contains META-INF/container.xml")
            elif name == "bomb.epub":
                info = zf.getinfo("OEBPS/text/big.xhtml")
                if info.file_size != BOMB_ENTRY_SIZE:
                    problems.append(f"bomb entry has {info.file_size} bytes declared")
                if path.stat().st_size > 1024 * 1024:
                    problems.append("bomb.epub archive itself is unexpectedly large")
            else:
                for required in ("META-INF/container.xml", "OEBPS/content.opf"):
                    if required not in zf.namelist():
                        problems.append(f"missing {required}")
                if name == "missing_chapter.epub" and "OEBPS/text/ch2.xhtml" in zf.namelist():
                    problems.append("missing_chapter.epub must not contain OEBPS/text/ch2.xhtml")
                if name == "invalid_image.epub" and "OEBPS/images/fehlt.png" in zf.namelist():
                    problems.append("invalid_image.epub must not contain OEBPS/images/fehlt.png")
                if name == "encrypted.epub" and "META-INF/encryption.xml" not in zf.namelist():
                    problems.append("encrypted.epub lacks META-INF/encryption.xml")
                if name != "bomb.epub":
                    texts = []
                    for info in infos:
                        if info.filename.endswith((".xhtml", ".opf", ".ncx")):
                            texts.append(zf.read(info).decode("utf-8"))
                    joined = "\n".join(texts)
                    for sentence in EXPECTED_SENTENCES.get(name, []):
                        if sentence not in joined:
                            problems.append(f"target sentence missing: {sentence}")
    except (zipfile.BadZipFile, OSError) as exc:  # pragma: no cover - failure path
        problems.append(f"cannot read archive: {exc}")
    return problems


def main() -> int:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    (OUT_DIR / "corrupt.epub").write_bytes(CORRUPT_BYTES)
    for name, builder in FIXTURES.items():
        write_zip(OUT_DIR / name, builder())

    failures = 0
    for name in ["corrupt.epub", *FIXTURES.keys()]:
        path = OUT_DIR / name
        problems = verify_fixture(name)
        size = path.stat().st_size
        if problems:
            failures += len(problems)
            print(f"FAIL {name} ({size} bytes)")
            for problem in problems:
                print(f"     - {problem}")
        else:
            print(f"ok   {name} ({size} bytes)")
    if failures:
        print(f"{failures} problem(s) found")
        return 1
    print(f"All {len(FIXTURES) + 1} fixtures generated and verified in {OUT_DIR}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
