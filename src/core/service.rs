use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, RwLock, Semaphore, mpsc};
use tokio_util::sync::CancellationToken;

use crate::core::config::{AppConfig, ConfigStore};
use crate::core::engine::{DownloadError, MediaDownloader, MediaExtractor};
use crate::core::installer::{DependencyProvisioner, ExternalTool, ToolStatus};
use crate::core::models::{
    DefaultUrlNormalizer, DownloadOptions, HistoryEntry, MediaUrlNormalizer, ProgressUpdate,
    QueueItem, QueueStatus, ResolvedTrack, StorageStats,
};
use crate::core::resolver::{
    ExternalMusicResource, is_external_music_url, parse_external_music_url,
};
use crate::core::storage::{HistoryRepository, QueueRepository};
use crate::core::updater::{
    UpdateApplyOutcome, UpdateInfo, check_for_update, download_and_apply_update,
};

/// Wrapper for sensitive passwords that redacts its value in `Debug` output and zeroes memory on drop.
#[derive(Clone)]
pub struct SecretPassword(String);

impl SecretPassword {
    pub fn new(value: String) -> Self {
        Self(value)
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl Drop for SecretPassword {
    fn drop(&mut self) {
        // Best-effort clear password bytes when dropped
        unsafe {
            self.0.as_bytes_mut().fill(0);
        }
    }
}

/// Commands sent from the GPUI UI layer to the background Tokio orchestrator.
#[derive(Debug, Clone)]
pub enum EngineCommand {
    /// Load initial queue, history, tool statuses, and storage stats.
    Bootstrap,
    /// Enqueue a single URL (auto-expands playlists if it's a playlist URL).
    EnqueueUrl {
        raw_url: String,
        options: DownloadOptions,
        start_immediately: bool,
        force_redownload: bool,
    },
    /// Enqueue already-inspected tracks (e.g. selected items from Batch & Playlists page).
    EnqueueTracks {
        tracks: Vec<ResolvedTrack>,
        options: DownloadOptions,
        start_immediately: bool,
    },
    /// Enqueue a list of raw URLs/IDs in bulk.
    EnqueueBulkUrls {
        raw_block: String,
        options: DownloadOptions,
        start_immediately: bool,
    },
    /// Inspect a playlist or media URL without immediately downloading.
    InspectPlaylist {
        raw_url: String,
    },
    StartItem(i64),
    PauseItem(i64),
    RemoveItem(i64),
    StartAll,
    PauseAll,
    ClearQueue {
        include_active: bool,
    },
    DeleteHistoryItem(i64),
    ClearHistory,
    UpdateConfig(AppConfig),
    CheckTools,
    InstallTool {
        tool: ExternalTool,
        sudo_password: Option<SecretPassword>,
    },
    RefreshStorage,
    #[allow(dead_code)]
    CheckForUpdates,
    InstallAppUpdate(UpdateInfo),
}

/// Events emitted by the background orchestrator to the GPUI UI layer.
#[derive(Debug, Clone)]
pub enum EngineEvent {
    Bootstrapped {
        queue: Vec<QueueItem>,
        history: Vec<HistoryEntry>,
        tools: Vec<ToolStatus>,
        storage: StorageStats,
    },
    QueueUpdated(Vec<QueueItem>),
    HistoryUpdated(Vec<HistoryEntry>),
    Progress(ProgressUpdate),
    TotalSpeedChanged {
        active_count: usize,
        total_speed_bps: f64,
    },
    PlaylistInspected {
        source_url: String,
        tracks: Vec<ResolvedTrack>,
    },
    PlaylistInspectFailed {
        source_url: String,
        error: String,
    },
    ToolsChecked(Vec<ToolStatus>),
    ToolInstallResult {
        tool: ExternalTool,
        status: Result<ToolStatus, String>,
    },
    StorageUpdated(StorageStats),
    AppUpdateAvailable(UpdateInfo),
    AppUpdateReadyToRestart,
    AppUpdateOpenedPage(String),
    AppUpdateFailed(String),
    Notice {
        level: NoticeLevel,
        message: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeLevel {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
struct ActiveTaskControl {
    cancel: CancellationToken,
    pause_requested: Arc<std::sync::atomic::AtomicBool>,
    running: bool,
    speed_bps: f64,
}

/// Handle cloned into the GPUI UI layer to communicate with the background engine.
#[derive(Clone)]
pub struct OrchestratorHandle {
    cmd_tx: mpsc::UnboundedSender<EngineCommand>,
    event_rx: async_channel::Receiver<EngineEvent>,
}

impl OrchestratorHandle {
    pub fn send(&self, cmd: EngineCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn event_receiver(&self) -> async_channel::Receiver<EngineEvent> {
        self.event_rx.clone()
    }
}

/// Trait-generic download orchestrator coordinating concurrency, SQLite persistence,
/// yt-dlp execution, duplicate detection, and live speed aggregation.
pub struct DownloadOrchestrator<E, Q, H, P, C>
where
    E: MediaExtractor + MediaDownloader + 'static,
    Q: QueueRepository + 'static,
    H: HistoryRepository + 'static,
    P: DependencyProvisioner + 'static,
    C: ConfigStore + 'static,
{
    engine: Arc<E>,
    queue_repo: Arc<Q>,
    history_repo: Arc<H>,
    provisioner: Arc<P>,
    config_store: Arc<C>,
    config: Arc<RwLock<AppConfig>>,
    semaphore: Arc<RwLock<Arc<Semaphore>>>,
    active_tasks: Arc<Mutex<HashMap<i64, ActiveTaskControl>>>,
    event_tx: async_channel::Sender<EngineEvent>,
    normalizer: DefaultUrlNormalizer,
}

impl<E, Q, H, P, C> DownloadOrchestrator<E, Q, H, P, C>
where
    E: MediaExtractor + MediaDownloader + 'static,
    Q: QueueRepository + 'static,
    H: HistoryRepository + 'static,
    P: DependencyProvisioner + 'static,
    C: ConfigStore + 'static,
{
    pub fn spawn(
        runtime: &tokio::runtime::Handle,
        engine: Arc<E>,
        queue_repo: Arc<Q>,
        history_repo: Arc<H>,
        provisioner: Arc<P>,
        config_store: Arc<C>,
        initial_config: AppConfig,
    ) -> OrchestratorHandle {
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel();
        let (event_tx, event_rx) = async_channel::unbounded();

        let concurrency = initial_config.max_concurrent_downloads.clamp(1, 8);
        let orchestrator = Arc::new(Self {
            engine,
            queue_repo,
            history_repo,
            provisioner,
            config_store,
            config: Arc::new(RwLock::new(initial_config)),
            semaphore: Arc::new(RwLock::new(Arc::new(Semaphore::new(concurrency)))),
            active_tasks: Arc::new(Mutex::new(HashMap::new())),
            event_tx,
            normalizer: DefaultUrlNormalizer,
        });

        runtime.spawn(async move {
            while let Some(cmd) = cmd_rx.recv().await {
                let this = Arc::clone(&orchestrator);
                tokio::spawn(async move {
                    this.handle_command(cmd).await;
                });
            }
        });

        OrchestratorHandle { cmd_tx, event_rx }
    }

    async fn emit(&self, event: EngineEvent) {
        let _ = self.event_tx.send(event).await;
    }

    async fn emit_queue_snapshot(&self) {
        if let Ok(items) = self.queue_repo.list_queue().await {
            self.emit(EngineEvent::QueueUpdated(items)).await;
        }
    }

    async fn emit_history_snapshot(&self) {
        if let Ok(entries) = self.history_repo.list_history().await {
            self.emit(EngineEvent::HistoryUpdated(entries)).await;
        }
    }

    async fn emit_speed_snapshot(&self) {
        let tasks = self.active_tasks.lock().await;
        let active_count = tasks.values().filter(|t| t.running).count();
        let total_speed_bps: f64 = tasks.values().map(|t| t.speed_bps).sum();
        drop(tasks);
        self.emit(EngineEvent::TotalSpeedChanged {
            active_count,
            total_speed_bps,
        })
        .await;
    }

    async fn handle_command(self: Arc<Self>, cmd: EngineCommand) {
        match cmd {
            EngineCommand::Bootstrap => {
                let _ = self.queue_repo.requeue_interrupted().await;
                let legacy_path = AppConfig::default_data_dir().join("download_history.json");
                let _ = self.history_repo.import_legacy_json(&legacy_path).await;

                let cfg = self.config.read().await.clone();
                let queue = self.queue_repo.list_queue().await.unwrap_or_default();
                let history = self.history_repo.list_history().await.unwrap_or_default();
                let tools = self.provisioner.check_all(&cfg).await;
                let storage = compute_storage_stats(&cfg.output_dir).await;

                self.emit(EngineEvent::Bootstrapped {
                    queue,
                    history,
                    tools,
                    storage,
                })
                .await;
            }
            EngineCommand::EnqueueUrl {
                raw_url,
                options,
                start_immediately,
                force_redownload,
            } => {
                self.handle_enqueue_single(raw_url, options, start_immediately, force_redownload)
                    .await;
            }
            EngineCommand::EnqueueTracks {
                tracks,
                options,
                start_immediately,
            } => {
                self.handle_enqueue_tracks(tracks, options, start_immediately, false)
                    .await;
            }
            EngineCommand::EnqueueBulkUrls {
                raw_block,
                options,
                start_immediately,
            } => {
                let urls = self.normalizer.normalize_bulk(&raw_block);
                if urls.is_empty() {
                    self.emit(EngineEvent::Notice {
                        level: NoticeLevel::Warning,
                        message: "No valid URLs or YouTube IDs found.".to_string(),
                    })
                    .await;
                    return;
                }
                let tracks: Vec<ResolvedTrack> = urls
                    .into_iter()
                    .map(|url| ResolvedTrack {
                        title: url.clone(),
                        url,
                        uploader: None,
                        thumbnail: None,
                        duration_secs: None,
                        filesize_approx: None,
                    })
                    .collect();
                self.handle_enqueue_tracks(tracks, options, start_immediately, false)
                    .await;
            }
            EngineCommand::InspectPlaylist { raw_url } => {
                let Some(url) = self.normalizer.normalize(&raw_url) else {
                    self.emit(EngineEvent::PlaylistInspectFailed {
                        source_url: raw_url,
                        error: "Invalid URL or YouTube ID.".to_string(),
                    })
                    .await;
                    return;
                };
                let cfg = self.config.read().await.clone();
                match self.engine.inspect_url(&url, &cfg).await {
                    Ok(tracks) => {
                        self.emit(EngineEvent::PlaylistInspected {
                            source_url: url,
                            tracks,
                        })
                        .await;
                    }
                    Err(err) => {
                        self.emit(EngineEvent::PlaylistInspectFailed {
                            source_url: url,
                            error: err.to_string(),
                        })
                        .await;
                    }
                }
            }
            EngineCommand::StartItem(id) => {
                self.spawn_download_for_item_inner(id, true).await;
            }
            EngineCommand::PauseItem(id) => {
                self.pause_item(id).await;
            }
            EngineCommand::RemoveItem(id) => {
                self.remove_item(id).await;
            }
            EngineCommand::StartAll => {
                if let Ok(items) = self.queue_repo.list_queue().await {
                    let mut started_any = false;
                    for item in items {
                        if item.status.can_start() {
                            Arc::clone(&self)
                                .spawn_download_for_item_inner(item.id, false)
                                .await;
                            started_any = true;
                        }
                    }
                    if started_any {
                        self.emit_queue_snapshot().await;
                        self.emit_speed_snapshot().await;
                    }
                }
            }
            EngineCommand::PauseAll => {
                let ids: Vec<i64> = {
                    let tasks = self.active_tasks.lock().await;
                    tasks.keys().copied().collect()
                };
                for id in ids {
                    self.pause_item(id).await;
                }
            }
            EngineCommand::ClearQueue { include_active } => {
                if include_active {
                    let tasks = self.active_tasks.lock().await;
                    for ctrl in tasks.values() {
                        ctrl.pause_requested
                            .store(false, std::sync::atomic::Ordering::SeqCst);
                        ctrl.cancel.cancel();
                    }
                }
                let _ = self.queue_repo.clear_queue(include_active).await;
                self.emit_queue_snapshot().await;
                self.emit_speed_snapshot().await;
            }
            EngineCommand::DeleteHistoryItem(id) => {
                let _ = self.history_repo.delete_history_item(id).await;
                self.emit_history_snapshot().await;
            }
            EngineCommand::ClearHistory => {
                let _ = self.history_repo.clear_history().await;
                self.emit_history_snapshot().await;
            }
            EngineCommand::UpdateConfig(new_config) => {
                let clamped_concurrency = new_config.max_concurrent_downloads.clamp(1, 8);
                let mut sanitized = new_config;
                sanitized.max_concurrent_downloads = clamped_concurrency;

                if let Err(err) = self.config_store.save(&sanitized) {
                    self.emit(EngineEvent::Notice {
                        level: NoticeLevel::Error,
                        message: format!("Failed to save config: {err}"),
                    })
                    .await;
                    return;
                }

                let old_concurrency = self.config.read().await.max_concurrent_downloads;
                *self.config.write().await = sanitized.clone();
                if old_concurrency != clamped_concurrency {
                    *self.semaphore.write().await = Arc::new(Semaphore::new(clamped_concurrency));
                }

                let tools = self.provisioner.check_all(&sanitized).await;
                let storage = compute_storage_stats(&sanitized.output_dir).await;
                self.emit(EngineEvent::ToolsChecked(tools)).await;
                self.emit(EngineEvent::StorageUpdated(storage)).await;
            }
            EngineCommand::CheckTools => {
                let cfg = self.config.read().await.clone();
                let tools = self.provisioner.check_all(&cfg).await;
                self.emit(EngineEvent::ToolsChecked(tools)).await;
            }
            EngineCommand::InstallTool {
                tool,
                sudo_password,
            } => {
                let cfg = self.config.read().await.clone();
                let res = self
                    .provisioner
                    .install_or_update(tool, &cfg, sudo_password.as_ref().map(|p| p.expose()))
                    .await
                    .map_err(|e| e.to_string());
                drop(sudo_password);
                self.emit(EngineEvent::ToolInstallResult { tool, status: res })
                    .await;
                let tools = self.provisioner.check_all(&cfg).await;
                self.emit(EngineEvent::ToolsChecked(tools)).await;
            }
            EngineCommand::RefreshStorage => {
                let dir = self.config.read().await.output_dir.clone();
                let stats = compute_storage_stats(&dir).await;
                self.emit(EngineEvent::StorageUpdated(stats)).await;
            }
            EngineCommand::CheckForUpdates => {
                if let Ok(Some(info)) = check_for_update().await {
                    self.emit(EngineEvent::AppUpdateAvailable(info)).await;
                }
            }
            EngineCommand::InstallAppUpdate(info) => match download_and_apply_update(&info).await {
                Ok(UpdateApplyOutcome::RestartingViaUpdater) => {
                    self.emit(EngineEvent::AppUpdateReadyToRestart).await;
                }
                Ok(UpdateApplyOutcome::OpenedReleasePage) => {
                    self.emit(EngineEvent::AppUpdateOpenedPage(info.version))
                        .await;
                }
                Err(err) => {
                    self.emit(EngineEvent::AppUpdateFailed(err.to_string()))
                        .await;
                }
            },
        }
    }

    async fn handle_enqueue_single(
        self: Arc<Self>,
        raw_url: String,
        options: DownloadOptions,
        start_immediately: bool,
        force_redownload: bool,
    ) {
        let Some(url) = self.normalizer.normalize(&raw_url) else {
            self.emit(EngineEvent::Notice {
                level: NoticeLevel::Warning,
                message: "Invalid media URL or YouTube ID.".to_string(),
            })
            .await;
            return;
        };

        // Auto-expand playlists, Spotify/Apple Music/Deezer albums & playlists, and Spotify short links
        let should_expand = url.contains("list=")
            || url.contains("/playlist")
            || matches!(
                parse_external_music_url(&url),
                Some(ref r) if r.is_collection() || matches!(r, ExternalMusicResource::SpotifyShortLink(_))
            );
        if should_expand {
            let cfg = self.config.read().await.clone();
            match self.engine.inspect_url(&url, &cfg).await {
                Ok(tracks) if !tracks.is_empty() => {
                    self.handle_enqueue_tracks(
                        tracks,
                        options,
                        start_immediately,
                        force_redownload,
                    )
                    .await;
                    return;
                }
                Ok(_) => {}
                Err(err) => {
                    self.emit(EngineEvent::Notice {
                        level: NoticeLevel::Error,
                        message: format!("Playlist expansion failed: {err}"),
                    })
                    .await;
                    return;
                }
            }
        }

        let track = ResolvedTrack {
            url: url.clone(),
            title: url,
            uploader: None,
            thumbnail: None,
            duration_secs: None,
            filesize_approx: None,
        };
        self.handle_enqueue_tracks(vec![track], options, start_immediately, force_redownload)
            .await;
    }

    async fn handle_enqueue_tracks(
        self: Arc<Self>,
        tracks: Vec<ResolvedTrack>,
        options: DownloadOptions,
        start_immediately: bool,
        force_redownload: bool,
    ) {
        let mut added: Vec<(i64, bool)> = Vec::new();
        let mut skipped = 0usize;

        for track in tracks {
            if !force_redownload {
                if self
                    .history_repo
                    .is_url_downloaded(&track.url)
                    .await
                    .unwrap_or(false)
                {
                    skipped += 1;
                    continue;
                }
            }

            let has_title = !track.title.trim().is_empty() && track.title != track.url;
            let title_opt = has_title.then_some(track.title.as_str());

            match self
                .queue_repo
                .insert_item(
                    &track.url,
                    title_opt,
                    track.uploader.as_deref(),
                    track.thumbnail.as_deref(),
                    track.duration_secs,
                    &options,
                )
                .await
            {
                Ok(outcome) => {
                    if let Some(id) = outcome.inserted_id {
                        added.push((id, !has_title));
                    } else if outcome.skipped_duplicate {
                        skipped += 1;
                    }
                }
                Err(err) => {
                    self.emit(EngineEvent::Notice {
                        level: NoticeLevel::Error,
                        message: format!("Failed to queue item: {err}"),
                    })
                    .await;
                }
            }
        }

        if !added.is_empty() {
            let msg = if added.len() == 1 {
                "Added 1 item to queue.".to_string()
            } else {
                format!("Added {} items to queue.", added.len())
            };
            self.emit(EngineEvent::Notice {
                level: NoticeLevel::Success,
                message: msg,
            })
            .await;
        }
        if skipped > 0 {
            self.emit(EngineEvent::Notice {
                level: NoticeLevel::Info,
                message: format!(
                    "Skipped {skipped} duplicate item(s) already in queue or library."
                ),
            })
            .await;
        }

        // Batch-spawn workers without flooding 400 intermediate QueueUpdated snapshots
        for (id, needs_metadata) in added {
            if start_immediately {
                Arc::clone(&self)
                    .spawn_download_for_item_inner(id, false)
                    .await;
            } else if needs_metadata {
                // Only hydrate items that have no title yet (never playlist tracks that already have titles)
                let this = Arc::clone(&self);
                tokio::spawn(async move {
                    this.hydrate_metadata_only(id).await;
                });
            }
        }

        self.emit_queue_snapshot().await;
        self.emit_speed_snapshot().await;
    }

    async fn hydrate_metadata_only(&self, id: i64) {
        let Ok(Some(item)) = self.queue_repo.get_item(id).await else {
            return;
        };
        if !item.title.trim().is_empty() && item.title != item.url {
            return;
        }
        let cfg = self.config.read().await.clone();
        if let Ok(tracks) = self.engine.inspect_url(&item.url, &cfg).await
            && let Some(first) = tracks.into_iter().next()
        {
            let _ = self
                .queue_repo
                .update_metadata(
                    id,
                    &first.title,
                    first.uploader.as_deref(),
                    first.thumbnail.as_deref(),
                    first.duration_secs,
                )
                .await;
            self.emit_queue_snapshot().await;
        }
    }

    async fn spawn_download_for_item_inner(self: Arc<Self>, id: i64, emit_snapshot: bool) {
        // Avoid spawning duplicates for an already scheduled/running item
        {
            let tasks = self.active_tasks.lock().await;
            if tasks.contains_key(&id) {
                return;
            }
        }

        let Ok(Some(item)) = self.queue_repo.get_item(id).await else {
            return;
        };

        let cancel = CancellationToken::new();
        let pause_requested = Arc::new(std::sync::atomic::AtomicBool::new(false));
        {
            let mut tasks = self.active_tasks.lock().await;
            tasks.insert(
                id,
                ActiveTaskControl {
                    cancel: cancel.clone(),
                    pause_requested: Arc::clone(&pause_requested),
                    running: false,
                    speed_bps: 0.0,
                },
            );
        }

        if item.status != QueueStatus::Queued {
            let _ = self
                .queue_repo
                .update_status(id, QueueStatus::Queued, None)
                .await;
        }
        if emit_snapshot {
            self.emit_queue_snapshot().await;
        }

        let this = Arc::clone(&self);
        tokio::spawn(async move {
            let sem = this.semaphore.read().await.clone();
            let _permit = tokio::select! {
                _ = cancel.cancelled() => {
                    this.finish_cancelled(id, &pause_requested).await;
                    return;
                }
                permit = sem.acquire_owned() => match permit {
                    Ok(p) => p,
                    Err(_) => return,
                }
            };

            {
                let mut tasks = this.active_tasks.lock().await;
                if let Some(ctrl) = tasks.get_mut(&id) {
                    ctrl.running = true;
                }
            }
            this.emit_speed_snapshot().await;

            let cfg = this.config.read().await.clone();

            // 1. Hydrate metadata if missing
            let mut current_item = item;
            if current_item.title.trim().is_empty() || current_item.title == current_item.url {
                let _ = this
                    .queue_repo
                    .update_status(id, QueueStatus::Fetching, None)
                    .await;
                this.emit_queue_snapshot().await;

                match this.engine.inspect_url(&current_item.url, &cfg).await {
                    Ok(tracks) => {
                        if let Some(meta) = tracks.into_iter().next() {
                            let _ = this
                                .queue_repo
                                .update_metadata(
                                    id,
                                    &meta.title,
                                    meta.uploader.as_deref(),
                                    meta.thumbnail.as_deref(),
                                    meta.duration_secs,
                                )
                                .await;
                            current_item.title = meta.title;
                            current_item.uploader = meta.uploader;
                            current_item.thumbnail = meta.thumbnail;
                            current_item.duration_secs = meta.duration_secs;
                        }
                    }
                    Err(err) if is_external_music_url(&current_item.url) => {
                        this.active_tasks.lock().await.remove(&id);
                        let err_msg = err.to_string();
                        let _ = this
                            .queue_repo
                            .update_status(id, QueueStatus::Failed, Some(&err_msg))
                            .await;
                        this.emit_queue_snapshot().await;
                        this.emit_speed_snapshot().await;
                        this.emit(EngineEvent::Notice {
                            level: NoticeLevel::Error,
                            message: format!(
                                "Failed ({}): {err_msg}",
                                current_item.display_title()
                            ),
                        })
                        .await;
                        return;
                    }
                    Err(_) => {}
                }
            }

            if cancel.is_cancelled() {
                this.finish_cancelled(id, &pause_requested).await;
                return;
            }

            // 2. Start actual download
            let _ = this
                .queue_repo
                .update_status(id, QueueStatus::Downloading, None)
                .await;
            this.emit_queue_snapshot().await;

            let target_dir = cfg.resolve_target_dir(&current_item.options);
            let event_tx = this.event_tx.clone();
            let active_tasks = Arc::clone(&this.active_tasks);
            let last_emit = Arc::new(std::sync::Mutex::new(None::<Instant>));

            let on_progress = Arc::new(move |update: ProgressUpdate| {
                let important = update.status == QueueStatus::Processing || update.percent >= 100.0;
                if !important {
                    let mut guard = last_emit.lock().unwrap();
                    let now = Instant::now();
                    if let Some(prev) = *guard
                        && now.duration_since(prev) < Duration::from_millis(120)
                    {
                        return;
                    }
                    *guard = Some(now);
                }

                let event_tx = event_tx.clone();
                let active_tasks = Arc::clone(&active_tasks);
                let speed = update.speed_bps.unwrap_or(0.0);
                let item_id = update.item_id;
                tokio::spawn(async move {
                    let (active_count, total_speed_bps) = {
                        let mut map = active_tasks.lock().await;
                        if let Some(ctrl) = map.get_mut(&item_id) {
                            ctrl.speed_bps = speed;
                        }
                        let count = map.values().filter(|c| c.running).count();
                        let sum: f64 = map.values().map(|c| c.speed_bps).sum();
                        (count, sum)
                    };
                    let _ = event_tx.send(EngineEvent::Progress(update)).await;
                    let _ = event_tx
                        .send(EngineEvent::TotalSpeedChanged {
                            active_count,
                            total_speed_bps,
                        })
                        .await;
                });
            });

            match this
                .engine
                .download(
                    &current_item,
                    &target_dir,
                    &cfg,
                    cancel.clone(),
                    on_progress,
                )
                .await
            {
                Ok(artifact) => {
                    this.active_tasks.lock().await.remove(&id);
                    let _ = this
                        .queue_repo
                        .update_output_info(id, &artifact.output_path, artifact.file_size_bytes)
                        .await;

                    let display_title = if current_item.title.trim().is_empty() {
                        artifact
                            .output_path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or(&current_item.url)
                            .to_string()
                    } else {
                        current_item.title.clone()
                    };

                    let history_entry = HistoryEntry {
                        id: 0,
                        url: current_item.url.clone(),
                        title: display_title.clone(),
                        uploader: current_item.uploader.clone(),
                        thumbnail: current_item.thumbnail.clone(),
                        media_kind: current_item.options.media_kind,
                        format: current_item.options.format.as_str().to_string(),
                        quality: current_item.options.quality.as_str().to_string(),
                        duration_secs: current_item.duration_secs,
                        file_size_bytes: artifact.file_size_bytes,
                        output_path: artifact.output_path,
                        downloaded_at: chrono::Utc::now().to_rfc3339(),
                    };
                    let _ = this.history_repo.record_completed(&history_entry).await;
                    // Remove completed item from active queue (it now lives in Library)
                    let _ = this.queue_repo.delete_item(id).await;

                    this.emit_queue_snapshot().await;
                    this.emit_history_snapshot().await;
                    this.emit_speed_snapshot().await;
                    let stats = compute_storage_stats(&cfg.output_dir).await;
                    this.emit(EngineEvent::StorageUpdated(stats)).await;
                    this.emit(EngineEvent::Notice {
                        level: NoticeLevel::Success,
                        message: format!("Finished: {display_title}"),
                    })
                    .await;
                }
                Err(DownloadError::Cancelled) => {
                    this.finish_cancelled(id, &pause_requested).await;
                }
                Err(err) => {
                    this.active_tasks.lock().await.remove(&id);
                    let err_msg = err.to_string();
                    let _ = this
                        .queue_repo
                        .update_status(id, QueueStatus::Failed, Some(&err_msg))
                        .await;
                    this.emit_queue_snapshot().await;
                    this.emit_speed_snapshot().await;
                    this.emit(EngineEvent::Notice {
                        level: NoticeLevel::Error,
                        message: format!("Failed ({}): {err_msg}", current_item.display_title()),
                    })
                    .await;
                }
            }
        });
    }

    async fn finish_cancelled(&self, id: i64, pause_requested: &std::sync::atomic::AtomicBool) {
        self.active_tasks.lock().await.remove(&id);
        if pause_requested.load(std::sync::atomic::Ordering::SeqCst) {
            let _ = self
                .queue_repo
                .update_status(id, QueueStatus::Paused, None)
                .await;
        }
        self.emit_queue_snapshot().await;
        self.emit_speed_snapshot().await;
    }

    async fn pause_item(&self, id: i64) {
        let maybe_ctrl = self.active_tasks.lock().await.get(&id).cloned();
        if let Some(ctrl) = maybe_ctrl {
            ctrl.pause_requested
                .store(true, std::sync::atomic::Ordering::SeqCst);
            ctrl.cancel.cancel();
        } else {
            let _ = self
                .queue_repo
                .update_status(id, QueueStatus::Paused, None)
                .await;
            self.emit_queue_snapshot().await;
        }
    }

    async fn remove_item(&self, id: i64) {
        let maybe_ctrl = self.active_tasks.lock().await.remove(&id);
        if let Some(ctrl) = maybe_ctrl {
            ctrl.pause_requested
                .store(false, std::sync::atomic::Ordering::SeqCst);
            ctrl.cancel.cancel();
        }
        let _ = self.queue_repo.delete_item(id).await;
        self.emit_queue_snapshot().await;
        self.emit_speed_snapshot().await;
    }
}

/// Recursively computes local storage usage across the configured download directory.
pub async fn compute_storage_stats(root: &Path) -> StorageStats {
    let root = root.to_path_buf();
    tokio::task::spawn_blocking(move || scan_dir_stats(&root))
        .await
        .unwrap_or_default()
}

fn scan_dir_stats(root: &Path) -> StorageStats {
    let mut stats = StorageStats::default();
    if !root.exists() {
        return stats;
    }
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                stats.total_bytes = stats.total_bytes.saturating_add(meta.len());
                stats.file_count += 1;
                if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                    match ext.to_ascii_lowercase().as_str() {
                        "mp3" | "m4a" | "flac" | "opus" | "wav" | "ogg" => stats.audio_count += 1,
                        "mp4" | "mkv" | "webm" | "mov" | "avi" => stats.video_count += 1,
                        _ => {}
                    }
                }
            }
        }
    }
    stats
}
