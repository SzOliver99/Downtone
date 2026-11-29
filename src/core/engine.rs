use anyhow::{Context, Result, anyhow};
use async_trait::async_trait;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::core::config::AppConfig;
use crate::core::installer::{
    DependencyProvisioner, ExternalTool, configure_background_command,
};
use crate::core::models::{
    DefaultUrlNormalizer, MediaUrlNormalizer, ProgressUpdate, QueueItem, QueueStatus,
    ResolvedTrack, YtDlpArgsBuilder,
};

/// Result produced when a media download completes successfully.
#[derive(Debug, Clone)]
pub struct DownloadArtifact {
    pub output_path: PathBuf,
    pub file_size_bytes: Option<u64>,
}

/// Structured error returned by the download engine so the orchestrator can distinguish
/// user pause/cancel from genuine network or tool failures.
#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("Download cancelled by user")]
    Cancelled,
    #[error("Required binary missing: {0}")]
    MissingTool(String),
    #[error("{0}")]
    ProcessFailed(String),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

pub type ProgressCallback = Arc<dyn Fn(ProgressUpdate) + Send + Sync>;

/// Trait for extracting metadata and expanding playlists from a media URL.
#[async_trait]
pub trait MediaExtractor: Send + Sync {
    async fn inspect_url(&self, url: &str, config: &AppConfig) -> Result<Vec<ResolvedTrack>>;
}

/// Trait for executing a media download (Audio or Video) with live progress & cancellation.
#[async_trait]
pub trait MediaDownloader: Send + Sync {
    async fn download(
        &self,
        item: &QueueItem,
        target_dir: &Path,
        config: &AppConfig,
        cancel: CancellationToken,
        on_progress: ProgressCallback,
    ) -> std::result::Result<DownloadArtifact, DownloadError>;
}

/// Async `yt-dlp` implementation of [`MediaExtractor`] and [`MediaDownloader`].
pub struct YtDlpEngine<P: DependencyProvisioner> {
    provisioner: Arc<P>,
    normalizer: DefaultUrlNormalizer,
}

impl<P: DependencyProvisioner> YtDlpEngine<P> {
    pub fn new(provisioner: Arc<P>) -> Self {
        Self {
            provisioner,
            normalizer: DefaultUrlNormalizer,
        }
    }

    fn resolve_yt_dlp(&self, config: &AppConfig) -> std::result::Result<PathBuf, DownloadError> {
        self.provisioner
            .resolve_binary(ExternalTool::YtDlp, config)
            .ok_or_else(|| DownloadError::MissingTool("yt-dlp".to_string()))
    }

    fn resolve_ffmpeg(&self, config: &AppConfig) -> Option<PathBuf> {
        self.provisioner
            .resolve_binary(ExternalTool::Ffmpeg, config)
    }

    /// Parse a line emitted by our `--progress-template`:
    /// `DOWNTONE_PROGRESS| 45.2%|123456|273000|NA|1048576.0|12`
    pub fn parse_progress_line(item_id: i64, line: &str) -> Option<ProgressUpdate> {
        let payload = line.trim().strip_prefix("DOWNTONE_PROGRESS|")?;
        let parts: Vec<&str> = payload.split('|').collect();
        if parts.len() < 6 {
            return None;
        }

        let percent = parts[0]
            .trim()
            .trim_end_matches('%')
            .parse::<f32>()
            .ok()
            .map(|v| v.clamp(0.0, 100.0))
            .unwrap_or(0.0);

        let downloaded_bytes = parse_opt_u64(parts[1]).unwrap_or(0);
        let total_bytes = parse_opt_u64(parts[2]).or_else(|| parse_opt_u64(parts[3]));
        let speed_bps = parse_opt_f64(parts[4]);
        let eta_secs = parse_opt_u64(parts[5]);

        let status = if percent >= 99.9 {
            QueueStatus::Processing
        } else {
            QueueStatus::Downloading
        };

        Some(ProgressUpdate {
            item_id,
            percent,
            downloaded_bytes,
            total_bytes,
            speed_bps,
            eta_secs,
            status,
        })
    }

    fn parse_final_path_line(line: &str) -> Option<PathBuf> {
        let raw = line.trim().strip_prefix("DOWNTONE_FINAL_PATH:")?.trim();
        if raw.is_empty() || raw == "NA" {
            None
        } else {
            Some(PathBuf::from(raw))
        }
    }
}

fn parse_opt_u64(raw: &str) -> Option<u64> {
    let cleaned = raw.trim();
    if cleaned.is_empty() || cleaned.eq_ignore_ascii_case("NA") || cleaned == "None" {
        return None;
    }
    cleaned
        .parse::<u64>()
        .ok()
        .or_else(|| cleaned.parse::<f64>().ok().map(|v| v.max(0.0) as u64))
}

fn parse_opt_f64(raw: &str) -> Option<f64> {
    let cleaned = raw.trim();
    if cleaned.is_empty() || cleaned.eq_ignore_ascii_case("NA") || cleaned == "None" {
        return None;
    }
    cleaned.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0)
}

#[derive(Debug, Deserialize)]
struct YtDlpJsonRoot {
    #[serde(rename = "_type")]
    entry_type: Option<String>,
    id: Option<String>,
    title: Option<String>,
    webpage_url: Option<String>,
    url: Option<String>,
    uploader: Option<String>,
    channel: Option<String>,
    thumbnail: Option<String>,
    thumbnails: Option<Vec<YtDlpThumbnail>>,
    duration: Option<f64>,
    filesize: Option<u64>,
    filesize_approx: Option<u64>,
    entries: Option<Vec<Option<YtDlpJsonEntry>>>,
}

#[derive(Debug, Deserialize)]
struct YtDlpJsonEntry {
    id: Option<String>,
    title: Option<String>,
    webpage_url: Option<String>,
    url: Option<String>,
    uploader: Option<String>,
    channel: Option<String>,
    thumbnail: Option<String>,
    thumbnails: Option<Vec<YtDlpThumbnail>>,
    duration: Option<f64>,
    filesize: Option<u64>,
    filesize_approx: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct YtDlpThumbnail {
    url: Option<String>,
}

fn pick_thumbnail(direct: Option<String>, list: Option<Vec<YtDlpThumbnail>>) -> Option<String> {
    if direct.as_deref().is_some_and(|s| !s.is_empty()) {
        return direct;
    }
    list.and_then(|mut thumbs| thumbs.pop().and_then(|t| t.url))
}

#[async_trait]
impl<P: DependencyProvisioner + 'static> MediaExtractor for YtDlpEngine<P> {
    async fn inspect_url(&self, url: &str, config: &AppConfig) -> Result<Vec<ResolvedTrack>> {
        let yt_dlp = self
            .resolve_yt_dlp(config)
            .map_err(|e| anyhow!(e.to_string()))?;

        let mut cmd = Command::new(yt_dlp);
        cmd.args([
            "-J",
            "--flat-playlist",
            "--no-warnings",
            "--socket-timeout",
            "15",
        ]);
        if let Some(proxy) = config
            .proxy_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            cmd.args(["--proxy", proxy]);
        }
        cmd.arg(url);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        configure_background_command(&mut cmd);

        let output = cmd
            .output()
            .await
            .context("failed to execute yt-dlp for metadata extraction")?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(anyhow!(if stderr.is_empty() {
                format!("yt-dlp failed with exit code {:?}", output.status.code())
            } else {
                stderr
            }));
        }

        let root: YtDlpJsonRoot = serde_json::from_slice(&output.stdout)
            .context("failed to parse yt-dlp metadata JSON")?;

        let is_playlist = root.entry_type.as_deref() == Some("playlist")
            || root.entries.as_ref().is_some_and(|e| !e.is_empty());

        if is_playlist {
            let mut tracks = Vec::new();
            for entry in root.entries.unwrap_or_default().into_iter().flatten() {
                let raw_url = entry
                    .webpage_url
                    .or(entry.url)
                    .or(entry.id)
                    .unwrap_or_default();
                let Some(normalized_url) = self.normalizer.normalize(&raw_url) else {
                    continue;
                };
                let title = entry
                    .title
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| normalized_url.clone());

                tracks.push(ResolvedTrack {
                    url: normalized_url,
                    title,
                    uploader: entry.uploader.or(entry.channel),
                    thumbnail: pick_thumbnail(entry.thumbnail, entry.thumbnails),
                    duration_secs: entry.duration.map(|d| d.max(0.0) as u64),
                    filesize_approx: entry.filesize.or(entry.filesize_approx),
                });
            }
            return Ok(tracks);
        }

        let raw_url = root
            .webpage_url
            .or(root.url)
            .or(root.id)
            .unwrap_or_else(|| url.to_string());
        let normalized_url = self
            .normalizer
            .normalize(&raw_url)
            .unwrap_or_else(|| url.to_string());
        let title = root
            .title
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| normalized_url.clone());

        Ok(vec![ResolvedTrack {
            url: normalized_url,
            title,
            uploader: root.uploader.or(root.channel),
            thumbnail: pick_thumbnail(root.thumbnail, root.thumbnails),
            duration_secs: root.duration.map(|d| d.max(0.0) as u64),
            filesize_approx: root.filesize.or(root.filesize_approx),
        }])
    }
}

#[async_trait]
impl<P: DependencyProvisioner + 'static> MediaDownloader for YtDlpEngine<P> {
    async fn download(
        &self,
        item: &QueueItem,
        target_dir: &Path,
        config: &AppConfig,
        cancel: CancellationToken,
        on_progress: ProgressCallback,
    ) -> std::result::Result<DownloadArtifact, DownloadError> {
        let yt_dlp = self.resolve_yt_dlp(config)?;
        let ffmpeg = self.resolve_ffmpeg(config);

        tokio::fs::create_dir_all(target_dir)
            .await
            .with_context(|| {
                format!(
                    "failed to create target download directory {}",
                    target_dir.display()
                )
            })?;

        let args = item.options.build_download_args(
            &item.url,
            target_dir,
            ffmpeg.as_deref(),
            config.proxy_url.as_deref(),
        );

        let mut cmd = Command::new(&yt_dlp);
        cmd.args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        configure_background_command(&mut cmd);

        let mut child = cmd
            .spawn()
            .with_context(|| format!("failed to spawn {}", yt_dlp.display()))?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| DownloadError::Other(anyhow!("missing child stdout")))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| DownloadError::Other(anyhow!("missing child stderr")))?;

        let mut stdout_lines = BufReader::new(stdout).lines();
        let mut stderr_lines = BufReader::new(stderr).lines();

        let mut final_path: Option<PathBuf> = None;
        let mut stderr_tail: Vec<String> = Vec::new();
        let mut stdout_done = false;
        let mut stderr_done = false;

        loop {
            if stdout_done && stderr_done {
                break;
            }
            tokio::select! {
                _ = cancel.cancelled() => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    return Err(DownloadError::Cancelled);
                }
                line = stdout_lines.next_line(), if !stdout_done => {
                    match line {
                        Ok(Some(text)) => {
                            if let Some(update) = Self::parse_progress_line(item.id, &text) {
                                on_progress(update);
                            } else if let Some(path) = Self::parse_final_path_line(&text) {
                                final_path = Some(path);
                            } else if text.contains("[Merger]")
                                || text.contains("[ExtractAudio]")
                                || text.contains("[EmbedThumbnail]")
                                || text.contains("[Metadata]")
                                || text.contains("[Fixup")
                            {
                                on_progress(ProgressUpdate {
                                    item_id: item.id,
                                    percent: 99.5,
                                    downloaded_bytes: item.downloaded_bytes,
                                    total_bytes: item.total_bytes,
                                    speed_bps: None,
                                    eta_secs: Some(0),
                                    status: QueueStatus::Processing,
                                });
                            }
                        }
                        Ok(None) | Err(_) => stdout_done = true,
                    }
                }
                line = stderr_lines.next_line(), if !stderr_done => {
                    match line {
                        Ok(Some(text)) => {
                            let trimmed = text.trim();
                            if !trimmed.is_empty() {
                                if stderr_tail.len() >= 8 {
                                    stderr_tail.remove(0);
                                }
                                stderr_tail.push(trimmed.to_string());
                            }
                        }
                        Ok(None) | Err(_) => stderr_done = true,
                    }
                }
            }
        }

        let status = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                return Err(DownloadError::Cancelled);
            }
            res = child.wait() => res.context("failed waiting for yt-dlp exit")?,
        };

        if !status.success() {
            let reason = if stderr_tail.is_empty() {
                format!("yt-dlp exited with code {:?}", status.code())
            } else {
                stderr_tail.join(" | ")
            };
            return Err(DownloadError::ProcessFailed(reason));
        }

        let resolved_path = final_path.unwrap_or_else(|| target_dir.to_path_buf());
        let file_size_bytes = tokio::fs::metadata(&resolved_path)
            .await
            .ok()
            .filter(|m| m.is_file())
            .map(|m| m.len());

        Ok(DownloadArtifact {
            output_path: resolved_path,
            file_size_bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::installer::SystemProvisioner;

    #[test]
    fn parses_progress_template_line() {
        let line = "DOWNTONE_PROGRESS| 64.5%|6450000|10000000|NA|2097152.0|2";
        let update = YtDlpEngine::<SystemProvisioner>::parse_progress_line(42, line)
            .expect("valid progress");
        assert_eq!(update.item_id, 42);
        assert!((update.percent - 64.5).abs() < 0.01);
        assert_eq!(update.downloaded_bytes, 6_450_000);
        assert_eq!(update.total_bytes, Some(10_000_000));
        assert_eq!(update.speed_bps, Some(2_097_152.0));
        assert_eq!(update.eta_secs, Some(2));
        assert_eq!(update.status, QueueStatus::Downloading);
    }

    #[test]
    fn parses_estimated_total_when_exact_na() {
        let line = "DOWNTONE_PROGRESS|100.0%|5000000|NA|5000000|NA|0";
        let update = YtDlpEngine::<SystemProvisioner>::parse_progress_line(7, line)
            .expect("valid progress");
        assert_eq!(update.total_bytes, Some(5_000_000));
        assert_eq!(update.status, QueueStatus::Processing);
    }
}
