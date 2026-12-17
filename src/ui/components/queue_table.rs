use gpui_kit::{
    assets::IconName as AssetIcon,
    component::{
        ActiveTheme, Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
        progress::Progress,
    },
    prelude::FluentBuilder,
    *,
};

use crate::core::models::{ByteFormat, DurationFormat, MediaKind, QueueStatus};
use crate::core::service::EngineCommand;
use crate::ui::motion::{PANEL_ENTRANCE_MS, SPRING_PROGRESS, fade_slide_in, pulse_opacity};
use crate::ui::state::AppStore;

const QUEUE_ROW_HEIGHT: f32 = 64.0;

/// Renders the cURLFetch 4-column Active Queue table tailored for Audio & Video downloads,
/// virtualized with GPUI's `uniform_list` so queues with 500+ items stay at 60 FPS.
pub fn render_queue_table(
    store_entity: &Entity<AppStore>,
    filtered_indices: Vec<usize>,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let table_bg = theme.colors.table;
    let head_bg = theme.colors.table_head;
    let head_fg = theme.colors.table_head_foreground;
    let row_border = theme.colors.table_row_border;
    let border = theme.colors.border;
    let fg = theme.colors.foreground;
    let muted = theme.colors.muted;
    let muted_fg = theme.colors.muted_foreground;

    if filtered_indices.is_empty() {
        return fade_slide_in(
            div()
                .w_full()
                .py(px(64.0))
                .px_6()
                .rounded(px(12.0))
                .bg(table_bg)
                .border_1()
                .border_color(border)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .child(
                    div()
                        .size(px(48.0))
                        .rounded(px(12.0))
                        .bg(muted)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(muted_fg)
                        .child(Icon::new(IconName::ArrowDown).size(px(22.0))),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child(rust_i18n::t!("dashboard.empty_title").to_string()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .max_w(px(420.0))
                        .text_center()
                        .child(rust_i18n::t!("dashboard.empty_desc").to_string()),
                ),
            "queue-empty-state",
            14.0,
            PANEL_ENTRANCE_MS,
        )
        .into_any_element();
    }

    let row_count = filtered_indices.len();
    let list_store = store_entity.clone();

    div()
        .w_full()
        .flex_1()
        .min_h(px(240.0))
        .rounded(px(12.0))
        .bg(table_bg)
        .border_1()
        .border_color(border)
        .overflow_hidden()
        .flex()
        .flex_col()
        // Table Header Row (4 cURLFetch columns)
        .child(
            div()
                .w_full()
                .h(px(40.0))
                .flex_shrink_0()
                .px_4()
                .bg(head_bg)
                .border_b_1()
                .border_color(row_border)
                .flex()
                .items_center()
                .gap_4()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(head_fg)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(220.0))
                        .child(rust_i18n::t!("dashboard.col_media").to_string()),
                )
                .child(
                    div()
                        .w(px(136.0))
                        .flex_shrink_0()
                        .child(rust_i18n::t!("dashboard.col_format").to_string()),
                )
                .child(
                    div()
                        .w(px(280.0))
                        .flex_shrink_0()
                        .child(rust_i18n::t!("dashboard.col_progress").to_string()),
                )
                .child(
                    div()
                        .w(px(108.0))
                        .flex_shrink_0()
                        .flex()
                        .justify_end()
                        .child(rust_i18n::t!("dashboard.col_actions").to_string()),
                ),
        )
        // Virtualized Table Rows — only visible viewport rows are laid out & painted
        .child(
            uniform_list("queue-table-list", row_count, move |range, _window, cx| {
                let store = list_store.read(cx);
                let theme = cx.theme();
                let hover_bg = theme.colors.table_hover;
                let row_border = theme.colors.table_row_border;
                let border = theme.colors.border;
                let fg = theme.colors.foreground;
                let muted = theme.colors.muted;
                let muted_fg = theme.colors.muted_foreground;
                let info = theme.colors.info;
                let success = theme.colors.success;
                let warning = theme.colors.warning;
                let danger = theme.colors.danger;
                let progress_bar = theme.colors.progress_bar;

                range
                    .filter_map(|visible_idx| {
                        let queue_idx = *filtered_indices.get(visible_idx)?;
                        let item = store.queue.get(queue_idx)?;

                        let item_id = item.id;
                        let title = item.display_title().to_string();
                        let subtitle = match (&item.uploader, item.duration_secs) {
                            (Some(up), Some(dur)) => format!("{up} · {}", dur.format_duration()),
                            (Some(up), None) => up.clone(),
                            (None, Some(dur)) => {
                                format!("{} · {}", item.url, dur.format_duration())
                            }
                            (None, None) => item.url.clone(),
                        };
                        let is_video = item.options.media_kind == MediaKind::Video;
                        let format_label = item.options.format.label().to_string();
                        let quality_label = item.options.quality.label().to_string();
                        let status = item.status;
                        let percent = item.percent;
                        let error_msg = item.error.clone();
                        let target_progress = if status == QueueStatus::Processing {
                            100.0
                        } else {
                            percent
                        };

                        let status_color = match status {
                            QueueStatus::Downloading | QueueStatus::Fetching => info,
                            QueueStatus::Processing => progress_bar,
                            QueueStatus::Completed => success,
                            QueueStatus::Paused => warning,
                            QueueStatus::Failed => danger,
                            QueueStatus::Queued => muted_fg,
                        };

                        let status_text = match status {
                            QueueStatus::Queued => rust_i18n::t!("status.queued").to_string(),
                            QueueStatus::Fetching => rust_i18n::t!("status.fetching").to_string(),
                            QueueStatus::Downloading => {
                                rust_i18n::t!("status.downloading").to_string()
                            }
                            QueueStatus::Processing => {
                                rust_i18n::t!("status.processing").to_string()
                            }
                            QueueStatus::Paused => rust_i18n::t!("status.paused").to_string(),
                            QueueStatus::Completed => rust_i18n::t!("status.completed").to_string(),
                            QueueStatus::Failed => rust_i18n::t!("status.failed").to_string(),
                        };

                        let (metrics_left, eta_badge) = if status == QueueStatus::Failed {
                            (error_msg.unwrap_or_else(|| status_text.clone()), None)
                        } else if status == QueueStatus::Downloading {
                            let mut parts = vec![format!("{percent:.1}%")];
                            if let Some(total) = item.total_bytes {
                                parts.push(format!(
                                    "{} / {}",
                                    item.downloaded_bytes.format_bytes(),
                                    total.format_bytes()
                                ));
                            }
                            if let Some(speed) = item.speed_bps
                                && speed > 0.0
                            {
                                parts.push(speed.format_speed());
                            }
                            let eta_text = item
                                .eta_secs
                                .map(|eta| format!("ETA {}", eta.format_duration()));
                            (parts.join(" · "), eta_text)
                        } else {
                            (status_text.clone(), None)
                        };

                        let media_badge_inner = div()
                            .size(px(36.0))
                            .rounded(px(8.0))
                            .flex_shrink_0()
                            .bg(muted)
                            .border_1()
                            .border_color(if status.is_active() {
                                status_color.opacity(0.6)
                            } else {
                                border
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(if is_video { info } else { progress_bar })
                            .child(if is_video {
                                Icon::new(IconName::Play).size(px(16.0))
                            } else {
                                Icon::new(AssetIcon::AudioLines).size(px(16.0))
                            });

                        let media_badge: AnyElement = if status.is_active() {
                            pulse_opacity(
                                media_badge_inner,
                                SharedString::from(format!("queue-active-badge-{item_id}")),
                                0.65,
                                1.0,
                            )
                            .into_any_element()
                        } else {
                            media_badge_inner.into_any_element()
                        };

                        let start_store = list_store.clone();
                        let pause_store = list_store.clone();
                        let remove_store = list_store.clone();

                        Some(
                            div()
                                .id(SharedString::from(format!(
                                    "queue-row-{item_id}-{visible_idx}"
                                )))
                                .w_full()
                                .h(px(QUEUE_ROW_HEIGHT))
                                .px_4()
                                .border_b_1()
                                .border_color(row_border)
                                .hover(move |h| h.bg(hover_bg))
                                .flex()
                                .items_center()
                                .gap_4()
                                // Column 1: Media Title + Type Icon
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(220.0))
                                        .flex()
                                        .items_center()
                                        .gap_3()
                                        .overflow_hidden()
                                        .child(media_badge)
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .overflow_hidden()
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(fg)
                                                        .truncate()
                                                        .child(title),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(muted_fg)
                                                        .truncate()
                                                        .child(subtitle),
                                                ),
                                        ),
                                )
                                // Column 2: Format & Quality Pills
                                .child(
                                    div()
                                        .w(px(136.0))
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(
                                            div()
                                                .px_2()
                                                .py(px(3.0))
                                                .rounded(px(6.0))
                                                .bg(muted)
                                                .border_1()
                                                .border_color(border)
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(fg)
                                                .child(format_label),
                                        )
                                        .child(
                                            div()
                                                .px_2()
                                                .py(px(3.0))
                                                .rounded(px(6.0))
                                                .bg(muted)
                                                .text_xs()
                                                .text_color(muted_fg)
                                                .truncate()
                                                .child(quality_label),
                                        ),
                                )
                                // Column 3: Spring-smoothed Progress Bar + Mean Speed / Pinned ETA
                                .child(
                                    div()
                                        .w(px(280.0))
                                        .flex_shrink_0()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            Progress::new(SharedString::from(format!(
                                                "prog-{item_id}"
                                            )))
                                            .loading(matches!(
                                                status,
                                                QueueStatus::Fetching | QueueStatus::Processing
                                            ))
                                            .color(status_color)
                                            .with_spring(
                                                SharedString::from(format!(
                                                    "prog-spring-{item_id}"
                                                )),
                                                SpringAnimation::new(SPRING_PROGRESS)
                                                    .to(target_progress)
                                                    .with_epsilon(0.15),
                                                |bar, pct| bar.value(pct.clamp(0.0, 100.0)),
                                            ),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_xs()
                                                        .text_color(if status == QueueStatus::Failed
                                                        {
                                                            danger
                                                        } else {
                                                            muted_fg
                                                        })
                                                        .truncate()
                                                        .child(metrics_left),
                                                )
                                                .when_some(eta_badge, |d, eta| {
                                                    d.child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(muted_fg)
                                                            .child(eta),
                                                    )
                                                }),
                                        ),
                                )
                                // Column 4: Row Actions (Play/Pause/Retry + Delete)
                                .child(
                                    div()
                                        .w(px(108.0))
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .justify_end()
                                        .gap_1()
                                        .child(if status.is_active() {
                                            Button::new(SharedString::from(format!(
                                                "pause-{item_id}"
                                            )))
                                            .ghost()
                                            .small()
                                            .icon(Icon::new(IconName::Pause))
                                            .tooltip("Pause")
                                            .on_click(move |_ev, _window, cx| {
                                                pause_store
                                                    .read(cx)
                                                    .orchestrator
                                                    .send(EngineCommand::PauseItem(item_id));
                                            })
                                        } else {
                                            let icon = if status == QueueStatus::Failed {
                                                IconName::RotateCw
                                            } else {
                                                IconName::Play
                                            };
                                            let tip = if status == QueueStatus::Failed {
                                                "Retry"
                                            } else {
                                                "Start"
                                            };
                                            Button::new(SharedString::from(format!(
                                                "start-{item_id}"
                                            )))
                                            .ghost()
                                            .small()
                                            .icon(Icon::new(icon))
                                            .tooltip(tip)
                                            .on_click(move |_ev, _window, cx| {
                                                start_store
                                                    .read(cx)
                                                    .orchestrator
                                                    .send(EngineCommand::StartItem(item_id));
                                            })
                                        })
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "remove-{item_id}"
                                            )))
                                            .ghost()
                                            .small()
                                            .icon(Icon::new(IconName::Delete))
                                            .tooltip("Remove")
                                            .on_click(move |_ev, _window, cx| {
                                                remove_store
                                                    .read(cx)
                                                    .orchestrator
                                                    .send(EngineCommand::RemoveItem(item_id));
                                            }),
                                        ),
                                ),
                        )
                    })
                    .collect()
            })
            .flex_1()
            .w_full(),
        )
        .into_any_element()
}
