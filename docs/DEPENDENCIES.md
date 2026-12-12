# Dependencies

| Component | Role | License | How it's shipped |
|---|---|---|---|
| FFmpeg / FFprobe / FFplay | Media processing, inspection, previews | GPL-3.0 (BtbN "gpl-shared" build) | Separate executables and their DLLs in `bin\`, run by argument list, never linked into the app |
| yt-dlp | Online media downloads | Unlicense | `bin\yt-dlp.exe`, copied to the user's engine folder on first run so it can update without admin rights |
| PDFium | PDF rendering and text | BSD-3-Clause, Apache-2.0 | `bin\pdfium.dll`, loaded at runtime |
| LibreOffice | DOCX/HTML → PDF | MPL-2.0 | Not bundled; used when the user installs it |
| Slint | UI toolkit | Royalty-free Desktop License v2.0 | Compiled in; attribution in Settings › About |
| rusqlite (SQLite) | Storage | MIT (SQLite is public domain) | Compiled in |
| lopdf, pulldown-cmark, resvg, image | Documents and images | MIT / Apache-2.0 / MPL-2.0 (resvg deps) | Compiled in |

The full crate list with licenses is generated into [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md) by `scripts/notices.py`.

## Optional engines

| Feature | Needs | Without it |
|---|---|---|
| Word, ODT, RTF, HTML → PDF | LibreOffice | That operation is disabled and the Documents screen says what to install |
| PDF → images, best text extraction | PDFium (bundled) | Text extraction falls back to lopdf; rendering is unavailable |
| Audio preview | FFplay (bundled with FFmpeg) | Preview is unavailable; everything else works |
| AMR audio | FFmpeg with libopencore-amrnb (included in the bundled build) | AMR is reported as unsupported by that FFmpeg |

## Format notes

- HEIC/HEIF are input formats (FFmpeg can read them but can't write the HEIF container).
- Camera RAW formats aren't supported in MK1.
- PDF → editable documents isn't offered: layout can't be reconstructed reliably.
- Scanned PDFs have no text layer; extracting their text needs OCR (planned for MK2).
