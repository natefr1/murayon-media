# Building MURAYON Media

## Requirements

- Windows 10 1809 or later, x64
- Rust stable (1.80+) with the MSVC toolchain: `rustup default stable-x86_64-pc-windows-msvc`
- Visual Studio Build Tools (C++ workload), needed by the bundled SQLite and Slint
- PowerShell 7 for the scripts
- [Inno Setup 6](https://jrsoftware.org/isinfo.php) for the installer

Linux builds also work for development (`apt install ffmpeg libfontconfig1-dev libxkbcommon-dev libdbus-1-dev`).

## Engines

The app looks for engines in this order: the writable engine folder (`%LOCALAPPDATA%\MURAYON\MURAYON Media\data\engines`, used by in-app updates), the `bin\` folder next to the executable, then `PATH`.

```powershell
./scripts/fetch-engines.ps1 -Out dist
```

downloads FFmpeg/FFprobe/FFplay (BtbN GPL build), yt-dlp and PDFium into `dist\bin` and their licenses into `dist\licenses`. Every file is checked against the publisher's SHA-256 and the script stops on a mismatch. For development, copy `dist\bin` next to `target\debug\murayon-media.exe` or put it on `PATH`.

## Build and run

```powershell
cargo run -p murayon-media                 # debug
cargo build --release -p murayon-media     # release, target\release\murayon-media.exe
```

Release builds use the Windows GUI subsystem (no console window) and embed the icon and version info.

## Tests

```powershell
cargo test -p mm-core -p mm-store -p mm-engines --lib                  # unit tests
cargo test -p mm-engines --test pipeline -- --nocapture --test-threads=1   # end-to-end
```

The end-to-end suite generates sample media and runs every supported container, audio format, video codec, image format and editing operation through the real planner and runner, then validates each output with FFprobe. Pairs whose encoder is missing from the local FFmpeg are listed as **skipped**, never counted as passed. It also covers corrupt files, missing files, Unicode and quote characters in names, and never overwriting existing files.

## Installer

```powershell
Copy-Item target\release\murayon-media.exe dist\
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" /DAppVersion=0.1.0 installer\murayon-media.iss
```

The installer is written to `installer\output`. CI does all of this on every push (`.github/workflows/ci.yml`) and uploads the installer, its `.sha256` and a portable zip as artifacts. Pushing a `v*` tag runs `release.yml`, which publishes them to a GitHub release, where the in-app updater finds them.

## Notices

After changing dependencies, regenerate the notices:

```sh
python3 scripts/notices.py
```
