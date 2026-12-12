# Downloads the engines bundled with MURAYON Media into dist\bin and their licenses into dist\licenses.
# Every download is checked against a SHA-256 the publisher provides (release checksum files or
# GitHub's asset digest). The script stops on any mismatch.
param(
    [string]$Out = "dist",
    [string]$PdfiumTag = "chromium/7543"
)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$headers = @{ "User-Agent" = "murayon-media-build" }
if ($env:GITHUB_TOKEN) { $headers["Authorization"] = "Bearer $env:GITHUB_TOKEN" }

$bin = Join-Path $Out "bin"
$lic = Join-Path $Out "licenses"
$tmp = Join-Path $Out "_dl"
New-Item -ItemType Directory -Force $bin, $lic, $tmp | Out-Null

function Get-Release($repo, $tag) {
    $url = if ($tag) { "https://api.github.com/repos/$repo/releases/tags/$tag" } else { "https://api.github.com/repos/$repo/releases/latest" }
    Invoke-RestMethod -Headers $headers -Uri $url
}

function Get-Verified($asset, $dest, $expected) {
    Invoke-WebRequest -Headers $headers -Uri $asset.browser_download_url -OutFile $dest
    $got = (Get-FileHash -Algorithm SHA256 $dest).Hash.ToLower()
    if (-not $expected -and $asset.digest) { $expected = ($asset.digest -replace '^sha256:', '') }
    if (-not $expected) { throw "No published checksum for $($asset.name); refusing to bundle it." }
    if ($got -ne $expected.ToLower()) { throw "Checksum mismatch for $($asset.name): expected $expected, got $got" }
    Write-Host "verified $($asset.name) $got"
}

# FFmpeg (BtbN static GPL build)
$r = Get-Release "BtbN/FFmpeg-Builds"
$zip = $r.assets | Where-Object { $_.name -match '^ffmpeg-n[0-9.]+-latest-win64-gpl-[0-9.]+\.zip$' } | Select-Object -First 1
if (-not $zip) { throw "No FFmpeg win64 GPL build found" }
$sums = $r.assets | Where-Object { $_.name -eq "checksums.sha256" } | Select-Object -First 1
$sumText = (Invoke-WebRequest -Headers $headers -Uri $sums.browser_download_url).Content
if ($sumText -is [byte[]]) { $sumText = [Text.Encoding]::UTF8.GetString($sumText) }
$line = ($sumText -split "`n") | Where-Object { $_ -match [regex]::Escape($zip.name) } | Select-Object -First 1
$want = ($line -split '\s+')[0]
$zp = Join-Path $tmp $zip.name
Get-Verified $zip $zp $want
Expand-Archive $zp -DestinationPath $tmp -Force
$root = Get-ChildItem $tmp -Directory | Where-Object { Test-Path (Join-Path $_.FullName "bin\ffmpeg.exe") } | Select-Object -First 1
Copy-Item (Join-Path $root.FullName "bin\ffmpeg.exe"), (Join-Path $root.FullName "bin\ffprobe.exe"), (Join-Path $root.FullName "bin\ffplay.exe") $bin
Copy-Item (Join-Path $root.FullName "LICENSE.txt") (Join-Path $lic "FFmpeg-GPL-3.0.txt")
Set-Content (Join-Path $lic "FFmpeg-SOURCE.txt") "FFmpeg build: $($zip.name)`nSource: https://ffmpeg.org/download.html`nBuild scripts: https://github.com/BtbN/FFmpeg-Builds (release $($r.tag_name))"

# yt-dlp
$r = Get-Release "yt-dlp/yt-dlp"
$exe = $r.assets | Where-Object { $_.name -eq "yt-dlp.exe" }
$sums = $r.assets | Where-Object { $_.name -eq "SHA2-256SUMS" }
$sumText = (Invoke-WebRequest -Headers $headers -Uri $sums.browser_download_url).Content
if ($sumText -is [byte[]]) { $sumText = [Text.Encoding]::UTF8.GetString($sumText) }
$want = ((($sumText -split "`n") | Where-Object { $_ -match '\syt-dlp\.exe$' }) -split '\s+')[0]
Get-Verified $exe (Join-Path $bin "yt-dlp.exe") $want
Invoke-WebRequest -Headers $headers -Uri "https://raw.githubusercontent.com/yt-dlp/yt-dlp/master/LICENSE" -OutFile (Join-Path $lic "yt-dlp-Unlicense.txt")

# PDFium
$r = Get-Release "bblanchon/pdfium-binaries" $PdfiumTag
$tgz = $r.assets | Where-Object { $_.name -eq "pdfium-win-x64.tgz" }
$tp = Join-Path $tmp $tgz.name
Get-Verified $tgz $tp $null
$pd = Join-Path $tmp "pdfium"
New-Item -ItemType Directory -Force $pd | Out-Null
tar -xzf $tp -C $pd
Copy-Item (Join-Path $pd "bin\pdfium.dll") $bin
Get-ChildItem $pd -Filter "LICENSE*" | ForEach-Object { Copy-Item $_.FullName (Join-Path $lic "PDFium-$($_.Name).txt") }

Remove-Item -Recurse -Force $tmp
& (Join-Path $bin "ffmpeg.exe") -hide_banner -version | Select-Object -First 1
& (Join-Path $bin "yt-dlp.exe") --version
Write-Host "Engines ready in $bin"
