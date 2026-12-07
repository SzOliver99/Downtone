use gpui_kit::{
    component::{
        Sizable, WindowExt,
        button::{Button, ButtonVariants},
        notification::Notification,
    },
    *,
};
use rust_i18n::set_locale;
use std::collections::HashSet;

use crate::core::config::{AppConfig, Locale, ThemePreference};
use crate::core::installer::{ExternalTool, ToolStatus};
use crate::core::models::{
    AudioFormat, AudioQuality, DownloadFormat, DownloadOptions, DownloadQuality, HistoryEntry,
    MediaKind, QueueItem, QueueStatus, ResolvedTrack, StorageStats, VideoFormat, VideoQuality,
};
use crate::core::service::{
    EngineCommand, EngineEvent, NoticeLevel, OrchestratorHandle, SecretPassword,
};
use crate::core::updater::UpdateInfo;
use crate::ui::theme::apply_theme;

/// Active navigation view inside the cURLFetch-inspired sidebar shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppRoute {
    Dashboard,
    Library,
    BatchImport,
    Settings,
}

/// Filter pills on the Library page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibraryFilter {
    #[default]
    All,
    Audio,
    Video,
}

/// Playlist inspection state displayed on the Batch & Playlists page.
#[derive(Debug, Clone, Default)]
pub struct PlaylistPreviewState {
    pub loading: bool,
    pub source_url: String,
    pub tracks: Vec<ResolvedTrack>,
    pub selected_urls: HashSet<String>,
    pub error: Option<String>,
}

/// Central GPUI state store synchronized with the background [`DownloadOrchestrator`].
pub struct AppStore {
    pub orchestrator: OrchestratorHandle,
    pub route: AppRoute,
    pub route_transition_seq: u64,
    pub sidebar_collapsed: bool,
    pub search_query: String,
    pub library_filter: LibraryFilter,

    pub config: AppConfig,
    pub draft_config: AppConfig,

    pub queue: Vec<QueueItem>,
    pub history: Vec<HistoryEntry>,
    pub tools: Vec<ToolStatus>,
    pub installing_tools: HashSet<ExternalTool>,
    pub restart_required_tools: HashSet<ExternalTool>,
    pub storage: StorageStats,

    pub active_download_count: usize,
    pub total_speed_bps: f64,

    pub batch_preset: DownloadOptions,
    pub playlist_preview: PlaylistPreviewState,

    /// Available app update discovered from GitHub Releases (release builds only on startup).
    pub available_update: Option<UpdateInfo>,
    pub pending_update_notification: Option<UpdateInfo>,
    pub updating_app: bool,
    pub should_quit_for_update: bool,

    /// Pending toast notifications to be flushed during window render.
    pub pending_notices: Vec<(NoticeLevel, String)>,
}

impl AppStore {
    pub fn new(
        orchestrator: OrchestratorHandle,
        initial_config: AppConfig,
        cx: &mut Context<Self>,
    ) -> Self {
        set_locale(initial_config.locale.code());
        let batch_preset = initial_config.default_options_for(initial_config.default_media_kind);

        let rx = orchestrator.event_receiver();
        cx.spawn(async move |weak_store, cx| {
            while let Ok(first_event) = rx.recv().await {
                // Coalesce any immediately queued background events into a single UI notify
                let mut batch = vec![first_event];
                while let Ok(next_event) = rx.try_recv() {
                    batch.push(next_event);
                    if batch.len() >= 128 {
                        break;
                    }
                }
                let updated = weak_store.update(cx, |store, cx| {
                    for event in batch {
                        store.apply_engine_event(event, cx);
                    }
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();

        orchestrator.send(EngineCommand::Bootstrap);
        #[cfg(not(debug_assertions))]
        orchestrator.send(EngineCommand::CheckForUpdates);

        Self {
            orchestrator,
            route: AppRoute::Dashboard,
            route_transition_seq: 0,
            sidebar_collapsed: false,
            search_query: String::new(),
            library_filter: LibraryFilter::All,
            draft_config: initial_config.clone(),
            config: initial_config,
            queue: Vec::new(),
            history: Vec::new(),
            tools: Vec::new(),
            installing_tools: HashSet::new(),
            restart_required_tools: HashSet::new(),
            storage: StorageStats::default(),
            active_download_count: 0,
            total_speed_bps: 0.0,
            batch_preset,
            playlist_preview: PlaylistPreviewState::default(),
            available_update: None,
            pending_update_notification: None,
            updating_app: false,
            should_quit_for_update: false,
            pending_notices: Vec::new(),
        }
    }

    pub fn flush_notifications(
        &mut self,
        store_entity: &Entity<Self>,
        window: &mut Window,
        cx: &mut App,
    ) {
        for (level, msg) in self.pending_notices.drain(..) {
            let note = match level {
                NoticeLevel::Info => Notification::info(msg),
                NoticeLevel::Success => Notification::success(msg),
                NoticeLevel::Warning => Notification::warning(msg),
                NoticeLevel::Error => Notification::error(msg),
            };
            window.push_notification(note, cx);
        }

        if let Some(info) = self.pending_update_notification.take() {
            let title =
                rust_i18n::t!("update.available_title", version = &info.version).to_string();
            let desc = rust_i18n::t!("update.available_desc").to_string();
            let btn_label = rust_i18n::t!("update.action_btn").to_string();

            let click_store = store_entity.clone();
            let btn_store = store_entity.clone();
            let note = Notification::info(desc)
                .title(title)
                .autohide(false)
                .on_click(move |_ev, window, cx| {
                    click_store.update(cx, |s, cx| s.install_available_update(window, cx));
                })
                .action(move |_this, _window, cx| {
                    let store = btn_store.clone();
                    Button::new("update-now-notification-btn")
                        .primary()
                        .small()
                        .label(btn_label.clone())
                        .on_click(cx.listener(move |notification, _ev, window, cx| {
                            notification.dismiss(window, cx);
                            store.update(cx, |s, cx| s.install_available_update(window, cx));
                        }))
                });
            window.push_notification(note, cx);
        }
    }

    pub fn install_available_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.updating_app {
            return;
        }
        let Some(info) = self.available_update.clone() else {
            return;
        };
        self.updating_app = true;
        window.push_notification(
            Notification::info(
                rust_i18n::t!("update.downloading", version = &info.version).to_string(),
            ),
            cx,
        );
        self.orchestrator
            .send(EngineCommand::InstallAppUpdate(info));
        cx.notify();
    }

    fn apply_engine_event(&mut self, event: EngineEvent, _cx: &mut Context<Self>) {
        match event {
            EngineEvent::Bootstrapped {
                queue,
                history,
                tools,
                storage,
            } => {
                self.queue = queue;
                self.history = history;
                self.tools = tools;
                self.storage = storage;
            }
            EngineEvent::QueueUpdated(new_items) => {
                // Preserve live in-memory progress fields for items still active in the queue
                let prev_progress: std::collections::HashMap<
                    i64,
                    (f32, u64, Option<u64>, Option<f64>, Option<u64>),
                > = self
                    .queue
                    .iter()
                    .map(|q| {
                        (
                            q.id,
                            (
                                q.percent,
                                q.downloaded_bytes,
                                q.total_bytes,
                                q.speed_bps,
                                q.eta_secs,
                            ),
                        )
                    })
                    .collect();

                self.queue = new_items
                    .into_iter()
                    .map(|mut item| {
                        if let Some((pct, dl, total, spd, eta)) = prev_progress.get(&item.id)
                            && matches!(
                                item.status,
                                QueueStatus::Downloading
                                    | QueueStatus::Processing
                                    | QueueStatus::Paused
                            )
                        {
                            item.percent = *pct;
                            item.downloaded_bytes = *dl;
                            if item.total_bytes.is_none() {
                                item.total_bytes = *total;
                            }
                            if item.status != QueueStatus::Paused {
                                item.speed_bps = *spd;
                                item.eta_secs = *eta;
                            }
                        }
                        item
                    })
                    .collect();
            }
            EngineEvent::HistoryUpdated(entries) => {
                self.history = entries;
            }
            EngineEvent::Progress(update) => {
                if let Some(item) = self.queue.iter_mut().find(|q| q.id == update.item_id) {
                    item.percent = update.percent;
                    item.downloaded_bytes = update.downloaded_bytes;
                    if update.total_bytes.is_some() {
                        item.total_bytes = update.total_bytes;
                    }
                    item.speed_bps = update.speed_bps;
                    item.eta_secs = update.eta_secs;
                    item.status = update.status;
                }
            }
            EngineEvent::TotalSpeedChanged {
                active_count,
                total_speed_bps,
            } => {
                self.active_download_count = active_count;
                self.total_speed_bps = total_speed_bps;
            }
            EngineEvent::PlaylistInspected { source_url, tracks } => {
                self.playlist_preview.loading = false;
                self.playlist_preview.source_url = source_url;
                self.playlist_preview.error = None;
                self.playlist_preview.selected_urls =
                    tracks.iter().map(|t| t.url.clone()).collect();
                let count = tracks.len();
                self.playlist_preview.tracks = tracks;
                if count == 0 {
                    self.pending_notices.push((
                        NoticeLevel::Warning,
                        rust_i18n::t!("toast.playlist_empty").to_string(),
                    ));
                } else {
                    self.pending_notices.push((
                        NoticeLevel::Success,
                        rust_i18n::t!("toast.playlist_loaded", count = count).to_string(),
                    ));
                }
            }
            EngineEvent::PlaylistInspectFailed { source_url, error } => {
                self.playlist_preview.loading = false;
                self.playlist_preview.source_url = source_url;
                self.playlist_preview.error = Some(error.clone());
                self.pending_notices.push((NoticeLevel::Error, error));
            }
            EngineEvent::ToolsChecked(statuses) => {
                for st in &statuses {
                    if st.installed {
                        self.restart_required_tools.remove(&st.tool);
                    }
                }
                self.tools = statuses;
            }
            EngineEvent::ToolInstallResult { tool, status } => {
                self.installing_tools.remove(&tool);
                match status {
                    Ok(st) if st.installed => {
                        self.restart_required_tools.remove(&tool);
                        self.pending_notices.push((
                            NoticeLevel::Success,
                            rust_i18n::t!("toast.tool_installed", tool = tool.display_name())
                                .to_string(),
                        ));
                    }
                    Ok(_) => {
                        self.restart_required_tools.insert(tool);
                        self.pending_notices.push((
                            NoticeLevel::Warning,
                            rust_i18n::t!(
                                "toast.tool_restart_required",
                                tool = tool.display_name()
                            )
                            .to_string(),
                        ));
                    }
                    Err(err) => {
                        self.pending_notices.push((
                            NoticeLevel::Error,
                            rust_i18n::t!(
                                "toast.tool_failed",
                                tool = tool.display_name(),
                                error = err
                            )
                            .to_string(),
                        ));
                    }
                }
            }
            EngineEvent::StorageUpdated(stats) => {
                self.storage = stats;
            }
            EngineEvent::AppUpdateAvailable(info) => {
                self.available_update = Some(info.clone());
                self.pending_update_notification = Some(info);
            }
            EngineEvent::AppUpdateReadyToRestart => {
                self.should_quit_for_update = true;
            }
            EngineEvent::AppUpdateOpenedPage(version) => {
                self.updating_app = false;
                self.pending_notices.push((
                    NoticeLevel::Info,
                    rust_i18n::t!("update.opened_page", version = version).to_string(),
                ));
            }
            EngineEvent::AppUpdateFailed(err) => {
                self.updating_app = false;
                self.pending_notices.push((
                    NoticeLevel::Error,
                    rust_i18n::t!("update.failed", error = err).to_string(),
                ));
            }
            EngineEvent::Notice { level, message } => {
                self.pending_notices.push((level, message));
            }
        }
    }

    // --- UI actions ---

    pub fn set_route(&mut self, route: AppRoute, cx: &mut Context<Self>) {
        if self.route == route {
            return;
        }
        let leaving_settings = self.route == AppRoute::Settings && route != AppRoute::Settings;
        self.route = route;
        self.route_transition_seq = self.route_transition_seq.wrapping_add(1);
        if route == AppRoute::Settings {
            self.draft_config = self.config.clone();
        } else {
            if leaving_settings {
                set_locale(self.config.locale.code());
                if self.draft_config.theme != self.config.theme {
                    apply_theme(self.config.theme, None, cx);
                }
                if self.draft_config.animations_enabled != self.config.animations_enabled {
                    cx.set_reduce_motion(!self.config.animations_enabled);
                }
            }
            if route == AppRoute::Library {
                self.orchestrator.send(EngineCommand::RefreshStorage);
            }
        }
        cx.notify();
    }

    pub fn preview_locale(&mut self, locale: Locale, cx: &mut Context<Self>) {
        self.draft_config.locale = locale;
        set_locale(locale.code());
        cx.notify();
    }

    pub fn preview_theme(
        &mut self,
        theme: ThemePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.draft_config.theme = theme;
        apply_theme(theme, Some(window), cx);
        cx.notify();
    }

    pub fn preview_animations(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.draft_config.animations_enabled = enabled;
        cx.set_reduce_motion(!enabled);
        cx.notify();
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
        cx.notify();
    }

    pub fn set_search_query(&mut self, query: String, cx: &mut Context<Self>) {
        self.search_query = query;
        cx.notify();
    }

    pub fn set_library_filter(&mut self, filter: LibraryFilter, cx: &mut Context<Self>) {
        self.library_filter = filter;
        cx.notify();
    }

    pub fn enqueue_single(
        &mut self,
        raw_url: String,
        options: DownloadOptions,
        start_immediately: bool,
        force_redownload: bool,
    ) {
        self.orchestrator.send(EngineCommand::EnqueueUrl {
            raw_url,
            options,
            start_immediately,
            force_redownload,
        });
    }

    pub fn inspect_playlist(&mut self, raw_url: String, cx: &mut Context<Self>) {
        self.playlist_preview.loading = true;
        self.playlist_preview.error = None;
        self.playlist_preview.tracks.clear();
        self.playlist_preview.selected_urls.clear();
        self.orchestrator
            .send(EngineCommand::InspectPlaylist { raw_url });
        cx.notify();
    }

    pub fn toggle_playlist_track(&mut self, url: &str, cx: &mut Context<Self>) {
        if self.playlist_preview.selected_urls.contains(url) {
            self.playlist_preview.selected_urls.remove(url);
        } else {
            self.playlist_preview.selected_urls.insert(url.to_string());
        }
        cx.notify();
    }

    pub fn select_all_playlist_tracks(&mut self, select: bool, cx: &mut Context<Self>) {
        if select {
            self.playlist_preview.selected_urls = self
                .playlist_preview
                .tracks
                .iter()
                .map(|t| t.url.clone())
                .collect();
        } else {
            self.playlist_preview.selected_urls.clear();
        }
        cx.notify();
    }

    pub fn queue_selected_playlist_tracks(&mut self, cx: &mut Context<Self>) {
        let selected: Vec<ResolvedTrack> = self
            .playlist_preview
            .tracks
            .iter()
            .filter(|t| self.playlist_preview.selected_urls.contains(&t.url))
            .cloned()
            .collect();
        if selected.is_empty() {
            return;
        }
        self.orchestrator.send(EngineCommand::EnqueueTracks {
            tracks: selected,
            options: self.batch_preset.clone(),
            start_immediately: self.config.auto_start_downloads,
        });
        if self.route != AppRoute::Dashboard {
            self.route = AppRoute::Dashboard;
            self.route_transition_seq = self.route_transition_seq.wrapping_add(1);
        }
        cx.notify();
    }

    pub fn queue_bulk_urls(&mut self, raw_block: String, cx: &mut Context<Self>) {
        if raw_block.trim().is_empty() {
            return;
        }
        self.orchestrator.send(EngineCommand::EnqueueBulkUrls {
            raw_block,
            options: self.batch_preset.clone(),
            start_immediately: self.config.auto_start_downloads,
        });
        if self.route != AppRoute::Dashboard {
            self.route = AppRoute::Dashboard;
            self.route_transition_seq = self.route_transition_seq.wrapping_add(1);
        }
        cx.notify();
    }

    pub fn set_batch_media_kind(&mut self, kind: MediaKind, cx: &mut Context<Self>) {
        self.batch_preset = self.config.default_options_for(kind);
        cx.notify();
    }

    pub fn set_batch_audio_format(&mut self, fmt: AudioFormat, cx: &mut Context<Self>) {
        self.batch_preset.media_kind = MediaKind::Audio;
        self.batch_preset.format = DownloadFormat::Audio(fmt);
        cx.notify();
    }

    pub fn set_batch_audio_quality(&mut self, qual: AudioQuality, cx: &mut Context<Self>) {
        self.batch_preset.media_kind = MediaKind::Audio;
        self.batch_preset.quality = DownloadQuality::Audio(qual);
        cx.notify();
    }

    pub fn set_batch_video_format(&mut self, fmt: VideoFormat, cx: &mut Context<Self>) {
        self.batch_preset.media_kind = MediaKind::Video;
        self.batch_preset.format = DownloadFormat::Video(fmt);
        cx.notify();
    }

    pub fn set_batch_video_quality(&mut self, qual: VideoQuality, cx: &mut Context<Self>) {
        self.batch_preset.media_kind = MediaKind::Video;
        self.batch_preset.quality = DownloadQuality::Video(qual);
        cx.notify();
    }

    pub fn install_tool(&mut self, tool: ExternalTool, cx: &mut Context<Self>) {
        self.install_tool_with_sudo(tool, None, cx);
    }

    pub fn install_tool_with_sudo(
        &mut self,
        tool: ExternalTool,
        sudo_password: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.installing_tools.contains(&tool) {
            return;
        }
        self.installing_tools.insert(tool);
        self.orchestrator.send(EngineCommand::InstallTool {
            tool,
            sudo_password: sudo_password.map(SecretPassword::new),
        });
        cx.notify();
    }

    pub fn apply_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config = self.draft_config.clone();
        set_locale(self.config.locale.code());
        apply_theme(self.config.theme, Some(window), cx);
        cx.set_reduce_motion(!self.config.animations_enabled);
        self.batch_preset = self
            .config
            .default_options_for(self.config.default_media_kind);
        self.orchestrator
            .send(EngineCommand::UpdateConfig(self.config.clone()));
        window.push_notification(
            Notification::success(rust_i18n::t!("settings.saved_toast").to_string()),
            cx,
        );
        cx.notify();
    }

    pub fn revert_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.draft_config = self.config.clone();
        set_locale(self.config.locale.code());
        apply_theme(self.config.theme, Some(window), cx);
        cx.set_reduce_motion(!self.config.animations_enabled);
        window.push_notification(
            Notification::info(rust_i18n::t!("settings.reverted_toast").to_string()),
            cx,
        );
        cx.notify();
    }

    pub fn open_download_folder(&self) {
        let dir = &self.config.output_dir;
        let _ = std::fs::create_dir_all(dir);
        let _ = open::that(dir);
    }

    pub fn open_file_or_parent(path: &std::path::Path, parent_only: bool) {
        if parent_only {
            if let Some(parent) = path.parent() {
                let _ = open::that(parent);
            }
        } else {
            let _ = open::that(path);
        }
    }

    pub fn has_missing_tools(&self) -> bool {
        !self.tools.is_empty() && self.tools.iter().any(|t| !t.installed)
    }

    pub fn filtered_queue_indices(&self) -> Vec<usize> {
        let q = self.search_query.trim().to_ascii_lowercase();
        self.queue
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| {
                if q.is_empty()
                    || item.title.to_ascii_lowercase().contains(&q)
                    || item.url.to_ascii_lowercase().contains(&q)
                    || item
                        .uploader
                        .as_deref()
                        .unwrap_or_default()
                        .to_ascii_lowercase()
                        .contains(&q)
                {
                    Some(idx)
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn filtered_history_indices(&self) -> Vec<usize> {
        let q = self.search_query.trim().to_ascii_lowercase();
        self.history
            .iter()
            .enumerate()
            .filter_map(|(idx, entry)| {
                let kind_ok = match self.library_filter {
                    LibraryFilter::All => true,
                    LibraryFilter::Audio => entry.media_kind == MediaKind::Audio,
                    LibraryFilter::Video => entry.media_kind == MediaKind::Video,
                };
                if !kind_ok {
                    return None;
                }
                if q.is_empty()
                    || entry.title.to_ascii_lowercase().contains(&q)
                    || entry.url.to_ascii_lowercase().contains(&q)
                    || entry
                        .uploader
                        .as_deref()
                        .unwrap_or_default()
                        .to_ascii_lowercase()
                        .contains(&q)
                {
                    Some(idx)
                } else {
                    None
                }
            })
            .collect()
    }
}
