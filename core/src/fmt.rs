//! Container and codec tables. Codec names follow ffprobe's `codec_name`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
    Image,
}

#[derive(Clone, Copy, Debug)]
pub struct Fmt {
    /// Key shown to users and used in presets.
    pub key: &'static str,
    /// Output file extension.
    pub ext: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    /// FFmpeg muxer.
    pub mux: &'static str,
    /// Stream codecs that can be copied into this container without re-encoding.
    pub vcopy: &'static [&'static str],
    pub acopy: &'static [&'static str],
    pub scopy: &'static [&'static str],
    /// Default encoders.
    pub venc: &'static str,
    pub aenc: &'static str,
    /// Subtitle encoder used when subs must be converted, empty when the container takes none.
    pub senc: &'static str,
}

const PCM: &[&str] = &["pcm_s16le", "pcm_s24le", "pcm_s32le", "pcm_f32le", "pcm_s16be", "pcm_s24be"];

macro_rules! f {
    ($key:expr, $ext:expr, $label:expr, $kind:ident, $mux:expr, $v:expr, $a:expr, $s:expr, $ve:expr, $ae:expr, $se:expr) => {
        Fmt { key: $key, ext: $ext, label: $label, kind: Kind::$kind, mux: $mux, vcopy: $v, acopy: $a, scopy: $s, venc: $ve, aenc: $ae, senc: $se }
    };
}

pub static FMTS: &[Fmt] = &[
    // Video
    f!("mp4", "mp4", "MP4", Video, "mp4", &["h264", "hevc", "av1", "vp9", "mpeg4", "mpeg2video"], &["aac", "mp3", "opus", "flac", "ac3", "eac3", "alac"], &["mov_text"], "libx264", "aac", "mov_text"),
    f!("mov", "mov", "MOV", Video, "mov", &["h264", "hevc", "prores", "mpeg4", "mjpeg", "dnxhd", "av1"], &["aac", "alac", "mp3", "ac3", "pcm_s16le", "pcm_s24le", "pcm_s16be", "pcm_s24be"], &["mov_text"], "libx264", "aac", "mov_text"),
    f!("mkv", "mkv", "MKV", Video, "matroska", &["h264", "hevc", "av1", "vp8", "vp9", "mpeg2video", "mpeg4", "prores", "dnxhd", "ffv1", "mjpeg", "theora", "msmpeg4v3", "wmv3", "vc1"], &["aac", "mp3", "opus", "vorbis", "flac", "alac", "ac3", "eac3", "dts", "truehd", "mp2", "pcm_s16le", "pcm_s24le", "pcm_s32le", "pcm_f32le"], &["subrip", "ass", "ssa", "webvtt", "hdmv_pgs_subtitle", "dvd_subtitle", "mov_text"], "libx264", "aac", "ass"),
    f!("avi", "avi", "AVI", Video, "avi", &["mpeg4", "h264", "mjpeg", "mpeg2video", "msmpeg4v3"], &["mp3", "ac3", "pcm_s16le", "mp2"], &[], "mpeg4", "libmp3lame", ""),
    f!("webm", "webm", "WebM", Video, "webm", &["vp8", "vp9", "av1"], &["opus", "vorbis"], &["webvtt"], "libvpx-vp9", "libopus", "webvtt"),
    f!("wmv", "wmv", "WMV", Video, "asf", &["wmv2", "wmv1", "wmv3", "vc1"], &["wmav2", "wmav1"], &[], "wmv2", "wmav2", ""),
    f!("flv", "flv", "FLV", Video, "flv", &["h264", "flv1"], &["aac", "mp3"], &[], "libx264", "aac", ""),
    f!("mpeg", "mpeg", "MPEG", Video, "vob", &["mpeg2video", "mpeg1video"], &["mp2", "mp3", "ac3"], &[], "mpeg2video", "mp2", ""),
    f!("mpg", "mpg", "MPG", Video, "vob", &["mpeg2video", "mpeg1video"], &["mp2", "mp3", "ac3"], &[], "mpeg2video", "mp2", ""),
    f!("m4v", "m4v", "M4V", Video, "mp4", &["h264", "hevc", "mpeg4"], &["aac", "ac3", "alac"], &["mov_text"], "libx264", "aac", "mov_text"),
    f!("ts", "ts", "TS", Video, "mpegts", &["h264", "hevc", "mpeg2video", "av1"], &["aac", "mp3", "ac3", "eac3", "mp2", "opus"], &["dvb_subtitle"], "libx264", "aac", ""),
    f!("mts", "mts", "MTS", Video, "mpegts", &["h264", "hevc", "mpeg2video"], &["aac", "ac3", "eac3", "mp2"], &[], "libx264", "ac3", ""),
    f!("m2ts", "m2ts", "M2TS", Video, "mpegts", &["h264", "hevc", "mpeg2video"], &["aac", "ac3", "eac3", "mp2"], &[], "libx264", "ac3", ""),
    f!("3gp", "3gp", "3GP", Video, "3gp", &["h264", "h263", "mpeg4"], &["aac", "amr_nb"], &[], "libx264", "aac", ""),
    f!("mxf", "mxf", "MXF", Video, "mxf", &["mpeg2video", "dnxhd"], &["pcm_s16le", "pcm_s24le"], &[], "mpeg2video", "pcm_s16le", ""),
    f!("ogv", "ogv", "OGV", Video, "ogg", &["theora", "vp8"], &["vorbis", "opus", "flac"], &[], "libtheora", "libvorbis", ""),
    f!("gif", "gif", "GIF", Video, "gif", &["gif"], &[], &[], "gif", "", ""),
    // Audio
    f!("mp3", "mp3", "MP3", Audio, "mp3", &[], &["mp3"], &[], "", "libmp3lame", ""),
    f!("wav", "wav", "WAV", Audio, "wav", &[], PCM, &[], "", "pcm_s16le", ""),
    f!("flac", "flac", "FLAC", Audio, "flac", &[], &["flac"], &[], "", "flac", ""),
    f!("aac", "aac", "AAC", Audio, "adts", &[], &["aac"], &[], "", "aac", ""),
    f!("m4a", "m4a", "M4A", Audio, "ipod", &[], &["aac", "alac"], &[], "", "aac", ""),
    f!("ogg", "ogg", "OGG", Audio, "ogg", &[], &["vorbis", "opus", "flac"], &[], "", "libvorbis", ""),
    f!("opus", "opus", "Opus", Audio, "opus", &[], &["opus"], &[], "", "libopus", ""),
    f!("wma", "wma", "WMA", Audio, "asf", &[], &["wmav2", "wmav1"], &[], "", "wmav2", ""),
    f!("aiff", "aiff", "AIFF", Audio, "aiff", &[], &["pcm_s16be", "pcm_s24be", "pcm_s32be"], &[], "", "pcm_s16be", ""),
    f!("alac", "m4a", "ALAC", Audio, "ipod", &[], &["alac"], &[], "", "alac", ""),
    f!("ac3", "ac3", "AC3", Audio, "ac3", &[], &["ac3"], &[], "", "ac3", ""),
    f!("eac3", "eac3", "E-AC3", Audio, "eac3", &[], &["eac3"], &[], "", "eac3", ""),
    f!("amr", "amr", "AMR", Audio, "amr", &[], &["amr_nb"], &[], "", "libopencore_amrnb", ""),
    // Image
    f!("jpg", "jpg", "JPG", Image, "image2", &["mjpeg"], &[], &[], "mjpeg", "", ""),
    f!("png", "png", "PNG", Image, "image2", &["png"], &[], &[], "png", "", ""),
    f!("webp", "webp", "WebP", Image, "webp", &["webp"], &[], &[], "libwebp", "", ""),
    f!("avif", "avif", "AVIF", Image, "avif", &["av1"], &[], &[], "libaom-av1", "", ""),
    f!("bmp", "bmp", "BMP", Image, "image2", &["bmp"], &[], &[], "bmp", "", ""),
    f!("tiff", "tiff", "TIFF", Image, "image2", &["tiff"], &[], &[], "tiff", "", ""),
    f!("ico", "ico", "ICO", Image, "ico", &[], &[], &[], "png", "", ""),
    f!("igif", "gif", "GIF", Image, "gif", &["gif"], &[], &[], "gif", "", ""),
];

pub fn get(key: &str) -> Option<&'static Fmt> {
    let k = key.trim().trim_start_matches('.').to_ascii_lowercase();
    let k = match k.as_str() {
        "jpeg" => "jpg",
        "tif" => "tiff",
        "aif" => "aiff",
        "mka" => "mkv",
        o => return FMTS.iter().find(|f| f.key == o),
    };
    FMTS.iter().find(|f| f.key == k)
}

pub fn of_kind(kind: Kind) -> impl Iterator<Item = &'static Fmt> {
    FMTS.iter().filter(move |f| f.kind == kind)
}

/// Extensions accepted as input, grouped for file dialogs and folder imports.
pub const VIDEO_IN: &[&str] = &["mp4", "mov", "mkv", "avi", "webm", "wmv", "flv", "mpeg", "mpg", "m4v", "ts", "mts", "m2ts", "3gp", "mxf", "ogv", "gif", "vob", "f4v", "asf", "divx", "rm", "rmvb"];
pub const AUDIO_IN: &[&str] = &["mp3", "wav", "flac", "aac", "m4a", "ogg", "oga", "opus", "wma", "aiff", "aif", "alac", "ac3", "eac3", "amr", "mka", "m4b", "dts", "ape", "wv", "caf"];
pub const IMAGE_IN: &[&str] = &["jpg", "jpeg", "png", "webp", "heic", "heif", "avif", "bmp", "tif", "tiff", "ico", "gif", "svg", "jxl", "tga", "dds", "pnm", "ppm"];
pub const DOC_IN: &[&str] = &["pdf", "txt", "md", "markdown", "html", "htm", "docx", "doc", "odt", "rtf"];

pub fn ext_of(p: &std::path::Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

pub fn kind_of(p: &std::path::Path) -> Option<Kind> {
    let e = ext_of(p);
    if VIDEO_IN.contains(&e.as_str()) && e != "gif" {
        Some(Kind::Video)
    } else if AUDIO_IN.contains(&e.as_str()) {
        Some(Kind::Audio)
    } else if IMAGE_IN.contains(&e.as_str()) {
        Some(Kind::Image)
    } else {
        None
    }
}

/// Video encoders users can pick. (key, label, ffmpeg encoder, ffprobe codec it produces)
pub static VENC: &[(&str, &str, &str, &str)] = &[
    ("h264", "H.264", "libx264", "h264"),
    ("hevc", "H.265 / HEVC", "libx265", "hevc"),
    ("av1", "AV1", "libsvtav1", "av1"),
    ("vp9", "VP9", "libvpx-vp9", "vp9"),
    ("vp8", "VP8", "libvpx", "vp8"),
    ("mpeg2", "MPEG-2", "mpeg2video", "mpeg2video"),
    ("mpeg4", "MPEG-4 Part 2", "mpeg4", "mpeg4"),
    ("prores", "Apple ProRes", "prores_ks", "prores"),
    ("dnxhr", "DNxHR", "dnxhd", "dnxhd"),
    ("ffv1", "FFV1 (lossless)", "ffv1", "ffv1"),
    ("x264rgb", "H.264 lossless", "libx264", "h264"),
];

/// Audio encoders. (key, label, ffmpeg encoder, ffprobe codec, lossless)
pub static AENC: &[(&str, &str, &str, &str, bool)] = &[
    ("aac", "AAC", "aac", "aac", false),
    ("mp3", "MP3", "libmp3lame", "mp3", false),
    ("opus", "Opus", "libopus", "opus", false),
    ("vorbis", "Vorbis", "libvorbis", "vorbis", false),
    ("flac", "FLAC", "flac", "flac", true),
    ("alac", "ALAC", "alac", "alac", true),
    ("pcm", "PCM", "pcm_s16le", "pcm_s16le", true),
    ("ac3", "AC3", "ac3", "ac3", false),
    ("eac3", "E-AC3", "eac3", "eac3", false),
    ("wma", "WMA", "wmav2", "wmav2", false),
    ("amr", "AMR-NB", "libopencore_amrnb", "amr_nb", false),
];

pub fn venc(key: &str) -> Option<&'static (&'static str, &'static str, &'static str, &'static str)> {
    VENC.iter().find(|v| v.0 == key)
}

pub fn aenc(key: &str) -> Option<&'static (&'static str, &'static str, &'static str, &'static str, bool)> {
    AENC.iter().find(|v| v.0 == key)
}

pub fn lossless_audio(codec: &str) -> bool {
    codec.starts_with("pcm_") || matches!(codec, "flac" | "alac" | "wavpack" | "ape" | "truehd" | "tta")
}

/// Which video encoder keys a container accepts.
pub fn venc_ok(fmt: &Fmt, key: &str) -> bool {
    match venc(key) {
        Some(v) => fmt.key == "mkv" || fmt.vcopy.contains(&v.3) || (fmt.key == "mov" && key == "dnxhr"),
        None => false,
    }
}

pub fn aenc_ok(fmt: &Fmt, key: &str) -> bool {
    match aenc(key) {
        Some(a) => fmt.key == "mkv" || fmt.acopy.contains(&a.3) || (a.3.starts_with("pcm") && fmt.acopy.iter().any(|c| c.starts_with("pcm"))),
        None => false,
    }
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn lookup() {
        assert_eq!(get("JPEG").unwrap().key, "jpg");
        assert_eq!(get(".mp4").unwrap().mux, "mp4");
        assert!(get("nope").is_none());
        assert!(venc_ok(get("webm").unwrap(), "vp9"));
        assert!(!venc_ok(get("webm").unwrap(), "h264"));
        assert!(aenc_ok(get("wav").unwrap(), "pcm"));
    }
}
