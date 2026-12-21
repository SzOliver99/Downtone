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
    QueueItem, QueueStatus, ResolvedTrack, SearchSource, StorageStats,
};
use crate::core::resolver::{
    ExternalMusicResource, is_external_music_url, parse_external_music_url, search_music_catalog,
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
    /// Search YouTube or the Music catalog (or resolve a pasted URL) for the live header dropdown.
    SearchOnline {
        request_id: u64,
        source: SearchSource,
        query: String,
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

/// High-level phase of a background playlist/batch loading operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadingPhase {
    /// Fetching/expanding playlist or external music metadata (`yt-dlp --flat-playlist`, Spotify, etc.).
    FetchingPlaylist,
    /// Inserting resolved tracks into the download queue (with live `processed / total` progress).
    QueuingTracks { processed: usize, total: usize },
}

/// Snapshot of active background playlist/queue loading jobs shown in the top-right status pill.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueueLoadingState {
    pub active_jobs: usize,
    pub phase: Option<LoadingPhase>,
}

impl QueueLoadingState {
    pub fn is_loading(&self) -> bool {
        self.active_jobs > 0 && self.phase.is_some()
    }
}

fn summarize_loading_jobs(jobs: &HashMap<u64, LoadingPhase>) -> QueueLoadingState {
    if jobs.is_empty() {
        return QueueLoadingState::default();
    }

    let mut processed = 0usize;
    let mut total = 0usize;
    let mut has_queuing = false;

    for phase in jobs.values() {
        if let LoadingPhase::QueuingTracks {
            processed: p,
            total: t,
        } = phase
        {
            has_queuing = true;
            processed = processed.saturating_add(*p);
            total = total.saturating_add(*t);
        }
    }

    let phase = if has_queuing {
        Some(LoadingPhase::QueuingTracks { processed, total })
    } else {
        Some(LoadingPhase::FetchingPlaylist)
    };

    QueueLoadingState {
        active_jobs: jobs.len(),
        phase,
    }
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
    LoadingStateChanged(QueueLoadingState),
    PlaylistInspected {
        source_url: String,
        tracks: Vec<ResolvedTrack>,
    },
    PlaylistInspectFailed {
        source_url: String,
        error: String,
    },
    OnlineSearchResults {
        request_id: u64,
        source: SearchSource,
        query: String,
        results: Vec<ResolvedTrack>,
    },
    OnlineSearchFailed {
        request_id: u64,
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
    paused_partial_paths: Arc<Mutex<HashMap<i64, Vec<PathBuf>>>>,
    queue_generation: Arc<std::sync::atomic::AtomicU64>,
    loading_jobs: Arc<Mutex<HashMap<u64, LoadingPhase>>>,
    next_loading_job_id: Arc<std::sync::atomic::AtomicU64>,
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
            paused_partial_paths: Arc::new(Mutex::new(HashMap::new())),
            queue_generation: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            loading_jobs: Arc::new(Mutex::new(HashMap::new())),
            next_loading_job_id: Arc::new(std::sync::atomic::AtomicU64::new(1)),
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

    async fn begin_loading_job(&self, phase: LoadingPhase) -> u64 {
        let id = self
            .next_loading_job_id
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let snapshot = {
            let mut jobs = self.loading_jobs.lock().await;
            jobs.insert(id, phase);
            summarize_loading_jobs(&jobs)
        };
        self.emit(EngineEvent::LoadingStateChanged(snapshot)).await;
        id
    }

    async fn update_loading_job(&self, id: u64, phase: LoadingPhase) {
        let snapshot = {
            let mut jobs = self.loading_jobs.lock().await;
            if let Some(entry) = jobs.get_mut(&id) {
                *entry = phase;
            }
            summarize_loading_jobs(&jobs)
        };
        self.emit(EngineEvent::LoadingStateChanged(snapshot)).await;
    }

    async fn end_loading_job(&self, id: u64) {
        let snapshot = {
            let mut jobs = self.loading_jobs.lock().await;
            jobs.remove(&id);
            summarize_loading_jobs(&jobs)
        };
        self.emit(EngineEvent::LoadingStateChanged(snapshot)).await;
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
                self.handle_enqueue_tracks(tracks, options, start_immediately, false, None)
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
                self.handle_enqueue_tracks(tracks, options, start_immediately, false, None)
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
                let job_id = self.begin_loading_job(LoadingPhase::FetchingPlaylist).await;
                let cfg = self.config.read().await.clone();
                let inspect_res = self.engine.inspect_url(&url, &cfg).await;
                self.end_loading_job(job_id).await;
                match inspect_res {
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
            EngineCommand::SearchOnline {
                request_id,
                source,
                query,
            } => {
                let trimmed = query.trim().to_string();
                if trimmed.is_empty() || !source.is_online() {
                    self.emit(EngineEvent::OnlineSearchResults {
                        request_id,
                        source,
                        query: trimmed,
                        results: Vec::new(),
                    })
                    .await;
                    return;
                }
                let cfg = self.config.read().await.clone();
                // If user pasted a direct URL or Spotify URI into the search bar, resolve it directly
                let res = if (trimmed.starts_with("http://")
                    || trimmed.starts_with("https://")
                    || trimmed.starts_with("spotify:"))
                    && let Some(normalized) = self.normalizer.normalize(&trimmed)
                {
                    self.engine.inspect_url(&normalized, &cfg).await
                } else {
                    match source {
                        SearchSource::YouTube => {
                            self.engine.search_youtube(&trimmed, 8, &cfg).await
                        }
                        SearchSource::Music => search_music_catalog(&trimmed, 8, &cfg).await,
                        SearchSource::Local => Ok(Vec::new()),
                    }
                };
                match res {
                    Ok(results) => {
                        self.emit(EngineEvent::OnlineSearchResults {
                            request_id,
                            source,
                            query: trimmed,
                            results,
                        })
                        .await;
                    }
                    Err(err) => {
                        self.emit(EngineEvent::OnlineSearchFailed {
                            request_id,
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
                let clear_gen = self
                    .queue_generation
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                    + 1;
                {
                    let tasks = self.active_tasks.lock().await;
                    for ctrl in tasks.values() {
                        // Always cancel queued tasks waiting on the semaphore because
                        // clear_queue(false) deletes all non-active rows from SQLite.
                        // When include_active is true, also cancel actively running downloads.
                        if include_active || !ctrl.running {
                            ctrl.pause_requested
                                .store(false, std::sync::atomic::Ordering::SeqCst);
                            ctrl.cancel.cancel();
                        }
                    }
                }
                let paused_paths: Vec<PathBuf> = {
                    let mut map = self.paused_partial_paths.lock().await;
                    map.drain().flat_map(|(_, v)| v).collect()
                };
                if !paused_paths.is_empty() {
                    cleanup_cancelled_files(&paused_paths).await;
                }
                let _ = self.queue_repo.clear_queue(include_active).await;
                self.emit_queue_snapshot().await;
                self.emit_speed_snapshot().await;

                if include_active {
                    let this = Arc::clone(&self);
                    tokio::spawn(async move {
                        // Wait briefly for killed yt-dlp/ffmpeg processes to exit and release Windows file locks
                        for _ in 0..10 {
                            tokio::time::sleep(Duration::from_millis(150)).await;
                            if this.active_tasks.lock().await.is_empty() {
                                break;
                            }
                        }
                        if this
                            .queue_generation
                            .load(std::sync::atomic::Ordering::SeqCst)
                            != clear_gen
                            || !this.active_tasks.lock().await.is_empty()
                        {
                            return;
                        }
                        let dir = this.config.read().await.output_dir.clone();
                        cleanup_unfinished_files_in_dir(&dir).await;
                        let stats = compute_storage_stats(&dir).await;
                        this.emit(EngineEvent::StorageUpdated(stats)).await;
                    });
                }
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

        let enqueue_gen = self
            .queue_generation
            .load(std::sync::atomic::Ordering::SeqCst);

        // Auto-expand playlists, Spotify/Apple Music/Deezer albums & playlists, and Spotify short links
        let should_expand = url.contains("list=")
            || url.contains("/playlist")
            || matches!(
                parse_external_music_url(&url),
                Some(ref r) if r.is_collection() || matches!(r, ExternalMusicResource::SpotifyShortLink(_))
            );
        if should_expand {
            let job_id = self.begin_loading_job(LoadingPhase::FetchingPlaylist).await;
            let cfg = self.config.read().await.clone();
            match self.engine.inspect_url(&url, &cfg).await {
                Ok(tracks) if !tracks.is_empty() => {
                    if self
                        .queue_generation
                        .load(std::sync::atomic::Ordering::SeqCst)
                        != enqueue_gen
                    {
                        self.end_loading_job(job_id).await;
                        return;
                    }
                    self.handle_enqueue_tracks(
                        tracks,
                        options,
                        start_immediately,
                        force_redownload,
                        Some(job_id),
                    )
                    .await;
                    return;
                }
                Ok(_) => {
                    self.end_loading_job(job_id).await;
                }
                Err(err) => {
                    self.end_loading_job(job_id).await;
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
        self.handle_enqueue_tracks(
            vec![track],
            options,
            start_immediately,
            force_redownload,
            None,
        )
        .await;
    }

    async fn handle_enqueue_tracks(
        self: Arc<Self>,
        tracks: Vec<ResolvedTrack>,
        options: DownloadOptions,
        start_immediately: bool,
        force_redownload: bool,
        existing_job_id: Option<u64>,
    ) {
        let total = tracks.len();
        let job_id = match existing_job_id {
            Some(id) => {
                if total > 1 {
                    self.update_loading_job(
                        id,
                        LoadingPhase::QueuingTracks {
                            processed: 0,
                            total,
                        },
                    )
                    .await;
                }
                Some(id)
            }
            None if total > 1 => Some(
                self.begin_loading_job(LoadingPhase::QueuingTracks {
                    processed: 0,
                    total,
                })
                .await,
            ),
            None => None,
        };

        Arc::clone(&self)
            .handle_enqueue_tracks_inner(
                tracks,
                options,
                start_immediately,
                force_redownload,
                job_id,
            )
            .await;

        if let Some(id) = job_id {
            self.end_loading_job(id).await;
        }
    }

    async fn handle_enqueue_tracks_inner(
        self: Arc<Self>,
        tracks: Vec<ResolvedTrack>,
        options: DownloadOptions,
        start_immediately: bool,
        force_redownload: bool,
        loading_job_id: Option<u64>,
    ) {
        let enqueue_gen = self
            .queue_generation
            .load(std::sync::atomic::Ordering::SeqCst);
        let total = tracks.len();
        let mut added: Vec<(i64, bool)> = Vec::new();
        let mut skipped = 0usize;
        let mut last_progress_emit = Instant::now();

        for (idx, track) in tracks.into_iter().enumerate() {
            if self
                .queue_generation
                .load(std::sync::atomic::Ordering::SeqCst)
                != enqueue_gen
            {
                return;
            }
            if !force_redownload {
                if self
                    .history_repo
                    .is_url_downloaded(&track.url)
                    .await
                    .unwrap_or(false)
                {
                    skipped += 1;
                    if let Some(job_id) = loading_job_id
                        && total > 1
                        && (last_progress_emit.elapsed() >= Duration::from_millis(120)
                            || idx + 1 == total)
                    {
                        last_progress_emit = Instant::now();
                        self.update_loading_job(
                            job_id,
                            LoadingPhase::QueuingTracks {
                                processed: idx + 1,
                                total,
                            },
                        )
                        .await;
                    }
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

            if let Some(job_id) = loading_job_id
                && total > 1
                && (last_progress_emit.elapsed() >= Duration::from_millis(120) || idx + 1 == total)
            {
                last_progress_emit = Instant::now();
                self.update_loading_job(
                    job_id,
                    LoadingPhase::QueuingTracks {
                        processed: idx + 1,
                        total,
                    },
                )
                .await;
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
            if self
                .queue_generation
                .load(std::sync::atomic::Ordering::SeqCst)
                != enqueue_gen
            {
                break;
            }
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
                    this.finish_cancelled(id, &pause_requested, Vec::new()).await;
                    return;
                }
                permit = sem.acquire_owned() => match permit {
                    Ok(p) => p,
                    Err(_) => return,
                }
            };

            if cancel.is_cancelled() {
                this.finish_cancelled(id, &pause_requested, Vec::new())
                    .await;
                return;
            }

            // Re-verify the queue row still exists before starting work (guards against ClearQueue / RemoveItem)
            let mut current_item = match this.queue_repo.get_item(id).await {
                Ok(Some(fresh)) => fresh,
                _ => {
                    this.active_tasks.lock().await.remove(&id);
                    this.emit_speed_snapshot().await;
                    return;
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
            if current_item.title.trim().is_empty() || current_item.title == current_item.url {
                let _ = this
                    .queue_repo
                    .update_status(id, QueueStatus::Fetching, None)
                    .await;
                this.emit_queue_snapshot().await;

                let inspect_res = tokio::select! {
                    _ = cancel.cancelled() => {
                        this.finish_cancelled(id, &pause_requested, Vec::new()).await;
                        return;
                    }
                    res = this.engine.inspect_url(&current_item.url, &cfg) => res,
                };
                match inspect_res {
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
                this.finish_cancelled(id, &pause_requested, Vec::new())
                    .await;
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
                    this.paused_partial_paths.lock().await.remove(&id);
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
                Err(DownloadError::Cancelled(partial_paths)) => {
                    this.finish_cancelled(id, &pause_requested, partial_paths)
                        .await;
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

    async fn finish_cancelled(
        &self,
        id: i64,
        pause_requested: &std::sync::atomic::AtomicBool,
        partial_paths: Vec<PathBuf>,
    ) {
        self.active_tasks.lock().await.remove(&id);
        if pause_requested.load(std::sync::atomic::Ordering::SeqCst) {
            if !partial_paths.is_empty() {
                let mut map = self.paused_partial_paths.lock().await;
                let entry = map.entry(id).or_default();
                for p in partial_paths {
                    if !entry.contains(&p) {
                        entry.push(p);
                    }
                }
            }
            let _ = self
                .queue_repo
                .update_status(id, QueueStatus::Paused, None)
                .await;
        } else {
            let mut to_delete = self
                .paused_partial_paths
                .lock()
                .await
                .remove(&id)
                .unwrap_or_default();
            for p in partial_paths {
                if !to_delete.contains(&p) {
                    to_delete.push(p);
                }
            }
            if !to_delete.is_empty() {
                // Brief pause so Windows releases file handles after child process termination
                tokio::time::sleep(Duration::from_millis(120)).await;
                cleanup_cancelled_files(&to_delete).await;
                let dir = self.config.read().await.output_dir.clone();
                let stats = compute_storage_stats(&dir).await;
                self.emit(EngineEvent::StorageUpdated(stats)).await;
            }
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
        } else if let Some(paused_paths) = self.paused_partial_paths.lock().await.remove(&id) {
            cleanup_cancelled_files(&paused_paths).await;
            let dir = self.config.read().await.output_dir.clone();
            let stats = compute_storage_stats(&dir).await;
            self.emit(EngineEvent::StorageUpdated(stats)).await;
        }
        let _ = self.queue_repo.delete_item(id).await;
        self.emit_queue_snapshot().await;
        self.emit_speed_snapshot().await;
    }
}

/// Remove partial/temporary files left behind by a cancelled (non-paused) `yt-dlp` download.
pub async fn cleanup_cancelled_files(tracked_paths: &[PathBuf]) {
    let paths = tracked_paths.to_vec();
    let _ = tokio::task::spawn_blocking(move || cleanup_cancelled_files_sync(&paths)).await;
}

fn remove_file_with_retry(path: &Path) {
    for attempt in 0..10 {
        match std::fs::remove_file(path) {
            Ok(()) => return,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) if attempt < 9 => std::thread::sleep(Duration::from_millis(150)),
            Err(_) => return,
        }
    }
}

fn cleanup_cancelled_files_sync(tracked_paths: &[PathBuf]) {
    for path in tracked_paths {
        remove_file_with_retry(path);

        let Some(parent) = path.parent() else {
            continue;
        };
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(file_name);
        // Strip yt-dlp stream format suffix like `.f251` or `.f137` to catch sibling stream parts
        let base_stem = strip_yt_dlp_format_suffix(stem);

        let Ok(entries) = std::fs::read_dir(parent) else {
            continue;
        };
        for entry in entries.flatten() {
            let candidate = entry.path();
            let Some(name) = candidate.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let is_direct_sidecar = name.starts_with(file_name)
                && (name.ends_with(".part")
                    || name.ends_with(".ytdl")
                    || name.contains(".part-Frag"));
            let is_temp_sibling = name.starts_with(base_stem)
                && name.len() > base_stem.len()
                && name.as_bytes()[base_stem.len()] == b'.'
                && (name.ends_with(".part")
                    || name.ends_with(".ytdl")
                    || name.contains(".part-Frag")
                    || name.contains(".temp.")
                    || is_yt_dlp_stream_intermediate(name, base_stem)
                    || is_yt_dlp_sidecar(name)
                    || is_cancelled_media_output(name, base_stem));
            if is_direct_sidecar || is_temp_sibling {
                remove_file_with_retry(&candidate);
            }
        }
    }
}

fn is_yt_dlp_stream_intermediate(file_name: &str, base_stem: &str) -> bool {
    let Some(rest) = file_name.strip_prefix(base_stem) else {
        return false;
    };
    // Matches `<base_stem>.f137.mp4`, `<base_stem>.f251.webm`, etc.
    if let Some(after_f) = rest.strip_prefix(".f")
        && let Some((fmt_id, _ext)) = after_f.split_once('.')
    {
        return !fmt_id.is_empty()
            && fmt_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-');
    }
    false
}

fn strip_yt_dlp_format_suffix(stem: &str) -> &str {
    if let Some((prefix, suffix)) = stem.rsplit_once(".f")
        && !prefix.is_empty()
        && !suffix.is_empty()
        && suffix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return prefix;
    }
    stem
}

/// Recursively removes unfinished `yt-dlp` download artifacts (`.part`, `.part-Frag*`,
/// `.ytdl`, `.temp.*`, and intermediate `.f<id>.*` streams) from the download directory.
pub async fn cleanup_unfinished_files_in_dir(root: &Path) {
    let root = root.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || cleanup_unfinished_files_in_dir_sync(&root)).await;
}

fn is_cancelled_media_output(file_name: &str, base_stem: &str) -> bool {
    let Some(ext) = file_name
        .strip_prefix(base_stem)
        .and_then(|rest| rest.strip_prefix('.'))
    else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp3" | "m4a" | "flac" | "opus" | "wav" | "ogg" | "aac" | "mp4" | "mkv" | "webm" | "mov"
    )
}

fn is_yt_dlp_sidecar(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    lower.ends_with(".webp")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".png")
        || lower.ends_with(".vtt")
        || lower.ends_with(".srt")
        || lower.ends_with(".ass")
        || lower.ends_with(".lrc")
        || lower.ends_with(".info.json")
        || lower.ends_with(".live_chat.json")
        || lower.ends_with(".description")
}

fn cleanup_unfinished_files_in_dir_sync(root: &Path) {
    if !root.exists() {
        return;
    }
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<(PathBuf, String)> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file()
                && let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned)
            {
                files.push((path, name));
            }
        }

        let mut deleted_stems: Vec<String> = Vec::new();
        for (path, name) in &files {
            if is_unfinished_download_artifact(name) {
                if let Some(stem) = extract_artifact_base_stem(name) {
                    deleted_stems.push(stem);
                }
                remove_file_with_retry(path);
            }
        }

        if !deleted_stems.is_empty() {
            for (path, name) in &files {
                if !is_yt_dlp_sidecar(name) {
                    continue;
                }
                if deleted_stems.iter().any(|stem| {
                    name.starts_with(stem.as_str())
                        && name.len() > stem.len()
                        && name.as_bytes()[stem.len()] == b'.'
                }) {
                    remove_file_with_retry(path);
                }
            }
        }
    }
}

fn extract_artifact_base_stem(file_name: &str) -> Option<String> {
    let stripped = file_name
        .strip_suffix(".part")
        .or_else(|| file_name.strip_suffix(".ytdl"))
        .or_else(|| file_name.split_once(".part-Frag").map(|(p, _)| p))
        .unwrap_or(file_name);
    let stem = Path::new(stripped).file_stem().and_then(|s| s.to_str())?;
    let stem = stem.strip_suffix(".temp").unwrap_or(stem);
    let stem = strip_yt_dlp_format_suffix(stem);
    (!stem.is_empty()).then(|| stem.to_string())
}

fn is_unfinished_download_artifact(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    if lower.ends_with(".part")
        || lower.ends_with(".ytdl")
        || lower.contains(".part-frag")
        || lower.contains(".temp.")
        || lower.ends_with(".webp")
        || lower.ends_with(".vtt")
        || lower.ends_with(".info.json")
        || lower.ends_with(".live_chat.json")
    {
        return true;
    }
    // Match yt-dlp unmerged stream intermediates like `Title.f137.mp4` or `Title.f251.webm`
    if let Some((stem, ext)) = file_name.rsplit_once('.')
        && !ext.is_empty()
        && let Some((prefix, fmt_id)) = stem.rsplit_once(".f")
        && !prefix.is_empty()
        && !fmt_id.is_empty()
        && fmt_id.as_bytes()[0].is_ascii_digit()
        && fmt_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return true;
    }
    false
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarizes_concurrent_playlist_loading_jobs() {
        let mut jobs = HashMap::new();
        assert!(!summarize_loading_jobs(&jobs).is_loading());

        jobs.insert(1, LoadingPhase::FetchingPlaylist);
        let fetching = summarize_loading_jobs(&jobs);
        assert!(fetching.is_loading());
        assert_eq!(fetching.active_jobs, 1);
        assert_eq!(fetching.phase, Some(LoadingPhase::FetchingPlaylist));

        jobs.insert(
            2,
            LoadingPhase::QueuingTracks {
                processed: 120,
                total: 400,
            },
        );
        jobs.insert(
            3,
            LoadingPhase::QueuingTracks {
                processed: 30,
                total: 100,
            },
        );
        let queuing = summarize_loading_jobs(&jobs);
        assert!(queuing.is_loading());
        assert_eq!(queuing.active_jobs, 3);
        assert_eq!(
            queuing.phase,
            Some(LoadingPhase::QueuingTracks {
                processed: 150,
                total: 500,
            })
        );
    }

    #[test]
    fn cleans_up_cancelled_partial_files_without_touching_unrelated_files() {
        let dir =
            std::env::temp_dir().join(format!("downtone-cancel-cleanup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let target = dir.join("My Song.f251.webm");
        let half_mp3 = dir.join("My Song.mp3");
        let thumb_webp = dir.join("My Song.webp");
        let part = dir.join("My Song.f251.webm.part");
        let frag = dir.join("My Song.f251.webm.part-Frag3");
        let video_part = dir.join("My Song.f137.mp4.part");
        let ytdl = dir.join("My Song.f251.webm.ytdl");
        let unrelated = dir.join("Other Song.mp3");

        for f in [
            &target,
            &half_mp3,
            &thumb_webp,
            &part,
            &frag,
            &video_part,
            &ytdl,
            &unrelated,
        ] {
            std::fs::write(f, b"data").expect("write test file");
        }

        cleanup_cancelled_files_sync(std::slice::from_ref(&target));

        assert!(!target.exists());
        assert!(!half_mp3.exists());
        assert!(!thumb_webp.exists());
        assert!(!part.exists());
        assert!(!frag.exists());
        assert!(!video_part.exists());
        assert!(!ytdl.exists());
        assert!(unrelated.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sweeps_unfinished_download_artifacts_recursively() {
        let dir =
            std::env::temp_dir().join(format!("downtone-sweep-unfinished-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let audio_dir = dir.join("Audio");
        let video_dir = dir.join("Video");
        std::fs::create_dir_all(&audio_dir).expect("create audio dir");
        std::fs::create_dir_all(&video_dir).expect("create video dir");

        let finished_mp3 = audio_dir.join("Finished Track.mp3");
        let finished_mp4 = video_dir.join("Finished Video.mp4");
        let user_photo = video_dir.join("My Screenshot.jpg");
        let part = video_dir.join("Half Done.mp4.part");
        let part_thumb = video_dir.join("Half Done.jpg");
        let frag = video_dir.join("Half Done.f137.mp4.part-Frag12");
        let ytdl = audio_dir.join("Half Done.webm.ytdl");
        let webp = audio_dir.join("Orphan Thumb.webp");
        let vtt = video_dir.join("Half Done.en.vtt");
        let temp = video_dir.join("Muxing.temp.mp4");
        let stream_v = video_dir.join("Unmerged.f137.mp4");
        let stream_a = video_dir.join("Unmerged.f251.webm");

        for f in [
            &finished_mp3,
            &finished_mp4,
            &user_photo,
            &part,
            &part_thumb,
            &frag,
            &ytdl,
            &webp,
            &vtt,
            &temp,
            &stream_v,
            &stream_a,
        ] {
            std::fs::write(f, b"data").expect("write test file");
        }

        cleanup_unfinished_files_in_dir_sync(&dir);

        assert!(finished_mp3.exists());
        assert!(finished_mp4.exists());
        assert!(user_photo.exists());
        assert!(!part.exists());
        assert!(!part_thumb.exists());
        assert!(!frag.exists());
        assert!(!ytdl.exists());
        assert!(!webp.exists());
        assert!(!vtt.exists());
        assert!(!temp.exists());
        assert!(!stream_v.exists());
        assert!(!stream_a.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
