use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::core::models::{
    AudioFormat, AudioQuality, DownloadFormat, DownloadOptions, DownloadQuality, MediaKind,
    VideoFormat, VideoQuality,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    #[default]
    En,
    Hu,
}

impl Locale {
    pub fn code(&self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Hu => "hu",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Hu => "Magyar",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

/// Optional browser whose cookies `yt-dlp` reads via `--cookies-from-browser` to unlock
/// age-restricted YouTube videos, bot checks, Instagram, X, and other login-gated sites.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BrowserCookiesSource {
    #[default]
    None,
    Chrome,
    Edge,
    Firefox,
    Brave,
    Opera,
    Vivaldi,
}

impl BrowserCookiesSource {
    pub const ALL: &'static [BrowserCookiesSource] = &[
        BrowserCookiesSource::None,
        BrowserCookiesSource::Chrome,
        BrowserCookiesSource::Edge,
        BrowserCookiesSource::Firefox,
        BrowserCookiesSource::Brave,
        BrowserCookiesSource::Opera,
        BrowserCookiesSource::Vivaldi,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Chrome => "chrome",
            Self::Edge => "edge",
            Self::Firefox => "firefox",
            Self::Brave => "brave",
            Self::Opera => "opera",
            Self::Vivaldi => "vivaldi",
        }
    }

    pub fn yt_dlp_arg(&self) -> Option<&'static str> {
        match self {
            Self::None => None,
            other => Some(other.as_str()),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::None => "Off",
            Self::Chrome => "Chrome",
            Self::Edge => "Edge",
            Self::Firefox => "Firefox",
            Self::Brave => "Brave",
            Self::Opera => "Opera",
            Self::Vivaldi => "Vivaldi",
        }
    }
}

/// Persistent application configuration saved to OS-specific config directory
/// (e.g. `~/.config/downtone/config.toml` on Linux).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub locale: Locale,
    pub theme: ThemePreference,
    pub animations_enabled: bool,
    pub output_dir: PathBuf,
    pub separate_media_folders: bool,
    pub max_concurrent_downloads: usize,
    pub auto_start_downloads: bool,
    pub default_media_kind: MediaKind,
    pub default_audio_format: AudioFormat,
    pub default_audio_quality: AudioQuality,
    pub default_video_format: VideoFormat,
    pub default_video_quality: VideoQuality,
    pub embed_metadata: bool,
    pub embed_thumbnail: bool,
    pub embed_subtitles: bool,
    pub proxy_url: Option<String>,
    pub cookies_from_browser: BrowserCookiesSource,
    pub cookies_file_path: Option<PathBuf>,
    pub yt_dlp_path_override: Option<PathBuf>,
    pub ffmpeg_path_override: Option<PathBuf>,
}

impl Default for AppConfig {
    fn default() -> Self {
        let output_dir = dirs::download_dir()
            .or_else(dirs::audio_dir)
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Downtone");

        Self {
            locale: Locale::En,
            theme: ThemePreference::System,
            animations_enabled: true,
            output_dir,
            separate_media_folders: true,
            max_concurrent_downloads: 3,
            auto_start_downloads: true,
            default_media_kind: MediaKind::Audio,
            default_audio_format: AudioFormat::Mp3,
            default_audio_quality: AudioQuality::Best,
            default_video_format: VideoFormat::Mp4,
            default_video_quality: VideoQuality::P1080,
            embed_metadata: true,
            embed_thumbnail: true,
            embed_subtitles: false,
            proxy_url: None,
            cookies_from_browser: BrowserCookiesSource::None,
            cookies_file_path: None,
            yt_dlp_path_override: None,
            ffmpeg_path_override: None,
        }
    }
}

impl AppConfig {
    /// Build default [`DownloadOptions`] matching the user's preferences for a given [`MediaKind`].
    pub fn default_options_for(&self, kind: MediaKind) -> DownloadOptions {
        match kind {
            MediaKind::Audio => DownloadOptions {
                media_kind: MediaKind::Audio,
                format: DownloadFormat::Audio(self.default_audio_format),
                quality: DownloadQuality::Audio(self.default_audio_quality),
                embed_metadata: self.embed_metadata,
                embed_thumbnail: self.embed_thumbnail,
                embed_subtitles: false,
                output_dir: None,
            },
            MediaKind::Video => DownloadOptions {
                media_kind: MediaKind::Video,
                format: DownloadFormat::Video(self.default_video_format),
                quality: DownloadQuality::Video(self.default_video_quality),
                embed_metadata: self.embed_metadata,
                embed_thumbnail: self.embed_thumbnail,
                embed_subtitles: self.embed_subtitles,
                output_dir: None,
            },
        }
    }

    /// Resolve the actual destination folder for a given download item.
    pub fn resolve_target_dir(&self, options: &DownloadOptions) -> PathBuf {
        if let Some(custom) = &options.output_dir
            && !custom.as_os_str().is_empty()
        {
            return custom.clone();
        }
        if self.separate_media_folders {
            match options.media_kind {
                MediaKind::Audio => self.output_dir.join("Audio"),
                MediaKind::Video => self.output_dir.join("Video"),
            }
        } else {
            self.output_dir.clone()
        }
    }

    /// Returns the OS-specific path for `config.toml` (`~/.config/downtone/config.toml` on Linux).
    pub fn default_config_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("downtone")
            .join("config.toml")
    }

    /// Returns the OS-specific local data directory (`~/.local/share/downtone` on Linux).
    pub fn default_data_dir() -> PathBuf {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("downtone")
    }

    /// Returns the OS-specific SQLite database path (`~/.local/share/downtone/downtone.db` on Linux).
    pub fn default_database_path() -> PathBuf {
        Self::default_data_dir().join("downtone.db")
    }

    /// Returns the app-local `bin/` directory for managed `yt-dlp` / `ffmpeg` binaries.
    pub fn managed_bin_dir() -> PathBuf {
        Self::default_data_dir().join("bin")
    }
}

/// Trait abstracting configuration persistence so tests and alternate backends can swap storage.
pub trait ConfigStore: Send + Sync {
    fn load(&self) -> Result<AppConfig>;
    fn save(&self, config: &AppConfig) -> Result<()>;
    #[allow(dead_code)]
    fn path(&self) -> &Path;
}

/// File-backed TOML configuration store.
#[derive(Debug, Clone)]
pub struct TomlConfigStore {
    path: PathBuf,
}

impl TomlConfigStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn default_location() -> Self {
        Self::new(AppConfig::default_config_path())
    }
}

impl ConfigStore for TomlConfigStore {
    fn load(&self) -> Result<AppConfig> {
        if !self.path.exists() {
            let default = AppConfig::default();
            let _ = self.save(&default);
            return Ok(default);
        }
        let raw = std::fs::read_to_string(&self.path)
            .with_context(|| format!("failed to read config from {}", self.path.display()))?;
        let mut parsed: AppConfig = toml::from_str(&raw)
            .with_context(|| format!("failed to parse TOML config at {}", self.path.display()))?;
        parsed.max_concurrent_downloads = parsed.max_concurrent_downloads.clamp(1, 8);
        Ok(parsed)
    }

    fn save(&self, config: &AppConfig) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).with_context(|| {
                format!("failed to create config directory {}", parent.display())
            })?;
        }
        let mut sanitized = config.clone();
        sanitized.max_concurrent_downloads = sanitized.max_concurrent_downloads.clamp(1, 8);
        let serialized =
            toml::to_string_pretty(&sanitized).context("failed to serialize AppConfig to TOML")?;
        std::fs::write(&self.path, serialized)
            .with_context(|| format!("failed to write config to {}", self.path.display()))?;
        Ok(())
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_media_subfolders_correctly() {
        let mut cfg = AppConfig::default();
        cfg.output_dir = PathBuf::from("/tmp/downtone_test");
        cfg.separate_media_folders = true;

        let audio_opts = cfg.default_options_for(MediaKind::Audio);
        let video_opts = cfg.default_options_for(MediaKind::Video);
        assert_eq!(
            cfg.resolve_target_dir(&audio_opts),
            PathBuf::from("/tmp/downtone_test/Audio")
        );
        assert_eq!(
            cfg.resolve_target_dir(&video_opts),
            PathBuf::from("/tmp/downtone_test/Video")
        );

        cfg.separate_media_folders = false;
        assert_eq!(
            cfg.resolve_target_dir(&video_opts),
            PathBuf::from("/tmp/downtone_test")
        );
    }

    #[test]
    fn toml_roundtrip_works() {
        let mut cfg = AppConfig::default();
        assert!(cfg.animations_enabled);
        cfg.animations_enabled = false;
        let encoded = toml::to_string_pretty(&cfg).expect("serialize");
        let decoded: AppConfig = toml::from_str(&encoded).expect("deserialize");
        assert_eq!(cfg, decoded);
    }

    #[test]
    fn legacy_toml_defaults_animations_enabled_to_true() {
        let legacy = r#"
            locale = "en"
            theme = "dark"
        "#;
        let decoded: AppConfig = toml::from_str(legacy).expect("deserialize legacy config");
        assert!(decoded.animations_enabled);
    }
}
