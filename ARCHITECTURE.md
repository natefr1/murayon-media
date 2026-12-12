# Architecture

```text
murayon-media/
├── apps/desktop/     The Windows app: UI wiring, queue, platform integration (crate `murayon-media`)
├── core/             Pure logic, no processes or UI (crate `mm-core`)
├── engines/          Every external program and file-format library (crate `mm-engines`)
├── store/            SQLite persistence (crate `mm-store`)
├── ui/               Slint interface: themes/, components/, screens/, app.slint
├── presets/          Built-in presets (versioned JSON, embedded and independently updatable)
├── assets/brand/     Logo, icons, installer art
├── installer/        Inno Setup script
├── scripts/          Engine fetching, notices generation
└── docs/
```

## Layers

**`mm-core`** turns what the user asked for into exact work, with no side effects, so it can be unit-tested exhaustively.

- `fmt`: container and codec tables (which codecs each container can hold, default encoders).
- `probe`: typed FFprobe output.
- `spec`: `Conv`, `ImgOpts` and friends: plain, serializable descriptions of a conversion. Presets and queued jobs store these.
- `plan`: `Conv + Probe → Plan` (FFmpeg argument arrays, one per pass). This is where remux detection, hardware encoder choice, rate control, filters, stream mapping, subtitles, metadata and two-pass encoding are decided. A stream is copied only when nothing about it has to change and the target container can hold it; in Copy-only mode the planner refuses and explains why instead of silently re-encoding.
- `ops`: editor and utility operations (merge, split, frames, contact sheets, waveforms, subtitles, chapters, slideshows).
- `size`, `est`: target-size bitrate math, quality grading and output estimates (marked approximate unless the bitrate is fixed).
- `name`: output naming templates, Windows-safe names and collision-free paths.
- `job`, `preset`: queue and preset data models.

**`mm-engines`** runs things.

- `proc`: every process is started from an argument list (never a shell string), without a console window, and encoders at below-normal priority. Pause uses thread suspension (Windows) or SIGSTOP.
- `ff`: FFprobe inspection; FFmpeg runner reading `-progress` output for percent, speed, FPS and ETA, with cancel and pause; output validation.
- `hw`: hardware encoder detection by test encode.
- `ytdlp`: URL validation, analysis, downloads with progress, self-update with backup and rollback. User config files are ignored (`--ignore-config`) so nothing like `--exec` can be injected.
- `doc`: PDF work with lopdf (merge, split, extract, compress, images → PDF, text/Markdown typesetting) and PDFium (rendering, text); LibreOffice as an optional external engine.
- `img`: SVG rasterization (resvg), EXIF carry-over, DPI, lossless metadata stripping.
- `run`: executes one job end to end: free-space check, pre-steps, engine, hardware-to-CPU fallback, post-steps, validation, then an atomic rename from a hidden temp file. Outputs are never written in place, so a failed or canceled job leaves nothing half-written, and existing files are never overwritten.
- `upd`: update checks and installs for the app, FFmpeg and presets, all verified against published SHA-256 sums.

**`mm-store`**: SQLite with versioned migrations: settings, the persistent queue and history, user presets, favorites, and per-encoder speed history used to improve time estimates.

**`apps/desktop`**: the UI layer.

- `q`: the job queue. A scheduler thread starts waiting jobs within the conversion and download concurrency limits, highest priority first; each job runs on its own thread. Every state change is saved, so unfinished jobs resume after a restart.
- `st`: UI-thread state; background threads report back with `slint::invoke_from_event_loop`.
- `files`: per-tool file lists, probing and thumbnails on a small worker pool.
- `conv`: reads screen forms into specs, builds estimates and jobs.
- `screens`, `tools`, `manage`, `prefs`: one module per group of screens.
- `win`: taskbar progress, notifications, tray, drag-out, Explorer integration, title bar theme and Mica. All of it compiles to no-ops elsewhere.

## Decisions

- **Rust and Slint.** The spec ruled out Electron, WebViews and local servers. Slint compiles the UI to native Rust, renders with OpenGL (FemtoVG) or software, supports accessibility and high DPI, and its royalty-free license fits a commercial desktop app. Qt was the alternative, but its Rust bindings are immature and LGPL deployment adds friction.
- **Language scope.** At Nathan's direction the app is written entirely in Rust; there is no SVL layer.
- **Custom controls.** Slint's standard widgets can't take the MURAYON palette, so buttons, fields, dropdowns, toggles, sliders and segmented controls are implemented in `ui/components/controls.slint`. Controls keep animated and opacity bindings off their root element so the compiler generates each control once instead of inlining it at every use.
- **Engines as processes.** FFmpeg and yt-dlp run as separate programs, which keeps licensing clean (the GPL FFmpeg build isn't linked), lets them be updated independently, and isolates crashes on malformed media.
- **Validate, then report.** A job only becomes Done after FFprobe confirms the expected streams and duration (or the image or document opens). Downloads must produce a file that exists and probes.
- **Estimates are honest.** Copy and fixed-bitrate sizes are shown as exact; CRF sizes are labelled approximate and improve as local speed history accumulates.

## Platform

MK1 targets Windows. Platform code is isolated in `apps/desktop/src/win.rs` and `engines/src/proc.rs`, and engine lookup handles `.exe` suffixes, so macOS and Linux builds compile today. Linux is used for CI and development.

## Adding an engine or format

- New container or codec: add a row to `core/src/fmt.rs`; the planner, UI lists and end-to-end tests pick it up.
- New operation: add a function in `core/src/ops.rs` returning an `Op`, then a button that queues it with `conv::op_job`.
- New engine: add a module in `engines/` and, if it needs its own job type, a `Task` variant handled in `engines/src/run.rs`.
