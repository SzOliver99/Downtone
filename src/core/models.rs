use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Media type to download: audio-only extraction or video+audio muxed stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    #[default]
    Audio,
    Video,
}

impl MediaKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Video => "video",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "video" => Self::Video,
            _ => Self::Audio,
        }
    }
}

/// Supported audio output formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AudioFormat {
    #[default]
    Mp3,
    M4a,
    Flac,
    Opus,
    Wav,
}

impl AudioFormat {
    pub const ALL: &'static [AudioFormat] = &[
        AudioFormat::Mp3,
        AudioFormat::M4a,
        AudioFormat::Flac,
        AudioFormat::Opus,
        AudioFormat::Wav,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::M4a => "m4a",
            Self::Flac => "flac",
            Self::Opus => "opus",
            Self::Wav => "wav",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Mp3 => "MP3",
            Self::M4a => "M4A",
            Self::Flac => "FLAC",
            Self::Opus => "OPUS",
            Self::Wav => "WAV",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "m4a" => Self::M4a,
            "flac" => Self::Flac,
            "opus" => Self::Opus,
            "wav" => Self::Wav,
            _ => Self::Mp3,
        }
    }

    /// Formats that cleanly support `--embed-thumbnail` via ffmpeg/mutagen in yt-dlp.
    pub fn supports_embedded_thumbnail(&self) -> bool {
        matches!(self, Self::Mp3 | Self::M4a | Self::Flac | Self::Opus)
    }
}

/// Supported video container formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum VideoFormat {
    #[default]
    Mp4,
    Mkv,
    Webm,
}

impl VideoFormat {
    pub const ALL: &'static [VideoFormat] =
        &[VideoFormat::Mp4, VideoFormat::Mkv, VideoFormat::Webm];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mkv => "mkv",
            Self::Webm => "webm",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::Mkv => "MKV",
            Self::Webm => "WEBM",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "mkv" => Self::Mkv,
            "webm" => Self::Webm,
            _ => Self::Mp4,
        }
    }

    pub fn supports_embedded_thumbnail(&self) -> bool {
        matches!(self, Self::Mp4 | Self::Mkv)
    }
}

/// Audio encoding quality / bitrate target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AudioQuality {
    #[default]
    Best,
    Kbps320,
    Kbps192,
    Kbps128,
}

impl AudioQuality {
    pub const ALL: &'static [AudioQuality] = &[
        AudioQuality::Best,
        AudioQuality::Kbps320,
        AudioQuality::Kbps192,
        AudioQuality::Kbps128,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Best => "best",
            Self::Kbps320 => "320k",
            Self::Kbps192 => "192k",
            Self::Kbps128 => "128k",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Best => "Best",
            Self::Kbps320 => "320 kbps",
            Self::Kbps192 => "192 kbps",
            Self::Kbps128 => "128 kbps",
        }
    }

    pub fn yt_dlp_arg(&self) -> &'static str {
        match self {
            Self::Best => "0",
            Self::Kbps320 => "320K",
            Self::Kbps192 => "192K",
            Self::Kbps128 => "128K",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "320k" | "320" => Self::Kbps320,
            "192k" | "192" => Self::Kbps192,
            "128k" | "128" => Self::Kbps128,
            _ => Self::Best,
        }
    }
}

/// Target maximum vertical resolution for video downloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum VideoQuality {
    Best,
    P2160,
    P1440,
    #[default]
    P1080,
    P720,
    P480,
}

impl VideoQuality {
    pub const ALL: &'static [VideoQuality] = &[
        VideoQuality::Best,
        VideoQuality::P2160,
        VideoQuality::P1440,
        VideoQuality::P1080,
        VideoQuality::P720,
        VideoQuality::P480,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Best => "best",
            Self::P2160 => "2160p",
            Self::P1440 => "1440p",
            Self::P1080 => "1080p",
            Self::P720 => "720p",
            Self::P480 => "480p",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Best => "Best (4K+)",
            Self::P2160 => "2160p 4K",
            Self::P1440 => "1440p QHD",
            Self::P1080 => "1080p FHD",
            Self::P720 => "720p HD",
            Self::P480 => "480p SD",
        }
    }

    pub fn max_height(&self) -> Option<u32> {
        match self {
            Self::Best => None,
            Self::P2160 => Some(2160),
            Self::P1440 => Some(1440),
            Self::P1080 => Some(1080),
            Self::P720 => Some(720),
            Self::P480 => Some(480),
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "2160p" | "4k" => Self::P2160,
            "1440p" => Self::P1440,
            "1080p" => Self::P1080,
            "720p" => Self::P720,
            "480p" => Self::P480,
            _ => Self::Best,
        }
    }
}

/// Unified format tag across Audio and Video downloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DownloadFormat {
    Audio(AudioFormat),
    Video(VideoFormat),
}

impl DownloadFormat {
    #[allow(dead_code)]
    pub fn media_kind(&self) -> MediaKind {
        match self {
            Self::Audio(_) => MediaKind::Audio,
            Self::Video(_) => MediaKind::Video,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Audio(f) => f.as_str(),
            Self::Video(f) => f.as_str(),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Audio(f) => f.label(),
            Self::Video(f) => f.label(),
        }
    }

    pub fn from_db(kind: MediaKind, value: &str) -> Self {
        match kind {
            MediaKind::Audio => Self::Audio(AudioFormat::from_db(value)),
            MediaKind::Video => Self::Video(VideoFormat::from_db(value)),
        }
    }
}

/// Unified quality tag across Audio and Video downloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DownloadQuality {
    Audio(AudioQuality),
    Video(VideoQuality),
}

impl DownloadQuality {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Audio(q) => q.as_str(),
            Self::Video(q) => q.as_str(),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Audio(q) => q.label(),
            Self::Video(q) => q.label(),
        }
    }

    pub fn from_db(kind: MediaKind, value: &str) -> Self {
        match kind {
            MediaKind::Audio => Self::Audio(AudioQuality::from_db(value)),
            MediaKind::Video => Self::Video(VideoQuality::from_db(value)),
        }
    }
}

/// Per-item download specification stored in SQLite and passed to `yt-dlp`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadOptions {
    pub media_kind: MediaKind,
    pub format: DownloadFormat,
    pub quality: DownloadQuality,
    pub embed_metadata: bool,
    pub embed_thumbnail: bool,
    pub embed_subtitles: bool,
    pub output_dir: Option<PathBuf>,
}

impl Default for DownloadOptions {
    fn default() -> Self {
        Self {
            media_kind: MediaKind::Audio,
            format: DownloadFormat::Audio(AudioFormat::Mp3),
            quality: DownloadQuality::Audio(AudioQuality::Best),
            embed_metadata: true,
            embed_thumbnail: true,
            embed_subtitles: false,
            output_dir: None,
        }
    }
}

/// Cookie source passed to `yt-dlp` (`--cookies` or `--cookies-from-browser`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YtDlpCookies<'a> {
    None,
    File(&'a Path),
    Browser(&'a str),
}

/// Trait for building concrete `yt-dlp` command-line arguments from a download specification.
pub trait YtDlpArgsBuilder {
    fn build_download_args(
        &self,
        url: &str,
        target_dir: &Path,
        ffmpeg_location: Option<&Path>,
        proxy: Option<&str>,
        cookies: YtDlpCookies<'_>,
        output_template_override: Option<&str>,
    ) -> Vec<String>;
}

impl YtDlpArgsBuilder for DownloadOptions {
    fn build_download_args(
        &self,
        url: &str,
        target_dir: &Path,
        ffmpeg_location: Option<&Path>,
        proxy: Option<&str>,
        cookies: YtDlpCookies<'_>,
        output_template_override: Option<&str>,
    ) -> Vec<String> {
        let output_template = output_template_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("%(title).180B.%(ext)s");

        let mut args = vec![
            "--no-playlist".to_string(),
            "--no-warnings".to_string(),
            "--newline".to_string(),
            "--progress".to_string(),
            "--progress-template".to_string(),
            "download:DOWNTONE_PROGRESS|%(progress._percent_str)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s".to_string(),
            "--print".to_string(),
            "before_dl:DOWNTONE_TARGET_PATH:%(filepath)s".to_string(),
            "--print".to_string(),
            "after_move:DOWNTONE_FINAL_PATH:%(filepath)s".to_string(),
            "--continue".to_string(),
            "--socket-timeout".to_string(),
            "15".to_string(),
            "-P".to_string(),
            target_dir.to_string_lossy().to_string(),
            "-o".to_string(),
            output_template.to_string(),
        ];

        if let Some(ffmpeg) = ffmpeg_location {
            args.push("--ffmpeg-location".to_string());
            args.push(ffmpeg.to_string_lossy().to_string());
        }

        if let Some(proxy_url) = proxy.map(str::trim).filter(|p| !p.is_empty()) {
            args.push("--proxy".to_string());
            args.push(proxy_url.to_string());
        }

        match cookies {
            YtDlpCookies::None => {}
            YtDlpCookies::File(path) => {
                if !path.as_os_str().is_empty() {
                    args.push("--cookies".to_string());
                    args.push(path.to_string_lossy().to_string());
                }
            }
            YtDlpCookies::Browser(browser) => {
                let trimmed = browser.trim();
                if !trimmed.is_empty() {
                    args.push("--cookies-from-browser".to_string());
                    args.push(trimmed.to_string());
                }
            }
        }

        match (self.media_kind, self.format, self.quality) {
            (MediaKind::Audio, DownloadFormat::Audio(fmt), DownloadQuality::Audio(qual)) => {
                args.push("-f".to_string());
                args.push("bestaudio/best".to_string());
                args.push("--extract-audio".to_string());
                args.push("--audio-format".to_string());
                args.push(fmt.as_str().to_string());
                args.push("--audio-quality".to_string());
                args.push(qual.yt_dlp_arg().to_string());

                if self.embed_metadata {
                    args.push("--embed-metadata".to_string());
                }
                if self.embed_thumbnail && fmt.supports_embedded_thumbnail() {
                    args.push("--embed-thumbnail".to_string());
                }
            }
            (MediaKind::Video, DownloadFormat::Video(fmt), DownloadQuality::Video(qual)) => {
                let format_expr = match qual.max_height() {
                    Some(h) => match fmt {
                        VideoFormat::Mp4 => format!(
                            "bestvideo[height<={h}][ext=mp4]+bestaudio[ext=m4a]/bestvideo[height<={h}]+bestaudio/best[height<={h}]/best"
                        ),
                        VideoFormat::Webm => format!(
                            "bestvideo[height<={h}][ext=webm]+bestaudio[ext=webm]/bestvideo[height<={h}]+bestaudio/best[height<={h}]/best"
                        ),
                        VideoFormat::Mkv => format!(
                            "bestvideo[height<={h}]+bestaudio/best[height<={h}]/best"
                        ),
                    },
                    None => match fmt {
                        VideoFormat::Mp4 => {
                            "bestvideo[ext=mp4]+bestaudio[ext=m4a]/bestvideo+bestaudio/best"
                                .to_string()
                        }
                        VideoFormat::Webm => {
                            "bestvideo[ext=webm]+bestaudio[ext=webm]/bestvideo+bestaudio/best"
                                .to_string()
                        }
                        VideoFormat::Mkv => "bestvideo+bestaudio/best".to_string(),
                    },
                };

                args.push("-f".to_string());
                args.push(format_expr);
                args.push("--merge-output-format".to_string());
                args.push(fmt.as_str().to_string());

                if self.embed_metadata {
                    args.push("--embed-metadata".to_string());
                }
                if self.embed_thumbnail && fmt.supports_embedded_thumbnail() {
                    args.push("--embed-thumbnail".to_string());
                }
                if self.embed_subtitles {
                    args.push("--embed-subs".to_string());
                    args.push("--sub-langs".to_string());
                    args.push("en.*,hu.*".to_string());
                }
            }
            // Defensive fallback if enum variants are mismatched
            _ => {
                args.push("-f".to_string());
                args.push("bestaudio/best".to_string());
                args.push("--extract-audio".to_string());
                args.push("--audio-format".to_string());
                args.push("mp3".to_string());
            }
        }

        args.push(url.to_string());
        args
    }
}

/// Lifecycle state of a queued download item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum QueueStatus {
    #[default]
    Queued,
    Fetching,
    Downloading,
    Processing,
    Paused,
    Completed,
    Failed,
}

impl QueueStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Fetching => "fetching",
            Self::Downloading => "downloading",
            Self::Processing => "processing",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "fetching" => Self::Fetching,
            "downloading" => Self::Downloading,
            "processing" => Self::Processing,
            "paused" => Self::Paused,
            "completed" | "finished" => Self::Completed,
            "failed" | "error" => Self::Failed,
            _ => Self::Queued,
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(self, Self::Fetching | Self::Downloading | Self::Processing)
    }

    pub fn can_start(&self) -> bool {
        matches!(self, Self::Queued | Self::Paused | Self::Failed)
    }
}

impl fmt::Display for QueueStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A live progress snapshot emitted by the downloader engine.
#[derive(Debug, Clone, Default)]
pub struct ProgressUpdate {
    pub item_id: i64,
    pub percent: f32,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bps: Option<f64>,
    pub eta_secs: Option<u64>,
    pub status: QueueStatus,
}

/// A single item in the active queue combining persistent DB state and live progress.
#[derive(Debug, Clone)]
pub struct QueueItem {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub uploader: Option<String>,
    pub thumbnail: Option<String>,
    pub duration_secs: Option<u64>,
    pub status: QueueStatus,
    pub error: Option<String>,
    pub options: DownloadOptions,
    pub percent: f32,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bps: Option<f64>,
    pub eta_secs: Option<u64>,
    #[allow(dead_code)]
    pub output_path: Option<PathBuf>,
    #[allow(dead_code)]
    pub created_at: String,
}

impl QueueItem {
    pub fn display_title(&self) -> &str {
        if self.title.trim().is_empty() {
            &self.url
        } else {
            &self.title
        }
    }
}

/// Search target selected in the top header search bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SearchSource {
    #[default]
    Local,
    YouTube,
    Music,
}

impl SearchSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::YouTube => "youtube",
            Self::Music => "music",
        }
    }

    pub fn is_online(&self) -> bool {
        matches!(self, Self::YouTube | Self::Music)
    }
}

/// Metadata preview item returned when inspecting a single URL or playlist.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedTrack {
    pub url: String,
    pub title: String,
    pub uploader: Option<String>,
    pub thumbnail: Option<String>,
    pub duration_secs: Option<u64>,
    pub filesize_approx: Option<u64>,
}

/// Completed download entry persisted in the Library (`download_history`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub uploader: Option<String>,
    pub thumbnail: Option<String>,
    pub media_kind: MediaKind,
    pub format: String,
    pub quality: String,
    pub duration_secs: Option<u64>,
    pub file_size_bytes: Option<u64>,
    pub output_path: PathBuf,
    pub downloaded_at: String,
}

/// Summary of local storage usage in the configured download folder.
#[derive(Debug, Clone, Default)]
pub struct StorageStats {
    pub total_bytes: u64,
    pub file_count: usize,
    pub audio_count: usize,
    pub video_count: usize,
}

/// Formatting extension trait for byte sizes and transfer rates.
pub trait ByteFormat {
    fn format_bytes(self) -> String;
    fn format_speed(self) -> String;
}

impl ByteFormat for u64 {
    fn format_bytes(self) -> String {
        (self as f64).format_bytes()
    }

    fn format_speed(self) -> String {
        (self as f64).format_speed()
    }
}

impl ByteFormat for f64 {
    fn format_bytes(self) -> String {
        const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
        if !self.is_finite() || self <= 0.0 {
            return "0 B".to_string();
        }
        let mut value = self;
        let mut unit = 0usize;
        while value >= 1024.0 && unit < UNITS.len() - 1 {
            value /= 1024.0;
            unit += 1;
        }
        if unit == 0 {
            format!("{} {}", value as u64, UNITS[unit])
        } else {
            format!("{value:.1} {}", UNITS[unit])
        }
    }

    fn format_speed(self) -> String {
        format!("{}/s", self.format_bytes())
    }
}

/// Formatting extension trait for media durations and ETAs.
pub trait DurationFormat {
    fn format_duration(self) -> String;
}

impl DurationFormat for u64 {
    fn format_duration(self) -> String {
        let hours = self / 3600;
        let mins = (self % 3600) / 60;
        let secs = self % 60;
        if hours > 0 {
            format!("{hours}:{mins:02}:{secs:02}")
        } else {
            format!("{mins:02}:{secs:02}")
        }
    }
}

/// Trait for validating and normalizing user-supplied URLs or bare video IDs.
pub trait MediaUrlNormalizer: Send + Sync {
    /// Normalize a single raw string into a valid media URL (supporting bare 11-char YouTube IDs).
    fn normalize(&self, raw: &str) -> Option<String>;

    /// Split multiline or whitespace-separated bulk input into unique normalized URLs.
    fn normalize_bulk(&self, raw_block: &str) -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        let mut result = Vec::new();
        for token in raw_block.lines().flat_map(|line| line.split_whitespace()) {
            if let Some(normalized) = self.normalize(token)
                && seen.insert(normalized.clone())
            {
                result.push(normalized);
            }
        }
        result
    }
}

/// Default URL normalizer preserving `youtube_downloader`'s bare YouTube ID normalization.
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultUrlNormalizer;

impl DefaultUrlNormalizer {
    fn youtube_id_regex() -> &'static Regex {
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9_-]{11}$").expect("valid regex"))
    }
}

impl MediaUrlNormalizer for DefaultUrlNormalizer {
    fn normalize(&self, raw: &str) -> Option<String> {
        let trimmed = raw.trim().trim_matches('"').trim_matches('\'');
        if trimmed.is_empty() {
            return None;
        }
        if let Some(spotify_url) = crate::core::resolver::normalize_spotify_uri(trimmed) {
            return Some(spotify_url);
        }
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            // Minimal sanity check for a host after scheme
            let rest = trimmed
                .strip_prefix("https://")
                .or_else(|| trimmed.strip_prefix("http://"))?;
            if rest.contains('.') && !rest.starts_with('.') {
                return Some(trimmed.to_string());
            }
            return None;
        }
        if Self::youtube_id_regex().is_match(trimmed) {
            return Some(format!("https://www.youtube.com/watch?v={trimmed}"));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_urls_and_bare_youtube_ids() {
        let norm = DefaultUrlNormalizer;
        assert_eq!(
            norm.normalize("dQw4w9WgXcQ"),
            Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string())
        );
        assert_eq!(
            norm.normalize("  https://youtu.be/dQw4w9WgXcQ  "),
            Some("https://youtu.be/dQw4w9WgXcQ".to_string())
        );
        assert_eq!(norm.normalize("not a url"), None);
        assert_eq!(norm.normalize("http://localhost"), None);
    }

    #[test]
    fn normalizes_bulk_deduped() {
        let norm = DefaultUrlNormalizer;
        let urls = norm.normalize_bulk(
            "dQw4w9WgXcQ\nhttps://www.youtube.com/watch?v=dQw4w9WgXcQ\ninvalid\nhttps://vimeo.com/12345",
        );
        assert_eq!(
            urls,
            vec![
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
                "https://vimeo.com/12345".to_string(),
            ]
        );
    }

    #[test]
    fn builds_audio_mp3_args_with_metadata_and_thumbnail() {
        let opts = DownloadOptions {
            media_kind: MediaKind::Audio,
            format: DownloadFormat::Audio(AudioFormat::Mp3),
            quality: DownloadQuality::Audio(AudioQuality::Kbps320),
            embed_metadata: true,
            embed_thumbnail: true,
            embed_subtitles: false,
            output_dir: None,
        };
        let args = opts.build_download_args(
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            Path::new("/tmp/music"),
            Some(Path::new("/usr/bin/ffmpeg")),
            Some("socks5://127.0.0.1:1080"),
            YtDlpCookies::Browser("chrome"),
            Some("Rick Astley - Never Gonna Give You Up.%(ext)s"),
        );
        assert!(args.iter().any(|a| a == "--extract-audio"));
        assert!(args.iter().any(|a| a == "mp3"));
        assert!(args.iter().any(|a| a == "320K"));
        assert!(args.iter().any(|a| a == "--embed-metadata"));
        assert!(args.iter().any(|a| a == "--embed-thumbnail"));
        assert!(args.iter().any(|a| a == "--proxy"));
        assert!(args.iter().any(|a| a == "--cookies-from-browser"));
        assert!(args.iter().any(|a| a == "chrome"));
        assert!(args.iter().any(|a| a == "Rick Astley - Never Gonna Give You Up.%(ext)s"));
        assert!(args.iter().any(|a| a == "--ffmpeg-location"));
    }

    #[test]
    fn builds_video_mp4_1080p_args_with_subtitles() {
        let opts = DownloadOptions {
            media_kind: MediaKind::Video,
            format: DownloadFormat::Video(VideoFormat::Mp4),
            quality: DownloadQuality::Video(VideoQuality::P1080),
            embed_metadata: true,
            embed_thumbnail: true,
            embed_subtitles: true,
            output_dir: None,
        };
        let args = opts.build_download_args(
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            Path::new("/tmp/videos"),
            None,
            None,
            YtDlpCookies::File(Path::new("/tmp/cookies.txt")),
            None,
        );
        assert!(args.iter().any(|a| a == "--merge-output-format"));
        assert!(args.iter().any(|a| a == "mp4"));
        assert!(args.iter().any(|a| a.contains("height<=1080")));
        assert!(args.iter().any(|a| a == "--embed-subs"));
        assert!(args.iter().any(|a| a == "--cookies"));
        assert!(args.iter().any(|a| a == "/tmp/cookies.txt"));
        assert!(!args.contains(&"--extract-audio".to_string()));
    }

    #[test]
    fn formats_bytes_and_durations() {
        assert_eq!(0u64.format_bytes(), "0 B");
        assert_eq!(1536u64.format_bytes(), "1.5 KB");
        assert_eq!((2.5 * 1024.0 * 1024.0).format_speed(), "2.5 MB/s");
        assert_eq!(65u64.format_duration(), "01:05");
        assert_eq!(3661u64.format_duration(), "1:01:01");
    }
}
