use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
    },
    prelude::FluentBuilder,
    *,
};

use crate::core::installer::{ExternalTool, SystemProvisioner};
use crate::core::models::QueueStatus;
use crate::core::service::EngineCommand;
use crate::ui::components::queue_table::render_queue_table;
use crate::ui::components::sudo_password_modal::open_sudo_password_modal;
use crate::ui::motion::{
    PANEL_ENTRANCE_MS, STAGGER_STEP_MS, fade_slide_in, fade_slide_in_delayed, pulse_opacity,
    stagger_delay_ms,
};
use crate::ui::state::{AppRoute, AppStore};

/// Renders the primary Dashboard (Active Queue) page modeled after cURLFetch's home screen.
pub fn render_dashboard(store_entity: &Entity<AppStore>, cx: &App) -> impl IntoElement {
    let store = store_entity.read(cx);
    let route_seq = store.route_transition_seq;
    let filtered_indices = store.filtered_queue_indices();
    let has_missing_tools = store.has_missing_tools();
    let missing_tools: Vec<ExternalTool> = store
        .tools
        .iter()
        .filter(|t| !t.installed)
        .map(|t| t.tool)
        .collect();
    let restart_tools: Vec<ExternalTool> = missing_tools
        .iter()
        .copied()
        .filter(|t| store.restart_required_tools.contains(t))
        .collect();
    let installable_missing_tools: Vec<ExternalTool> = missing_tools
        .iter()
        .copied()
        .filter(|t| !store.restart_required_tools.contains(t))
        .collect();
    let all_missing_need_restart =
        !restart_tools.is_empty() && installable_missing_tools.is_empty();
    let is_installing = !store.installing_tools.is_empty();

    let active_count = store.queue.iter().filter(|i| i.status.is_active()).count();
    let queued_count = store
        .queue
        .iter()
        .filter(|i| matches!(i.status, QueueStatus::Queued | QueueStatus::Paused))
        .count();
    let failed_count = store
        .queue
        .iter()
        .filter(|i| i.status == QueueStatus::Failed)
        .count();
    let completed_count = store.history.len();
    let has_items = !store.queue.is_empty();

    let theme = cx.theme();
    let fg = theme.colors.foreground;
    let muted = theme.colors.muted;
    let muted_fg = theme.colors.muted_foreground;
    let border = theme.colors.border;
    let warning = theme.colors.warning;
    let info = theme.colors.info;
    let success = theme.colors.success;
    let danger = theme.colors.danger;

    let start_all_store = store_entity.clone();
    let pause_all_store = store_entity.clone();
    let clear_store = store_entity.clone();
    let install_store = store_entity.clone();
    let settings_store = store_entity.clone();

    let stat_card = |idx: usize, label: String, value: usize, accent: Hsla, pulsing: bool| {
        let dot: AnyElement = if pulsing {
            pulse_opacity(
                div().size(px(10.0)).rounded(px(999.0)).bg(accent),
                SharedString::from(format!("stat-dot-pulse-{idx}")),
                0.35,
                1.0,
            )
            .into_any_element()
        } else {
            div()
                .size(px(10.0))
                .rounded(px(999.0))
                .bg(accent)
                .into_any_element()
        };

        fade_slide_in_delayed(
            div()
                .id(SharedString::from(format!("dash-stat-card-{idx}")))
                .p_4()
                .rounded(px(12.0))
                .bg(muted)
                .border_1()
                .border_color(if pulsing {
                    accent.opacity(0.45)
                } else {
                    border
                })
                .hover(move |h| h.border_color(accent.opacity(0.55)))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_xs().text_color(muted_fg).child(label))
                        .child(
                            div()
                                .text_xl()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(fg)
                                .child(value.to_string()),
                        ),
                )
                .child(dot),
            SharedString::from(format!("dash-stat-{idx}-{route_seq}")),
            16.0,
            stagger_delay_ms(idx, STAGGER_STEP_MS),
            PANEL_ENTRANCE_MS,
        )
    };

    div()
        .w_full()
        .h_full()
        .min_h_0()
        .flex()
        .flex_col()
        .gap_5()
        // Missing dependency / restart-required banner (visible when yt-dlp or ffmpeg is missing)
        .when(has_missing_tools, |this| {
            let tools_to_install = installable_missing_tools.clone();
            let banner_accent = if all_missing_need_restart {
                info
            } else {
                warning
            };
            let banner_icon = if all_missing_need_restart {
                IconName::RefreshCw
            } else {
                IconName::TriangleAlert
            };
            let restart_names = restart_tools
                .iter()
                .map(|t| t.display_name())
                .collect::<Vec<_>>()
                .join(", ");
            let banner_title = if all_missing_need_restart {
                rust_i18n::t!("dashboard.deps_restart_title").to_string()
            } else {
                rust_i18n::t!("dashboard.deps_missing_title").to_string()
            };
            let banner_desc = if all_missing_need_restart {
                rust_i18n::t!("dashboard.deps_restart_desc", tools = restart_names).to_string()
            } else {
                rust_i18n::t!("dashboard.deps_missing_desc").to_string()
            };
            let extra_note = if !all_missing_need_restart && !restart_tools.is_empty() {
                Some(
                    rust_i18n::t!("dashboard.deps_restart_desc", tools = restart_names).to_string(),
                )
            } else if !all_missing_need_restart
                && cfg!(target_os = "windows")
                && missing_tools.contains(&ExternalTool::Ffmpeg)
            {
                Some(rust_i18n::t!("dashboard.deps_missing_winget_note").to_string())
            } else {
                None
            };
            let banner_key = if all_missing_need_restart {
                "dash-banner-restart"
            } else {
                "dash-banner-missing"
            };

            this.child(fade_slide_in(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .p_4()
                    .rounded(px(12.0))
                    .bg(muted)
                    .border_1()
                    .border_color(banner_accent)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(36.0))
                                    .flex_shrink_0()
                                    .rounded(px(8.0))
                                    .bg(banner_accent.opacity(0.15))
                                    .text_color(banner_accent)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(Icon::new(banner_icon).size(px(18.0))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(fg)
                                            .child(banner_title),
                                    )
                                    .child(div().text_xs().text_color(muted_fg).child(banner_desc))
                                    .when_some(extra_note, |d, note| {
                                        d.child(
                                            div().text_xs().text_color(banner_accent).child(note),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_shrink_0()
                            .gap_2()
                            .when(!tools_to_install.is_empty(), |d| {
                                d.child(
                                    Button::new("dash-install-deps")
                                        .primary()
                                        .small()
                                        .loading(is_installing)
                                        .label(
                                            rust_i18n::t!("dashboard.deps_install_btn").to_string(),
                                        )
                                        .on_click(move |_ev, window, cx| {
                                            let mut sudo_tool = None;
                                            for tool in &tools_to_install {
                                                let tool = *tool;
                                                if SystemProvisioner::requires_sudo_password(tool) {
                                                    sudo_tool = Some(tool);
                                                } else {
                                                    install_store.update(cx, |s, cx| {
                                                        s.install_tool(tool, cx);
                                                    });
                                                }
                                            }
                                            if let Some(tool) = sudo_tool {
                                                open_sudo_password_modal(
                                                    install_store.clone(),
                                                    tool,
                                                    false,
                                                    window,
                                                    cx,
                                                );
                                            }
                                        }),
                                )
                            })
                            .child(
                                Button::new("dash-open-settings")
                                    .secondary()
                                    .outline()
                                    .small()
                                    .label(
                                        rust_i18n::t!("dashboard.deps_open_settings").to_string(),
                                    )
                                    .on_click(move |_ev, _window, cx| {
                                        settings_store.update(cx, |s, cx| {
                                            s.set_route(AppRoute::Settings, cx);
                                        });
                                    }),
                            ),
                    ),
                banner_key,
                -12.0,
                PANEL_ENTRANCE_MS,
            ))
        })
        // Compact KPI Summary Strip
        .child(
            div()
                .w_full()
                .flex_shrink_0()
                .grid()
                .grid_cols(4)
                .gap_3()
                .child(stat_card(
                    0,
                    rust_i18n::t!("dashboard.stat_active").to_string(),
                    active_count,
                    info,
                    active_count > 0,
                ))
                .child(stat_card(
                    1,
                    rust_i18n::t!("dashboard.stat_queued").to_string(),
                    queued_count,
                    warning,
                    false,
                ))
                .child(stat_card(
                    2,
                    rust_i18n::t!("dashboard.stat_completed").to_string(),
                    completed_count,
                    success,
                    false,
                ))
                .child(stat_card(
                    3,
                    rust_i18n::t!("dashboard.stat_failed").to_string(),
                    failed_count,
                    danger,
                    false,
                )),
        )
        // Active Queue Header + Global Controls
        .child(
            div()
                .w_full()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(fg)
                                .child(rust_i18n::t!("dashboard.title").to_string()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(rust_i18n::t!("dashboard.subtitle").to_string()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("dash-start-all")
                                .secondary()
                                .outline()
                                .small()
                                .disabled(!has_items)
                                .icon(Icon::new(IconName::Play))
                                .label(rust_i18n::t!("dashboard.start_all").to_string())
                                .on_click(move |_ev, _window, cx| {
                                    start_all_store
                                        .read(cx)
                                        .orchestrator
                                        .send(EngineCommand::StartAll);
                                }),
                        )
                        .child(
                            Button::new("dash-pause-all")
                                .secondary()
                                .outline()
                                .small()
                                .disabled(active_count == 0)
                                .icon(Icon::new(IconName::Pause))
                                .label(rust_i18n::t!("dashboard.pause_all").to_string())
                                .on_click(move |_ev, _window, cx| {
                                    pause_all_store
                                        .read(cx)
                                        .orchestrator
                                        .send(EngineCommand::PauseAll);
                                }),
                        )
                        .child(
                            Button::new("dash-clear-queue")
                                .ghost()
                                .small()
                                .disabled(!has_items)
                                .icon(Icon::new(IconName::Delete))
                                .label(rust_i18n::t!("dashboard.clear_queue").to_string())
                                .on_click(move |_ev, _window, cx| {
                                    clear_store.read(cx).orchestrator.send(
                                        EngineCommand::ClearQueue {
                                            include_active: true,
                                        },
                                    );
                                }),
                        ),
                ),
        )
        // Virtualized Queue Table
        .child(render_queue_table(store_entity, filtered_indices, cx))
}
