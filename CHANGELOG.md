# Changelog

## 0.1.1

- Fixed: the downloader failing with "WinError 448 … untrusted mount point" when a linked folder (such as another app's `bin` folder) is on PATH. Engines now run with a PATH that skips linked or unreadable folders.
- Quality, format and download options are always shown, so you can download without analyzing first; the closest available quality is used. Analyzing still shows the exact qualities a link offers.
- Playlist links can be downloaded as a whole playlist even when analysis isn't available.

## 0.1.0 (MK1)

First release of MURAYON Media.

- Video and audio conversion across 17 containers, 11 video codecs and 13 audio formats, with automatic lossless remux, hardware encoding (NVENC, Quick Sync, AMF) and CPU fallback
- Downloader built on yt-dlp: analysis, real quality options, playlists, subtitles, chapters, thumbnails, post-download conversion, engine updates with rollback
- Image conversion, resizing and editing; video ↔ frames; screenshots; contact sheets; before/after comparison
- Document conversion: PDF ↔ images, text and Markdown → PDF, Word/HTML → PDF via LibreOffice, merge, split, extract, compress, text extraction
- Goal-based compression with exact target sizes and quality warnings
- Media editor: trim, crop, rotate, speed, overlays, watermarks, fades, audio and subtitle tools, merge, split, chapters, GIF
- Metadata studio with tag editing, cover art and privacy mode
- Persistent queue, batch processing, watch folders, 20 built-in presets
- Windows installer, taskbar progress, notifications, tray, Explorer menu, Open With, drag and drop, themes
