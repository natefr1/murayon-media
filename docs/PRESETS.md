# Preset format (schema v1)

Presets are JSON. A file holds one preset or a pack:

```json
{ "v": 1, "presets": [ { ... }, { ... } ] }
```

| Field | Type | Meaning |
|---|---|---|
| `v` | int | Schema version. Files with a higher version than the app supports are rejected. |
| `id` | string | Stable identifier. Built-ins use short ids (`yt`, `discord`); imported presets get a fresh `u…` id. |
| `name`, `group`, `note` | string | Display text. `group` drives the Presets page tabs. |
| `kind` | `video` \| `audio` \| `image` | Which files the preset applies to. |
| `rev` | int | Content revision. Built-in updates only replace a preset when `rev` increases. |
| `conv` | object | Conversion spec for video/audio (below). |
| `img` | object | Image spec (below). |

## `conv`

| Field | Meaning |
|---|---|
| `fmt` | Output format key: `mp4 mov mkv avi webm wmv flv mpeg mpg m4v ts mts m2ts 3gp mxf ogv gif mp3 wav flac aac m4a ogg opus wma aiff alac ac3 eac3 amr` |
| `mode` | `auto` (copy when possible), `copy` (refuse to re-encode), `encode` |
| `v.enc` | `h264 hevc av1 vp9 vp8 mpeg2 mpeg4 prores dnxhr ffv1 x264rgb`, or empty for the container default |
| `v.rate` | `{"t":"auto"}`, `{"t":"crf","q":20}`, `{"t":"kbps","kbps":6000,"cbr":false}`, `{"t":"size","mb":25}` |
| `v.w`, `v.h`, `v.fit` | Target size; 0 keeps a side. `fit` never upscales and keeps aspect. |
| `v.fps`, `v.preset`, `v.profile`, `v.level`, `v.pix`, `v.bit10`, `v.two_pass`, `v.gop`, `v.scaler`, `v.color`, `v.aspect`, `v.deint`, `v.tonemap`, `v.faststart`, `v.rotate`, `v.hflip`, `v.vflip` | Encoder and picture options |
| `a.enc`, `a.kbps`, `a.rate`, `a.ch`, `a.depth` | Audio codec (`aac mp3 opus vorbis flac alac pcm ac3 eac3 wma amr`), bitrate, sample rate, channels, bit depth |
| `a.lufs`, `a.gain`, `a.fade_in`, `a.fade_out`, `a.cut_silence`, `a.all_tracks` | Processing |
| `no_video`, `no_audio` | Drop streams |
| `subs` | `{"drop":bool,"add":[paths],"burn":"path or #N"}` |
| `meta` | `{"strip":bool,"set":{"title":"…"},"art":"path","drop_art":bool,"drop_chapters":bool}` |
| `edit` | `start`, `end`, `lossless_trim`, `crop`, `speed`, `loops`, `text`, `mark`, `vfade_in`, `vfade_out`, `audio_from`, `mute` |
| `gif` | `fps`, `w`, `colors`, `dither` |
| `hw` | `auto speed quality cpu nvenc qsv amf` |
| `extra` | Extra FFmpeg arguments, validated before use |

Unknown fields are ignored and missing fields use defaults, so older presets keep working.

## `img`

`fmt` (`jpg png webp avif bmp tiff ico igif`), `quality` (1–100), `lossless`, `w`, `h`, `pct`, `rotate`, `hflip`, `vflip`, `crop`, `bg`, `keep_exif`, `dpi`.

## Updating built-ins

Built-ins ship inside the app (`presets/builtin.json`). **Presets › Update built-ins** downloads the latest `presets/builtin.json` from this repository and keeps it only if it parses and its revisions are newer. Platform rules change; editing this file is how presets are updated without an app release.
