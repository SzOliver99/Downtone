use std::time::Duration;

use gpui_kit::{
    assets::IconName as AssetIcon,
    component::{
        ActiveTheme, Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
    },
    prelude::FluentBuilder,
    *,
};

use crate::core::models::ByteFormat;
use crate::core::updater::CURRENT_VERSION;
use crate::ui::motion::{PANEL_ENTRANCE_MS, SPRING_SIDEBAR, ease_out_cubic};
use crate::ui::state::{AppRoute, AppStore};

const SIDEBAR_COLLAPSED_W: f32 = 68.0;
const SIDEBAR_EXPANDED_W: f32 = 248.0;

/// Renders the cURLFetch-inspired left navigation sidebar with a single phase-driven spring
/// (`0.0` collapsed ↔ `1.0` expanded) that smoothly glides width, fades & slides labels,
/// keeps icons pinned so they never jump, and slides open on initial launch.
pub fn render_sidebar(store_entity: &Entity<AppStore>, cx: &App) -> impl IntoElement {
    let store = store_entity.read(cx);
    let collapsed = store.sidebar_collapsed;
    let route = store.route;
    let route_seq = store.route_transition_seq;
    let queue_count = store.queue.len();
    let history_count = store.history.len();
    let storage = store.storage.clone();

    let theme = cx.theme();
    let sidebar_bg = theme.colors.sidebar;
    let sidebar_fg = theme.colors.sidebar_foreground;
    let sidebar_border = theme.colors.sidebar_border;
    let sidebar_accent = theme.colors.sidebar_accent;
    let sidebar_accent_fg = theme.colors.sidebar_accent_foreground;
    let sidebar_primary = theme.colors.sidebar_primary;
    let sidebar_primary_fg = theme.colors.sidebar_primary_foreground;
    let muted_fg = theme.colors.muted_foreground;

    let app_name = rust_i18n::t!("app.name").to_string();
    let app_tagline = rust_i18n::t!("app.tagline").to_string();
    let app_version = format!("v{CURRENT_VERSION}");
    let open_folder_label = rust_i18n::t!("sidebar.open_folder").to_string();
    let storage_title = rust_i18n::t!("sidebar.storage_title").to_string();
    let storage_bytes = storage.total_bytes.format_bytes();
    let files_count_label =
        rust_i18n::t!("sidebar.files_count", count = storage.file_count).to_string();
    let media_breakdown_label = rust_i18n::t!(
        "sidebar.media_breakdown",
        audio = storage.audio_count,
        video = storage.video_count
    )
    .to_string();

    let nav_items: Vec<(AppRoute, String, IconName, Option<usize>)> = vec![
        (
            AppRoute::Dashboard,
            rust_i18n::t!("nav.dashboard").to_string(),
            IconName::ArrowDown,
            (queue_count > 0).then_some(queue_count),
        ),
        (
            AppRoute::Library,
            rust_i18n::t!("nav.library").to_string(),
            IconName::FolderOpen,
            (history_count > 0).then_some(history_count),
        ),
        (
            AppRoute::BatchImport,
            rust_i18n::t!("nav.batch_import").to_string(),
            IconName::GalleryVerticalEnd,
            None,
        ),
        (
            AppRoute::Settings,
            rust_i18n::t!("nav.settings").to_string(),
            IconName::Settings,
            None,
        ),
    ];

    let store_handle = store_entity.clone();
    let target_phase: f32 = if collapsed { 0.0 } else { 1.0 };

    div()
        .h_full()
        .flex_shrink_0()
        .overflow_hidden()
        .flex()
        .flex_col()
        .bg(sidebar_bg)
        .text_color(sidebar_fg)
        .border_r_1()
        .border_color(sidebar_border)
        .with_spring(
            "sidebar-width-spring",
            SpringAnimation::new(SPRING_SIDEBAR)
                .to(target_phase)
                .from(0.0_f32)
                .with_epsilon(0.005),
            move |sidebar, phase: f32| {
                let t = phase.clamp(0.0, 1.0);
                let width = SIDEBAR_COLLAPSED_W + (SIDEBAR_EXPANDED_W - SIDEBAR_COLLAPSED_W) * t;
                let label_opacity = ((t - 0.16) / 0.84).clamp(0.0, 1.0);
                let label_shift_x = -12.0 * (1.0 - t);
                let show_labels = t > 0.04;

                let footer_content: AnyElement = if t >= 0.45 {
                    let expanded_opacity = ((t - 0.45) / 0.55).clamp(0.0, 1.0);
                    let footer_store = store_handle.clone();
                    div()
                        .relative()
                        .top(px(8.0 * (1.0 - expanded_opacity)))
                        .opacity(expanded_opacity)
                        .p_3()
                        .rounded(px(10.0))
                        .bg(sidebar_accent)
                        .border_1()
                        .border_color(sidebar_border)
                        .flex()
                        .flex_col()
                        .gap_2()
                        .overflow_hidden()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(sidebar_fg)
                                        .child(Icon::new(IconName::HardDrive).size(px(14.0)))
                                        .child(storage_title),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(sidebar_fg)
                                        .child(storage_bytes),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(files_count_label)
                                .child(media_breakdown_label),
                        )
                        .child(
                            Button::new("sidebar-open-folder")
                                .secondary()
                                .outline()
                                .small()
                                .w_full()
                                .icon(Icon::new(IconName::ExternalLink))
                                .label(open_folder_label)
                                .on_click(move |_ev, _window, cx| {
                                    footer_store.read(cx).open_download_folder();
                                }),
                        )
                        .into_any_element()
                } else {
                    let collapsed_opacity = ((0.45 - t) / 0.45).clamp(0.0, 1.0);
                    let footer_store = store_handle.clone();
                    div()
                        .opacity(collapsed_opacity)
                        .flex()
                        .justify_center()
                        .child(
                            Button::new("sidebar-open-folder-icon")
                                .ghost()
                                .small()
                                .icon(Icon::new(IconName::FolderOpen))
                                .tooltip(open_folder_label)
                                .on_click(move |_ev, _window, cx| {
                                    footer_store.read(cx).open_download_folder();
                                }),
                        )
                        .into_any_element()
                };

                sidebar
                    .w(px(width))
                    .child(
                        // Brand Header — 36px icon stays pinned at left=16px (exact center of 68px rail)
                        div()
                            .h(px(60.0))
                            .pl(px(16.0))
                            .pr(px(12.0))
                            .flex()
                            .items_center()
                            .gap_3()
                            .overflow_hidden()
                            .border_b_1()
                            .border_color(sidebar_border)
                            .child(
                                div()
                                    .size(px(36.0))
                                    .rounded(px(10.0))
                                    .bg(sidebar_primary)
                                    .text_color(sidebar_primary_fg)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .child(Icon::new(AssetIcon::AudioWaveform).size(px(18.0))),
                            )
                            .when(show_labels, |this| {
                                this.child(
                                    div()
                                        .relative()
                                        .left(px(label_shift_x))
                                        .opacity(label_opacity)
                                        .flex()
                                        .flex_col()
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(sidebar_fg)
                                                        .truncate()
                                                        .child(app_name),
                                                )
                                                .child(
                                                    div()
                                                        .px(px(6.0))
                                                        .py(px(1.0))
                                                        .rounded(px(999.0))
                                                        .bg(sidebar_accent)
                                                        .border_1()
                                                        .border_color(sidebar_border)
                                                        .text_xs()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(muted_fg)
                                                        .flex_shrink_0()
                                                        .child(app_version),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(muted_fg)
                                                .truncate()
                                                .child(app_tagline),
                                        ),
                                )
                            }),
                    )
                    .child(
                        // Primary Navigation — 16px icons pinned at pl=14px inside p_3 (12+14+16+14+12 = 68px)
                        div().flex_1().p_3().flex().flex_col().gap_1().children(
                            nav_items.into_iter().enumerate().map(
                                |(idx, (item_route, label, icon_name, badge))| {
                                    let is_active = route == item_route;
                                    let nav_store = store_handle.clone();

                                    div()
                                        .id(SharedString::from(format!("sidebar-nav-{idx}")))
                                        .relative()
                                        .w_full()
                                        .h(px(38.0))
                                        .pl(px(14.0))
                                        .pr(px(10.0))
                                        .rounded(px(8.0))
                                        .overflow_hidden()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .cursor_pointer()
                                        .when(is_active, |d| {
                                            d.bg(sidebar_accent)
                                                .text_color(sidebar_accent_fg)
                                                .font_weight(FontWeight::MEDIUM)
                                        })
                                        .when(!is_active, |d| {
                                            d.text_color(muted_fg).hover(|h| {
                                                h.bg(sidebar_accent).text_color(sidebar_fg)
                                            })
                                        })
                                        .on_click(move |_ev, _window, cx| {
                                            nav_store
                                                .update(cx, |s, cx| s.set_route(item_route, cx));
                                        })
                                        // Animated left active route indicator bar
                                        .when(is_active, |d| {
                                            d.child(
                                            div()
                                                .absolute()
                                                .left(px(0.0))
                                                .top_0()
                                                .bottom_0()
                                                .flex()
                                                .items_center()
                                                .child(
                                                    div()
                                                        .w(px(3.0))
                                                        .rounded(px(999.0))
                                                        .bg(sidebar_primary)
                                                        .with_animation(
                                                            SharedString::from(format!(
                                                                "nav-indicator-{idx}-{route_seq}"
                                                            )),
                                                            Animation::new(Duration::from_millis(
                                                                PANEL_ENTRANCE_MS,
                                                            ))
                                                            .with_easing(ease_out_cubic),
                                                            |bar, delta| {
                                                                let p = delta.clamp(0.0, 1.0);
                                                                bar.h(px(4.0 + 16.0 * p)).opacity(p)
                                                            },
                                                        ),
                                                ),
                                        )
                                        })
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_3()
                                                .overflow_hidden()
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .flex()
                                                        .items_center()
                                                        .child(Icon::new(icon_name).size(px(16.0))),
                                                )
                                                .when(show_labels, |d| {
                                                    d.child(
                                                        div()
                                                            .relative()
                                                            .left(px(label_shift_x))
                                                            .opacity(label_opacity)
                                                            .text_sm()
                                                            .truncate()
                                                            .child(label),
                                                    )
                                                }),
                                        )
                                        .when(show_labels, |d| {
                                            d.when_some(badge, |d, count| {
                                                d.child(
                                                    div()
                                                        .relative()
                                                        .left(px(label_shift_x))
                                                        .opacity(label_opacity)
                                                        .px_2()
                                                        .py(px(2.0))
                                                        .rounded(px(999.0))
                                                        .flex_shrink_0()
                                                        .bg(if is_active {
                                                            sidebar_primary
                                                        } else {
                                                            sidebar_border
                                                        })
                                                        .text_color(if is_active {
                                                            sidebar_primary_fg
                                                        } else {
                                                            sidebar_fg
                                                        })
                                                        .text_xs()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .child(count.to_string()),
                                                )
                                            })
                                        })
                                },
                            ),
                        ),
                    )
                    .child(
                        // Storage Footer Card (cross-fades cleanly with spring phase `t`)
                        div()
                            .p_3()
                            .border_t_1()
                            .border_color(sidebar_border)
                            .child(footer_content),
                    )
            },
        )
}
