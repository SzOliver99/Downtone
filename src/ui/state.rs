use gpui_kit::*;
use rust_i18n::set_locale;
use std::collections::{HashMap, HashSet};

use crate::core::config::{AppConfig, Locale, ThemePreference};
use crate::core::installer::{ExternalTool, ToolStatus};
use crate::core::models::{
    AudioFormat, AudioQuality, DownloadFormat, DownloadOptions, DownloadQuality, HistoryEntry,
    MediaKind, QueueItem, QueueStatus, ResolvedTrack, SearchSource, StorageStats, VideoFormat,
    VideoQuality,
};
use crate::core::service::{
    EngineCommand, EngineEvent, NoticeLevel, OrchestratorHandle, QueueLoadingState, SecretPassword,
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

/// Live online search dropdown state attached to the top header search bar.
#[derive(Debug, Clone, Default)]
pub struct OnlineSearchState {
    pub open: bool,
    pub loading: bool,
    pub request_id: u64,
    pub last_query: String,
    pub results: Vec<ResolvedTrack>,
    pub queued_urls: HashSet<String>,
    pub error: Option<String>,
}

/// Visual drag-and-drop hover state displayed by `drop_overlay`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DropOverlayState {
    pub active: bool,
    pub count: usize,
    pub preview: String,
}

/// A single in-app toast notification supporting click actions, auto-hide, and swipe-to-dismiss.
#[derive(Debug, Clone)]
pub struct ToastItem {
    pub id: u64,
    pub level: NoticeLevel,
    pub title: Option<String>,
    pub message: String,
    pub update_info: Option<UpdateInfo>,
    pub autohide: bool,
}

/// Active horizontal pointer drag state for swipe-to-dismiss toasts.
#[derive(Debug, Clone, Copy, Default)]
pub struct ToastDragState {
    pub toast_id: Option<u64>,
    pub start_x: f32,
    pub offset_x: f32,
    pub did_drag: bool,
    pub suppressed_click_id: Option<u64>,
}

/// Horizontal drag distance (in px) required to cancel/dismiss a toast on release.
pub const TOAST_DISMISS_THRESHOLD_PX: f32 = 80.0;

/// Minimum interval between displayed ETA refreshes so the countdown stays calm and readable.
const ETA_REFRESH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(4);

/// Per-item running mean download speed tracker used to smooth speed display and compute stable ETAs.
#[derive(Debug, Clone, Default)]
pub struct DownloadMetricsTracker {
    speed_sum_bps: f64,
    speed_samples: u64,
    last_eta_secs: Option<u64>,
    last_eta_updated_at: Option<std::time::Instant>,
}

impl DownloadMetricsTracker {
    pub fn record(
        &mut self,
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
        instant_speed_bps: Option<f64>,
        reported_eta_secs: Option<u64>,
    ) -> (Option<f64>, Option<u64>) {
        self.record_at(
            downloaded_bytes,
            total_bytes,
            instant_speed_bps,
            reported_eta_secs,
            std::time::Instant::now(),
        )
    }

    fn record_at(
        &mut self,
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
        instant_speed_bps: Option<f64>,
        reported_eta_secs: Option<u64>,
        now: std::time::Instant,
    ) -> (Option<f64>, Option<u64>) {
        if let Some(spd) = instant_speed_bps
            && spd.is_finite()
            && spd > 0.0
        {
            self.speed_sum_bps += spd;
            self.speed_samples += 1;
        }

        let mean_speed = if self.speed_samples > 0 {
            Some(self.speed_sum_bps / self.speed_samples as f64)
        } else {
            instant_speed_bps.filter(|s| s.is_finite() && *s > 0.0)
        };

        // Prefer ETA computed from mean download speed so it stays smooth and never blinks out on `NA` ticks
        let computed_eta = match (total_bytes, mean_speed) {
            (Some(total), Some(spd)) if total > downloaded_bytes && spd > 0.0 => {
                Some(((total - downloaded_bytes) as f64 / spd).ceil() as u64)
            }
            (Some(total), Some(_)) if total <= downloaded_bytes && total > 0 => Some(0),
            _ => reported_eta_secs.or(self.last_eta_secs),
        };

        let should_refresh_eta = match (self.last_eta_secs, self.last_eta_updated_at, computed_eta)
        {
            (_, _, None) => false,
            (None, _, Some(_)) => true,
            (_, _, Some(0)) => true,
            (Some(_), Some(prev), Some(_)) => now.duration_since(prev) >= ETA_REFRESH_INTERVAL,
            (Some(_), None, Some(_)) => true,
        };

        if should_refresh_eta {
            self.last_eta_secs = computed_eta;
            self.last_eta_updated_at = Some(now);
        }

        (mean_speed, self.last_eta_secs)
    }
}

/// Central GPUI state store synchronized with the background [`DownloadOrchestrator`].
pub struct AppStore {
    pub orchestrator: OrchestratorHandle,
    pub route: AppRoute,
    pub route_transition_seq: u64,
    pub sidebar_collapsed: bool,
    pub search_query: String,
    pub search_source: SearchSource,
    pub online_search: OnlineSearchState,
    search_debounce_task: Option<Task<()>>,
    pub library_filter: LibraryFilter,

    pub config: AppConfig,
    pub draft_config: AppConfig,

    pub queue: Vec<QueueItem>,
    pub history: Vec<HistoryEntry>,
    pub tools: Vec<ToolStatus>,
    pub checking_tools: bool,
    pub installing_tools: HashSet<ExternalTool>,
    pub restart_required_tools: HashSet<ExternalTool>,
    pub storage: StorageStats,

    pub active_download_count: usize,
    pub total_speed_bps: f64,
    pub queue_loading: QueueLoadingState,
    download_metrics: HashMap<i64, DownloadMetricsTracker>,

    pub batch_preset: DownloadOptions,
    pub playlist_preview: PlaylistPreviewState,

    /// Available app update discovered from GitHub Releases (release builds only on startup).
    pub available_update: Option<UpdateInfo>,
    pub updating_app: bool,
    pub should_quit_for_update: bool,

    /// Active drag-and-drop overlay state rendered by `drop_overlay`.
    pub drop_overlay: DropOverlayState,

    /// Active draggable toast notifications rendered by `toast_overlay`.
    pub toasts: Vec<ToastItem>,
    next_toast_id: u64,
    pub toast_drag: ToastDragState,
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
            search_source: SearchSource::YouTube,
            online_search: OnlineSearchState::default(),
            search_debounce_task: None,
            library_filter: LibraryFilter::All,
            draft_config: initial_config.clone(),
            config: initial_config,
            queue: Vec::new(),
            history: Vec::new(),
            tools: Vec::new(),
            checking_tools: true,
            installing_tools: HashSet::new(),
            restart_required_tools: HashSet::new(),
            storage: StorageStats::default(),
            active_download_count: 0,
            total_speed_bps: 0.0,
            queue_loading: QueueLoadingState::default(),
            download_metrics: HashMap::new(),
            batch_preset,
            playlist_preview: PlaylistPreviewState::default(),
            available_update: None,
            updating_app: false,
            should_quit_for_update: false,
            drop_overlay: DropOverlayState::default(),
            toasts: Vec::new(),
            next_toast_id: 1,
            toast_drag: ToastDragState::default(),
        }
    }

    pub fn push_toast(
        &mut self,
        level: NoticeLevel,
        title: Option<String>,
        message: String,
        autohide: bool,
        update_info: Option<UpdateInfo>,
        cx: &mut Context<Self>,
    ) {
        let id = self.next_toast_id;
        self.next_toast_id = self.next_toast_id.wrapping_add(1).max(1);

        self.toasts.push(ToastItem {
            id,
            level,
            title,
            message,
            update_info,
            autohide,
        });
        while self.toasts.len() > 5 {
            if let Some(pos) = self.toasts.iter().position(|t| t.autohide) {
                self.toasts.remove(pos);
            } else {
                self.toasts.remove(0);
            }
        }

        if autohide {
            cx.spawn(async move |weak_store, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(4500))
                    .await;
                let _ = weak_store.update(cx, |store, cx| {
                    if store.toast_drag.toast_id != Some(id) {
                        store.dismiss_toast(id, cx);
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    pub fn dismiss_toast(&mut self, id: u64, cx: &mut Context<Self>) {
        let before = self.toasts.len();
        self.toasts.retain(|t| t.id != id);
        if self.toast_drag.toast_id == Some(id) {
            self.toast_drag = ToastDragState::default();
        }
        if self.toasts.len() != before {
            cx.notify();
        }
    }

    pub fn begin_toast_drag(&mut self, id: u64, start_x: f32, cx: &mut Context<Self>) {
        self.toast_drag = ToastDragState {
            toast_id: Some(id),
            start_x,
            offset_x: 0.0,
            did_drag: false,
            suppressed_click_id: None,
        };
        cx.notify();
    }

    pub fn update_toast_drag(&mut self, current_x: f32, cx: &mut Context<Self>) {
        if self.toast_drag.toast_id.is_none() {
            return;
        }
        let dx = current_x - self.toast_drag.start_x;
        self.toast_drag.offset_x = dx;
        if dx.abs() >= 6.0 {
            self.toast_drag.did_drag = true;
        }
        cx.notify();
    }

    pub fn end_toast_drag(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.toast_drag.toast_id else {
            return;
        };
        let did_drag = self.toast_drag.did_drag;
        let should_dismiss = self.toast_drag.offset_x.abs() >= TOAST_DISMISS_THRESHOLD_PX;
        self.toast_drag = ToastDragState {
            suppressed_click_id: (did_drag && !should_dismiss).then_some(id),
            ..Default::default()
        };
        if should_dismiss {
            self.toasts.retain(|t| t.id != id);
        }
        cx.notify();
    }

    pub fn consume_suppressed_toast_click(&mut self, id: u64) -> bool {
        if self.toast_drag.suppressed_click_id == Some(id) {
            self.toast_drag.suppressed_click_id = None;
            true
        } else {
            false
        }
    }

    pub fn set_drop_hover(&mut self, count: usize, preview: String, cx: &mut Context<Self>) {
        if self.drop_overlay.active
            && self.drop_overlay.count == count
            && self.drop_overlay.preview == preview
        {
            return;
        }
        self.drop_overlay = DropOverlayState {
            active: true,
            count,
            preview,
        };
        cx.notify();
    }

    pub fn clear_drop_hover(&mut self, cx: &mut Context<Self>) {
        if self.drop_overlay.active {
            self.drop_overlay = DropOverlayState::default();
            cx.notify();
        }
    }

    pub fn enqueue_dropped_urls(&mut self, urls: Vec<String>, cx: &mut Context<Self>) {
        self.drop_overlay = DropOverlayState::default();
        if urls.is_empty() {
            self.push_toast(
                NoticeLevel::Warning,
                None,
                rust_i18n::t!("toast.drop_no_valid_url").to_string(),
                true,
                None,
                cx,
            );
            return;
        }

        let options = self
            .config
            .default_options_for(self.config.default_media_kind);
        let start_immediately = self.config.auto_start_downloads;

        if urls.len() <= 5 {
            // Route small drops through `EnqueueUrl` so YouTube playlists, Spotify tracks/albums/
            // playlists/short links, Apple Music, and Deezer links auto-expand in the orchestrator.
            for raw_url in urls {
                self.orchestrator.send(EngineCommand::EnqueueUrl {
                    raw_url,
                    options: options.clone(),
                    start_immediately,
                    force_redownload: false,
                });
            }
        } else {
            self.orchestrator.send(EngineCommand::EnqueueBulkUrls {
                raw_block: urls.join("\n"),
                options,
                start_immediately,
            });
        }

        self.set_route(AppRoute::Dashboard, cx);
        cx.notify();
    }

    pub fn install_available_update(&mut self, cx: &mut Context<Self>) {
        if self.updating_app {
            return;
        }
        let Some(info) = self.available_update.clone() else {
            return;
        };
        self.updating_app = true;
        // Dismiss the clickable update prompt toast once user starts updating
        self.toasts.retain(|t| t.update_info.is_none());
        self.push_toast(
            NoticeLevel::Info,
            None,
            rust_i18n::t!("update.downloading", version = &info.version).to_string(),
            true,
            None,
            cx,
        );
        self.orchestrator
            .send(EngineCommand::InstallAppUpdate(info));
        cx.notify();
    }

    fn apply_engine_event(&mut self, event: EngineEvent, cx: &mut Context<Self>) {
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
                self.checking_tools = false;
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

                // Reset speed trackers for items no longer actively downloading
                let active_ids: HashSet<i64> = self
                    .queue
                    .iter()
                    .filter(|q| q.status == QueueStatus::Downloading)
                    .map(|q| q.id)
                    .collect();
                self.download_metrics
                    .retain(|id, _| active_ids.contains(id));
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
                    let tracker = self.download_metrics.entry(update.item_id).or_default();
                    let (mean_speed, stable_eta) = tracker.record(
                        item.downloaded_bytes,
                        item.total_bytes,
                        update.speed_bps,
                        update.eta_secs,
                    );
                    item.speed_bps = mean_speed;
                    item.eta_secs = stable_eta;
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
            EngineEvent::LoadingStateChanged(state) => {
                self.queue_loading = state;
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
                    self.push_toast(
                        NoticeLevel::Warning,
                        None,
                        rust_i18n::t!("toast.playlist_empty").to_string(),
                        true,
                        None,
                        cx,
                    );
                } else {
                    self.push_toast(
                        NoticeLevel::Success,
                        None,
                        rust_i18n::t!("toast.playlist_loaded", count = count).to_string(),
                        true,
                        None,
                        cx,
                    );
                }
            }
            EngineEvent::PlaylistInspectFailed { source_url, error } => {
                self.playlist_preview.loading = false;
                self.playlist_preview.source_url = source_url;
                self.playlist_preview.error = Some(error.clone());
                self.push_toast(NoticeLevel::Error, None, error, true, None, cx);
            }
            EngineEvent::OnlineSearchResults {
                request_id,
                source,
                query,
                results,
            } => {
                if request_id != self.online_search.request_id || source != self.search_source {
                    return;
                }
                self.online_search.loading = false;
                self.online_search.last_query = query;
                self.online_search.error = None;
                self.online_search.results = results;
                self.online_search.open = !self.search_query.trim().is_empty();
            }
            EngineEvent::OnlineSearchFailed { request_id, error } => {
                if request_id != self.online_search.request_id {
                    return;
                }
                self.online_search.loading = false;
                self.online_search.results.clear();
                self.online_search.error = Some(error);
                self.online_search.open = !self.search_query.trim().is_empty();
            }
            EngineEvent::ToolsChecked(statuses) => {
                for st in &statuses {
                    if st.installed {
                        self.restart_required_tools.remove(&st.tool);
                    }
                }
                self.tools = statuses;
                self.checking_tools = false;
            }
            EngineEvent::ToolInstallResult { tool, status } => {
                self.installing_tools.remove(&tool);
                match status {
                    Ok(st) if st.installed => {
                        self.restart_required_tools.remove(&tool);
                        self.push_toast(
                            NoticeLevel::Success,
                            None,
                            rust_i18n::t!("toast.tool_installed", tool = tool.display_name())
                                .to_string(),
                            true,
                            None,
                            cx,
                        );
                    }
                    Ok(_) => {
                        self.restart_required_tools.insert(tool);
                        self.push_toast(
                            NoticeLevel::Warning,
                            None,
                            rust_i18n::t!(
                                "toast.tool_restart_required",
                                tool = tool.display_name()
                            )
                            .to_string(),
                            true,
                            None,
                            cx,
                        );
                    }
                    Err(err) => {
                        self.push_toast(
                            NoticeLevel::Error,
                            None,
                            rust_i18n::t!(
                                "toast.tool_failed",
                                tool = tool.display_name(),
                                error = err
                            )
                            .to_string(),
                            true,
                            None,
                            cx,
                        );
                    }
                }
            }
            EngineEvent::StorageUpdated(stats) => {
                self.storage = stats;
            }
            EngineEvent::AppUpdateAvailable(info) => {
                self.available_update = Some(info.clone());
                let title =
                    rust_i18n::t!("update.available_title", version = &info.version).to_string();
                let desc = rust_i18n::t!("update.available_desc").to_string();
                self.push_toast(NoticeLevel::Info, Some(title), desc, false, Some(info), cx);
            }
            EngineEvent::AppUpdateReadyToRestart => {
                self.should_quit_for_update = true;
            }
            EngineEvent::AppUpdateOpenedPage(version) => {
                self.updating_app = false;
                self.push_toast(
                    NoticeLevel::Info,
                    None,
                    rust_i18n::t!("update.opened_page", version = version).to_string(),
                    true,
                    None,
                    cx,
                );
            }
            EngineEvent::AppUpdateFailed(err) => {
                self.updating_app = false;
                self.push_toast(
                    NoticeLevel::Error,
                    None,
                    rust_i18n::t!("update.failed", error = err).to_string(),
                    true,
                    None,
                    cx,
                );
            }
            EngineEvent::Notice { level, message } => {
                self.push_toast(level, None, message, true, None, cx);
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

    pub fn set_search_source(&mut self, source: SearchSource, cx: &mut Context<Self>) {
        if self.search_source == source {
            return;
        }
        self.search_source = source;
        self.search_debounce_task = None;
        self.online_search.error = None;
        self.online_search.open = true;
        if !source.is_online() {
            self.online_search.loading = false;
            cx.notify();
            return;
        }
        self.online_search.results.clear();
        if self.search_query.trim().len() >= 2 {
            self.trigger_online_search_now(cx);
        } else {
            self.online_search.loading = false;
            cx.notify();
        }
    }

    pub fn open_search_dropdown(&mut self, cx: &mut Context<Self>) {
        if !self.online_search.open {
            self.online_search.open = true;
            cx.notify();
        }
    }

    pub fn set_search_query(&mut self, query: String, cx: &mut Context<Self>) {
        self.search_query = query.clone();
        if !self.search_source.is_online() {
            cx.notify();
            return;
        }

        let trimmed = query.trim().to_string();
        if trimmed.len() < 2 {
            self.search_debounce_task = None;
            self.online_search.request_id = self.online_search.request_id.wrapping_add(1);
            self.online_search.loading = false;
            self.online_search.results.clear();
            self.online_search.error = None;
            cx.notify();
            return;
        }

        let source = self.search_source;
        self.online_search.request_id = self.online_search.request_id.wrapping_add(1);
        let req_id = self.online_search.request_id;
        self.online_search.open = true;
        self.online_search.loading = true;
        self.online_search.error = None;

        self.search_debounce_task = Some(cx.spawn(async move |weak_store, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(500))
                .await;
            let _ = weak_store.update(cx, |store, cx| {
                if store.online_search.request_id == req_id
                    && store.search_source == source
                    && store.search_query.trim() == trimmed
                {
                    store.online_search.last_query = trimmed.clone();
                    store.orchestrator.send(EngineCommand::SearchOnline {
                        request_id: req_id,
                        source,
                        query: trimmed,
                    });
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    pub fn trigger_online_search_now(&mut self, cx: &mut Context<Self>) {
        if !self.search_source.is_online() {
            return;
        }
        let trimmed = self.search_query.trim().to_string();
        if trimmed.len() < 2 {
            return;
        }
        self.search_debounce_task = None;
        self.online_search.request_id = self.online_search.request_id.wrapping_add(1);
        let req_id = self.online_search.request_id;
        self.online_search.open = true;
        self.online_search.loading = true;
        self.online_search.error = None;
        self.online_search.last_query = trimmed.clone();
        self.orchestrator.send(EngineCommand::SearchOnline {
            request_id: req_id,
            source: self.search_source,
            query: trimmed,
        });
        cx.notify();
    }

    pub fn close_search_dropdown(&mut self, cx: &mut Context<Self>) {
        self.search_debounce_task = None;
        if self.online_search.open || self.online_search.loading {
            self.online_search.open = false;
            self.online_search.loading = false;
            cx.notify();
        }
    }

    pub fn queue_search_result(
        &mut self,
        track: ResolvedTrack,
        kind: MediaKind,
        cx: &mut Context<Self>,
    ) {
        self.online_search.queued_urls.insert(track.url.clone());
        let options = self.config.default_options_for(kind);
        self.orchestrator.send(EngineCommand::EnqueueTracks {
            tracks: vec![track],
            options,
            start_immediately: self.config.auto_start_downloads,
        });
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

    pub fn recheck_tools(&mut self, cx: &mut Context<Self>) {
        if self.checking_tools {
            return;
        }
        self.checking_tools = true;
        self.orchestrator.send(EngineCommand::CheckTools);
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
        self.push_toast(
            NoticeLevel::Success,
            None,
            rust_i18n::t!("settings.saved_toast").to_string(),
            true,
            None,
            cx,
        );
    }

    pub fn revert_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.draft_config = self.config.clone();
        set_locale(self.config.locale.code());
        apply_theme(self.config.theme, Some(window), cx);
        cx.set_reduce_motion(!self.config.animations_enabled);
        self.push_toast(
            NoticeLevel::Info,
            None,
            rust_i18n::t!("settings.reverted_toast").to_string(),
            true,
            None,
            cx,
        );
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
        let q = if self.search_source == SearchSource::Local {
            self.search_query.trim().to_ascii_lowercase()
        } else {
            String::new()
        };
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
        let q = if self.search_source == SearchSource::Local {
            self.search_query.trim().to_ascii_lowercase()
        } else {
            String::new()
        };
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

#[cfg(test)]
mod tests {
    use super::DownloadMetricsTracker;

    #[::core::prelude::v1::test]
    fn computes_mean_speed_and_stable_eta_across_na_ticks() {
        let mut tracker = DownloadMetricsTracker::default();
        let t0 = std::time::Instant::now();

        // Tick 1 (t=0s): 2 MB downloaded of 10 MB at 1 MB/s -> mean 1 MB/s, ETA 8s immediately
        let (spd1, eta1) =
            tracker.record_at(2_000_000, Some(10_000_000), Some(1_000_000.0), Some(8), t0);
        assert!((spd1.unwrap() - 1_000_000.0).abs() < 1.0);
        assert_eq!(eta1, Some(8));

        // Tick 2 (t=1s): speed updates to mean 2 MB/s, but ETA stays calm at 8s (< 4s interval)
        let t1 = t0 + std::time::Duration::from_secs(1);
        let (spd2, eta2) =
            tracker.record_at(5_000_000, Some(10_000_000), Some(3_000_000.0), Some(2), t1);
        assert!((spd2.unwrap() - 2_000_000.0).abs() < 1.0);
        assert_eq!(eta2, Some(8));

        // Tick 3 (t=4s): NA speed & eta, 4s elapsed -> mean speed preserved and ETA refreshes to ceil(4/2) = 2s
        let t4 = t0 + std::time::Duration::from_secs(4);
        let (spd3, eta3) = tracker.record_at(6_000_000, Some(10_000_000), None, None, t4);
        assert!((spd3.unwrap() - 2_000_000.0).abs() < 1.0);
        assert_eq!(eta3, Some(2));
    }
}
