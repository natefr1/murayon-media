#!/usr/bin/env python3
"""Regenerate THIRD_PARTY_NOTICES.md from the Cargo dependency graph plus the bundled engines."""
import json, subprocess, sys, pathlib
root = pathlib.Path(__file__).resolve().parent.parent
meta = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked"], cwd=root))
own = {"mm-core", "mm-engines", "mm-store", "murayon-media"}
pkgs = sorted({(p["name"], p["version"], p.get("license") or "see crate", p.get("repository") or "") for p in meta["packages"] if p["name"] not in own})
out = [
"# Third-party notices",
"",
"MURAYON Media is proprietary software by MURAYON. It includes or ships with the third-party software below.",
"Each component remains under its own license. Full license texts for bundled engines are in `licenses/` next to the installed app.",
"",
"## Bundled engines (separate programs)",
"",
"| Engine | License | Source |",
"|---|---|---|",
"| FFmpeg, FFprobe, FFplay (BtbN win64 GPL shared build) | GPL-3.0-or-later | https://ffmpeg.org · build scripts: https://github.com/BtbN/FFmpeg-Builds |",
"| yt-dlp | Unlicense (public domain) | https://github.com/yt-dlp/yt-dlp |",
"| PDFium (pdfium-binaries) | BSD-3-Clause and Apache-2.0 | https://pdfium.googlesource.com/pdfium · https://github.com/bblanchon/pdfium-binaries |",
"",
"FFmpeg runs as a separate executable launched with argument lists; MURAYON Media doesn't link to it. The GPL build is distributed",
"unmodified. Its complete corresponding source is available from the links above, and on request from MURAYON for three years",
"after each release. LibreOffice is never bundled; when a user installs it, it's used as an optional external engine.",
"",
"## User interface",
"",
"Built with Slint under the Slint Royalty-free Desktop, Mobile, and Web Applications License v2.0 (attribution shown in Settings › About).",
"",
"## Rust crates",
"",
"| Crate | Version | License |",
"|---|---|---|",
]
seen = set()
for n, v, l, r in pkgs:
    if (n, v) in seen: continue
    seen.add((n, v))
    out.append(f"| {n} | {v} | {l} |")
(root / "THIRD_PARTY_NOTICES.md").write_text("\n".join(out) + "\n")
print(f"{len(seen)} crates")
