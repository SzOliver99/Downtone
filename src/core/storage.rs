use anyhow::{Context, Result};
use async_trait::async_trait;
use serde::Deserialize;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::core::models::{
    DownloadFormat, DownloadOptions, DownloadQuality, HistoryEntry, MediaKind, QueueItem,
    QueueStatus,
};

/// Result of attempting to insert a new URL into the queue.
#[derive(Debug, Clone)]
pub struct InsertQueueOutcome {
    pub inserted_id: Option<i64>,
    pub skipped_duplicate: bool,
}

/// Repository trait for active download queue persistence (`url_buffer` + `music_buffer_data`).
#[async_trait]
pub trait QueueRepository: Send + Sync {
    async fn requeue_interrupted(&self) -> Result<u64>;
    async fn insert_item(
        &self,
        url: &str,
        initial_title: Option<&str>,
        uploader: Option<&str>,
        thumbnail: Option<&str>,
        duration_secs: Option<u64>,
        options: &DownloadOptions,
    ) -> Result<InsertQueueOutcome>;
    async fn list_queue(&self) -> Result<Vec<QueueItem>>;
    async fn get_item(&self, id: i64) -> Result<Option<QueueItem>>;
    #[allow(dead_code)]
    async fn is_url_queued(&self, url: &str) -> Result<bool>;
    async fn update_status(&self, id: i64, status: QueueStatus, error: Option<&str>) -> Result<()>;
    async fn update_metadata(
        &self,
        id: i64,
        title: &str,
        uploader: Option<&str>,
        thumbnail: Option<&str>,
        duration_secs: Option<u64>,
    ) -> Result<()>;
    async fn update_output_info(
        &self,
        id: i64,
        output_path: &Path,
        filesize_bytes: Option<u64>,
    ) -> Result<()>;
    async fn delete_item(&self, id: i64) -> Result<()>;
    async fn clear_queue(&self, include_active: bool) -> Result<u64>;
}

/// Repository trait for completed download history / Library persistence (`download_history`).
#[async_trait]
pub trait HistoryRepository: Send + Sync {
    async fn record_completed(&self, entry: &HistoryEntry) -> Result<i64>;
    async fn list_history(&self) -> Result<Vec<HistoryEntry>>;
    async fn is_url_downloaded(&self, url: &str) -> Result<bool>;
    async fn delete_history_item(&self, id: i64) -> Result<()>;
    async fn clear_history(&self) -> Result<u64>;
    async fn import_legacy_json(&self, path: &Path) -> Result<usize>;
}

/// SQLite implementation of [`QueueRepository`] and [`HistoryRepository`].
#[derive(Debug, Clone)]
pub struct SqliteStorage {
    pool: SqlitePool,
}

impl SqliteStorage {
    /// Open (or create) the SQLite database at `db_path`, run embedded migrations, and enable WAL.
    pub async fn connect(db_path: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            tokio::fs::create_dir_all(parent).await.with_context(|| {
                format!("failed to create database directory {}", parent.display())
            })?;
        }

        let db_url = format!("sqlite://{}", db_path.to_string_lossy());
        let connect_opts = SqliteConnectOptions::from_str(&db_url)
            .with_context(|| format!("invalid sqlite connection string: {db_url}"))?
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal);

        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(connect_opts)
            .await
            .with_context(|| format!("failed to connect to sqlite db at {}", db_path.display()))?;

        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .context("failed to run SQLite migrations")?;

        Ok(Self { pool })
    }

    /// Open an in-memory SQLite database (ideal for unit & integration tests).
    #[cfg(test)]
    pub async fn connect_in_memory() -> Result<Self> {
        let connect_opts = SqliteConnectOptions::from_str("sqlite::memory:")?
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(connect_opts)
            .await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Self { pool })
    }

    fn row_to_queue_item(row: &sqlx::sqlite::SqliteRow) -> QueueItem {
        let media_kind_raw: String = row.get("media_kind");
        let format_raw: String = row.get("format");
        let quality_raw: String = row.get("quality");
        let media_kind = MediaKind::from_db(&media_kind_raw);

        let output_dir_raw: Option<String> = row.get("output_dir");
        let output_path_raw: Option<String> = row.get("output_path");
        let duration_raw: Option<i64> = row.get("duration_secs");
        let filesize_raw: Option<i64> = row.get("filesize_bytes");
        let status_raw: String = row.get("status");

        let status = QueueStatus::from_db(&status_raw);
        let percent = if status == QueueStatus::Completed {
            100.0
        } else {
            0.0
        };

        QueueItem {
            id: row.get("id"),
            url: row.get("url"),
            title: row
                .get::<Option<String>, _>("title")
                .unwrap_or_default(),
            uploader: row.get("uploader"),
            thumbnail: row.get("thumbnail"),
            duration_secs: duration_raw.and_then(|d| u64::try_from(d).ok()),
            status,
            error: row.get("error"),
            options: DownloadOptions {
                media_kind,
                format: DownloadFormat::from_db(media_kind, &format_raw),
                quality: DownloadQuality::from_db(media_kind, &quality_raw),
                embed_metadata: row.get::<i64, _>("embed_metadata") != 0,
                embed_thumbnail: row.get::<i64, _>("embed_thumbnail") != 0,
                embed_subtitles: row.get::<i64, _>("embed_subtitles") != 0,
                output_dir: output_dir_raw
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from),
            },
            percent,
            downloaded_bytes: 0,
            total_bytes: filesize_raw.and_then(|b| u64::try_from(b).ok()),
            speed_bps: None,
            eta_secs: None,
            output_path: output_path_raw
                .filter(|s| !s.is_empty())
                .map(PathBuf::from),
            created_at: row.get("created_at"),
        }
    }
}

#[async_trait]
impl QueueRepository for SqliteStorage {
    async fn requeue_interrupted(&self) -> Result<u64> {
        let res = sqlx::query(
            r#"
            UPDATE url_buffer
            SET status = 'queued', updated_at = datetime('now')
            WHERE status IN ('fetching', 'downloading', 'processing')
            "#,
        )
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected())
    }

    async fn insert_item(
        &self,
        url: &str,
        initial_title: Option<&str>,
        uploader: Option<&str>,
        thumbnail: Option<&str>,
        duration_secs: Option<u64>,
        options: &DownloadOptions,
    ) -> Result<InsertQueueOutcome> {
        let output_dir_str = options
            .output_dir
            .as_ref()
            .map(|p| p.to_string_lossy().to_string());

        let result = sqlx::query(
            r#"
            INSERT OR IGNORE INTO url_buffer (
                url, status, media_kind, format, quality,
                embed_metadata, embed_thumbnail, embed_subtitles, output_dir
            )
            VALUES (?1, 'queued', ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            "#,
        )
        .bind(url)
        .bind(options.media_kind.as_str())
        .bind(options.format.as_str())
        .bind(options.quality.as_str())
        .bind(if options.embed_metadata { 1i64 } else { 0i64 })
        .bind(if options.embed_thumbnail { 1i64 } else { 0i64 })
        .bind(if options.embed_subtitles { 1i64 } else { 0i64 })
        .bind(output_dir_str)
        .execute(&self.pool)
        .await?;

        if result.rows_affected() == 0 {
            return Ok(InsertQueueOutcome {
                inserted_id: None,
                skipped_duplicate: true,
            });
        }

        let id = result.last_insert_rowid();

        if let Some(title) = initial_title.filter(|t| !t.trim().is_empty()) {
            self.update_metadata(id, title, uploader, thumbnail, duration_secs)
                .await?;
        }

        Ok(InsertQueueOutcome {
            inserted_id: Some(id),
            skipped_duplicate: false,
        })
    }

    async fn list_queue(&self) -> Result<Vec<QueueItem>> {
        let rows = sqlx::query(
            r#"
            SELECT
                u.id, u.url, u.status, u.error,
                u.media_kind, u.format, u.quality,
                u.embed_metadata, u.embed_thumbnail, u.embed_subtitles,
                u.output_dir, u.created_at,
                m.title, m.thumbnail, m.duration_secs, m.uploader,
                m.output_path, m.filesize_bytes
            FROM url_buffer u
            LEFT JOIN music_buffer_data m ON m.url_id = u.id
            ORDER BY u.id DESC
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows.iter().map(Self::row_to_queue_item).collect())
    }

    async fn get_item(&self, id: i64) -> Result<Option<QueueItem>> {
        let row = sqlx::query(
            r#"
            SELECT
                u.id, u.url, u.status, u.error,
                u.media_kind, u.format, u.quality,
                u.embed_metadata, u.embed_thumbnail, u.embed_subtitles,
                u.output_dir, u.created_at,
                m.title, m.thumbnail, m.duration_secs, m.uploader,
                m.output_path, m.filesize_bytes
            FROM url_buffer u
            LEFT JOIN music_buffer_data m ON m.url_id = u.id
            WHERE u.id = ?1
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.as_ref().map(Self::row_to_queue_item))
    }

    async fn is_url_queued(&self, url: &str) -> Result<bool> {
        let row = sqlx::query("SELECT 1 FROM url_buffer WHERE url = ?1 LIMIT 1")
            .bind(url)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
    }

    async fn update_status(&self, id: i64, status: QueueStatus, error: Option<&str>) -> Result<()> {
        sqlx::query(
            r#"
            UPDATE url_buffer
            SET status = ?1, error = ?2, updated_at = datetime('now')
            WHERE id = ?3
            "#,
        )
        .bind(status.as_str())
        .bind(error)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn update_metadata(
        &self,
        id: i64,
        title: &str,
        uploader: Option<&str>,
        thumbnail: Option<&str>,
        duration_secs: Option<u64>,
    ) -> Result<()> {
        let duration_i64 = duration_secs.and_then(|d| i64::try_from(d).ok());
        sqlx::query(
            r#"
            INSERT INTO music_buffer_data (url_id, title, uploader, thumbnail, duration_secs)
            VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(url_id) DO UPDATE SET
                title = excluded.title,
                uploader = COALESCE(excluded.uploader, music_buffer_data.uploader),
                thumbnail = COALESCE(excluded.thumbnail, music_buffer_data.thumbnail),
                duration_secs = COALESCE(excluded.duration_secs, music_buffer_data.duration_secs)
            "#,
        )
        .bind(id)
        .bind(title)
        .bind(uploader)
        .bind(thumbnail)
        .bind(duration_i64)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn update_output_info(
        &self,
        id: i64,
        output_path: &Path,
        filesize_bytes: Option<u64>,
    ) -> Result<()> {
        let size_i64 = filesize_bytes.and_then(|s| i64::try_from(s).ok());
        sqlx::query(
            r#"
            UPDATE music_buffer_data
            SET output_path = ?1, filesize_bytes = COALESCE(?2, filesize_bytes)
            WHERE url_id = ?3
            "#,
        )
        .bind(output_path.to_string_lossy().to_string())
        .bind(size_i64)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn delete_item(&self, id: i64) -> Result<()> {
        sqlx::query("DELETE FROM url_buffer WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn clear_queue(&self, include_active: bool) -> Result<u64> {
        let res = if include_active {
            sqlx::query("DELETE FROM url_buffer")
                .execute(&self.pool)
                .await?
        } else {
            sqlx::query(
                "DELETE FROM url_buffer WHERE status NOT IN ('fetching', 'downloading', 'processing')",
            )
            .execute(&self.pool)
            .await?
        };
        Ok(res.rows_affected())
    }
}

#[derive(Debug, Deserialize)]
struct LegacyHistoryEntry {
    url: String,
    title: Option<String>,
    thumbnail: Option<String>,
    downloaded_at: Option<String>,
}

#[async_trait]
impl HistoryRepository for SqliteStorage {
    async fn record_completed(&self, entry: &HistoryEntry) -> Result<i64> {
        let duration_i64 = entry.duration_secs.and_then(|d| i64::try_from(d).ok());
        let size_i64 = entry.file_size_bytes.and_then(|s| i64::try_from(s).ok());

        let res = sqlx::query(
            r#"
            INSERT INTO download_history (
                url, title, uploader, thumbnail, media_kind, format, quality,
                duration_secs, file_size_bytes, output_path, downloaded_at
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
            ON CONFLICT(url) DO UPDATE SET
                title = excluded.title,
                uploader = COALESCE(excluded.uploader, download_history.uploader),
                thumbnail = COALESCE(excluded.thumbnail, download_history.thumbnail),
                media_kind = excluded.media_kind,
                format = excluded.format,
                quality = excluded.quality,
                duration_secs = COALESCE(excluded.duration_secs, download_history.duration_secs),
                file_size_bytes = COALESCE(excluded.file_size_bytes, download_history.file_size_bytes),
                output_path = excluded.output_path,
                downloaded_at = excluded.downloaded_at
            "#,
        )
        .bind(&entry.url)
        .bind(&entry.title)
        .bind(&entry.uploader)
        .bind(&entry.thumbnail)
        .bind(entry.media_kind.as_str())
        .bind(&entry.format)
        .bind(&entry.quality)
        .bind(duration_i64)
        .bind(size_i64)
        .bind(entry.output_path.to_string_lossy().to_string())
        .bind(&entry.downloaded_at)
        .execute(&self.pool)
        .await?;

        Ok(res.last_insert_rowid())
    }

    async fn list_history(&self) -> Result<Vec<HistoryEntry>> {
        let rows = sqlx::query(
            r#"
            SELECT
                id, url, title, uploader, thumbnail, media_kind,
                format, quality, duration_secs, file_size_bytes,
                output_path, downloaded_at
            FROM download_history
            ORDER BY downloaded_at DESC, id DESC
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .iter()
            .map(|row| {
                let kind_raw: String = row.get("media_kind");
                let duration_raw: Option<i64> = row.get("duration_secs");
                let size_raw: Option<i64> = row.get("file_size_bytes");
                let output_path_raw: String = row.get("output_path");

                HistoryEntry {
                    id: row.get("id"),
                    url: row.get("url"),
                    title: row.get("title"),
                    uploader: row.get("uploader"),
                    thumbnail: row.get("thumbnail"),
                    media_kind: MediaKind::from_db(&kind_raw),
                    format: row.get("format"),
                    quality: row.get("quality"),
                    duration_secs: duration_raw.and_then(|d| u64::try_from(d).ok()),
                    file_size_bytes: size_raw.and_then(|s| u64::try_from(s).ok()),
                    output_path: PathBuf::from(output_path_raw),
                    downloaded_at: row.get("downloaded_at"),
                }
            })
            .collect())
    }

    async fn is_url_downloaded(&self, url: &str) -> Result<bool> {
        let row = sqlx::query("SELECT 1 FROM download_history WHERE url = ?1 LIMIT 1")
            .bind(url)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
    }

    async fn delete_history_item(&self, id: i64) -> Result<()> {
        sqlx::query("DELETE FROM download_history WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn clear_history(&self) -> Result<u64> {
        let res = sqlx::query("DELETE FROM download_history")
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    async fn import_legacy_json(&self, path: &Path) -> Result<usize> {
        if !path.exists() {
            return Ok(0);
        }
        let raw = tokio::fs::read_to_string(path).await?;
        let parsed: Vec<LegacyHistoryEntry> = match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(_) => return Ok(0),
        };
        let mut imported = 0usize;
        for item in parsed {
            if self.is_url_downloaded(&item.url).await? {
                continue;
            }
            let entry = HistoryEntry {
                id: 0,
                url: item.url.clone(),
                title: item.title.unwrap_or_else(|| item.url.clone()),
                uploader: None,
                thumbnail: item.thumbnail,
                media_kind: MediaKind::Audio,
                format: "mp3".to_string(),
                quality: "best".to_string(),
                duration_secs: None,
                file_size_bytes: None,
                output_path: PathBuf::new(),
                downloaded_at: item
                    .downloaded_at
                    .unwrap_or_else(|| chrono::Utc::now().to_rfc3339()),
            };
            self.record_completed(&entry).await?;
            imported += 1;
        }
        Ok(imported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::{VideoFormat, VideoQuality};

    #[tokio::test]
    async fn queue_and_history_lifecycle_works() {
        let storage = SqliteStorage::connect_in_memory().await.expect("in-memory db");

        let opts = DownloadOptions {
            media_kind: MediaKind::Video,
            format: DownloadFormat::Video(VideoFormat::Mp4),
            quality: DownloadQuality::Video(VideoQuality::P1080),
            embed_metadata: true,
            embed_thumbnail: true,
            embed_subtitles: true,
            output_dir: None,
        };

        let first = storage
            .insert_item(
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
                Some("Test Video"),
                Some("Test Channel"),
                None,
                Some(212),
                &opts,
            )
            .await
            .expect("insert");
        assert!(first.inserted_id.is_some());
        assert!(!first.skipped_duplicate);
        assert!(
            storage
                .is_url_queued("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
                .await
                .unwrap()
        );

        let dup = storage
            .insert_item(
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
                None,
                None,
                None,
                None,
                &opts,
            )
            .await
            .expect("dup insert");
        assert!(dup.skipped_duplicate);

        let id = first.inserted_id.unwrap();
        storage
            .update_status(id, QueueStatus::Downloading, None)
            .await
            .unwrap();
        let requeued = storage.requeue_interrupted().await.unwrap();
        assert_eq!(requeued, 1);

        let loaded = storage.get_item(id).await.unwrap().unwrap();
        assert_eq!(loaded.status, QueueStatus::Queued);
        assert_eq!(loaded.options.media_kind, MediaKind::Video);
        assert_eq!(loaded.title, "Test Video");
        assert_eq!(loaded.duration_secs, Some(212));

        let hist_entry = HistoryEntry {
            id: 0,
            url: loaded.url.clone(),
            title: loaded.title.clone(),
            uploader: loaded.uploader.clone(),
            thumbnail: None,
            media_kind: MediaKind::Video,
            format: "mp4".to_string(),
            quality: "1080p".to_string(),
            duration_secs: Some(212),
            file_size_bytes: Some(1024 * 1024),
            output_path: PathBuf::from("/tmp/test.mp4"),
            downloaded_at: chrono::Utc::now().to_rfc3339(),
        };
        storage.record_completed(&hist_entry).await.unwrap();
        assert!(storage.is_url_downloaded(&loaded.url).await.unwrap());
        assert_eq!(storage.list_history().await.unwrap().len(), 1);
    }
}
