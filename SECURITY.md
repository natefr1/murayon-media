# Security and privacy

## Data

- Media is processed only on this computer. Files are never uploaded.
- No accounts, no telemetry, no analytics, no background services.
- The network is used only for downloads you start, and for update checks: automatic checks are off by default, and checking manually never installs anything without asking.
- History, settings and presets live in a local SQLite database under `%LOCALAPPDATA%\MURAYON\MURAYON Media`. History can be turned off, deleted automatically after a set period, or cleared at any time.
- Clipboard link detection is off by default; when enabled it reads the clipboard only while the app window is focused.

## Processes

- Every engine runs from an argument array. Nothing goes through a shell, so file names can't inject commands.
- Extra FFmpeg options in Advanced mode are validated: options that read or write other files (`-i`, `-y`, `-filter_script`, `-passlogfile`, `-progress`, `-dump_attachment` and others) and stray positional outputs are rejected.
- Paths inside FFmpeg filter expressions (subtitles, fonts) are escaped for the filter parser.
- yt-dlp runs with `--ignore-config` so user configuration can't add `--exec` or other options. Only `http(s)` links without embedded credentials are accepted. Downloaded files are never executed.
- Encoders run at below-normal priority. No component needs administrator rights; the installer installs per user by default.

## Files

- Originals are never modified. Outputs go to a hidden temp file and are renamed into place only after validation; an existing file is never overwritten (a number is added instead).
- Replacing an original from the Metadata screen needs explicit confirmation, keeps a backup until the swap succeeds, and restores it if anything fails.
- Output names are sanitized for Windows (reserved names, forbidden characters, length).
- Free disk space is checked before a job starts.
- Malformed media is isolated in FFmpeg/FFprobe processes and reported as an error.

## Updates

- App installers, FFmpeg builds and bundled engines are verified against the publisher's SHA-256 before use; a mismatch deletes the download.
- yt-dlp updates use yt-dlp's own verified updater; the previous version is kept for rollback, and the previous FFmpeg too.
- Nothing installs silently. App updates download, verify, then ask.

## Reporting

Report vulnerabilities privately to MURAYON rather than in a public issue.
