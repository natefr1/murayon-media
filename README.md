<p align="center"><img src="assets/brand/icon_256.png" width="96" alt="MURAYON Media"></p>

# MURAYON Media

A native Windows app for converting, downloading, compressing, editing and inspecting media. Everything runs on your computer: no accounts, no ads, no subscriptions, no watermarks, no limits, and nothing is uploaded.

Built in Rust with a native [Slint](https://slint.dev) interface (no Electron, no WebView, no local web server). FFmpeg, FFprobe, yt-dlp and PDFium do the heavy lifting as separate, verified engines.

## What it does

| Area | Highlights |
|---|---|
| **Video** | 17 containers (MP4, MOV, MKV, AVI, WebM, WMV, FLV, MPEG, MPG, M4V, TS, MTS, M2TS, 3GP, MXF, OGV, GIF) and 11 codecs (H.264, HEVC, AV1, VP8, VP9, MPEG-2, MPEG-4, ProRes, DNxHR, FFV1, lossless H.264). Automatic lossless remux when the streams already fit the target container. CRF, bitrate, CBR, two-pass, target size, profiles, levels, pixel formats, color spaces, HDR preservation and tone mapping, deinterlacing, scaling algorithms, keyframe interval, fast start. |
| **Audio** | MP3, WAV, FLAC, AAC, M4A, OGG, Opus, WMA, AIFF, ALAC, AC3, E-AC3, AMR. Extract from video, bitrate, 8–192 kHz, bit depth, channels, EBU R128 loudness, gain, silence removal, fades, trim, merge, split, track extraction, artwork, waveform and preview. Warns when lossy audio goes to a lossless format. |
| **Downloader** | yt-dlp with a native UI: analyze a link, see title, thumbnail, duration and uploader, and pick from the qualities that actually exist. Video or audio, playlists, multi-link and list import, subtitles and captions, chapters, thumbnails, metadata, speed limits, duplicate skipping, post-download conversion. Files are validated before a download is reported as saved. Engine updates with rollback. For content you're authorized to download; no DRM or paywall circumvention. |
| **Images** | JPG, PNG, WebP, HEIC/HEIF (input), AVIF, BMP, TIFF, ICO, GIF, SVG rasterization. Resize, crop, rotate, flip, quality, lossless, transparency fill, EXIF keep/remove, DPI. Video → frames, frames → video or GIF, screenshots, contact sheets, before/after comparison. |
| **Documents** | PDF ↔ images, text and Markdown → PDF, Word/HTML → PDF (through LibreOffice when installed), text extraction, merge, split, page extraction, compression. |
| **Compression** | Goals instead of settings: maximum quality, balanced, smallest, exact target size (two-pass), email, Discord, social, web, archive, custom. Shows original size, estimate, saving, quality impact and time, and warns when a target can't look good. |
| **Media Editor** | Timeline with frame stepping, in/out points, lossless or frame-accurate trim, crop, rotate, flip, speed, loop, text overlays, watermarks, fades, audio replace/remove/extract, subtitle embed/burn/extract/convert, merge, split, frames, GIF and chapter editing. |
| **Metadata** | Every technical detail (codecs, streams, HDR, GPS, camera, chapters, tags) and tag editing with cover art. Privacy mode strips identifying metadata. Edits go to a copy unless you explicitly confirm replacing the original. |
| **Queue & batch** | Persistent, multithreaded queue that survives restarts: priorities, reordering, pause/resume, cancel, retry, concurrency limits, background priority. Batch folder import with per-file presets, and watch folders. |
| **Hardware** | NVIDIA NVENC, Intel Quick Sync and AMD AMF, each confirmed with a test encode; automatic CPU fallback if a hardware encode fails. Live CPU, GPU, memory, disk and speed figures. |
| **Presets** | 20 built-ins (YouTube, Shorts, Reels, TikTok, Discord, archive, Resolve, Premiere, Final Cut, Apple, Android, Windows, Jellyfin, Plex, podcast, voice, lossless, web images, email, GIF) in a documented, versioned JSON format that updates independently of the app. |
| **Windows** | Installer, Start menu, taskbar progress, notifications, optional tray, optional Explorer menu (Convert, Compress, Extract audio, Inspect), "Open with", drag and drop in and out, light/dark/system themes, optional Mica, keyboard shortcuts, high DPI. |

Three interface levels, **Simple**, **Creator** and **Advanced**, show only what you need; Advanced exposes the generated FFmpeg arguments and extra options (validated, and always passed as an argument list, never a shell string).

## Install

Download `MURAYON-Media-Setup-x.y.z.exe` from [Releases](../../releases) or the latest CI run's artifacts. It installs per user without administrator rights. A portable zip is published alongside it.

## Build

See [BUILD.md](BUILD.md). In short:

```powershell
./scripts/fetch-engines.ps1 -Out dist
cargo build --release -p murayon-media
```

## Documentation

- [ARCHITECTURE.md](ARCHITECTURE.md): how the code is organized and why
- [BUILD.md](BUILD.md): building, testing and packaging
- [SECURITY.md](SECURITY.md): privacy and security model
- [docs/PRESETS.md](docs/PRESETS.md): preset file format
- [docs/DEPENDENCIES.md](docs/DEPENDENCIES.md): engines and licensing
- [CHANGELOG.md](CHANGELOG.md)
- [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)

© MURAYON. Proprietary; see [LICENSE](LICENSE).
