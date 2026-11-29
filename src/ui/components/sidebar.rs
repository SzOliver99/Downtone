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
use crate::ui::state::{AppRoute, AppStore};

/// Renders the cURLFetch-inspired left navigation sidebar with collapsible mode,
/// active queue badge, and local storage footer card.
pub fn render_sidebar(store_entity: &Entity<AppStore>, cx: &App) -> impl IntoElement {
    let store = store_entity.read(cx);
    let collapsed = store.sidebar_collapsed;
    let route = store.route;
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

    let width = if collapsed { px(68.0) } else { px(248.0) };

    let nav_items: Vec<(AppRoute, String, Icon, Option<usize>)> = vec![
        (
            AppRoute::Dashboard,
            rust_i18n::t!("nav.dashboard").to_string(),
            Icon::new(IconName::ArrowDown),
            (queue_count > 0).then_some(queue_count),
        ),
        (
            AppRoute::Library,
            rust_i18n::t!("nav.library").to_string(),
            Icon::new(IconName::FolderOpen),
            (history_count > 0).then_some(history_count),
        ),
        (
            AppRoute::BatchImport,
            rust_i18n::t!("nav.batch_import").to_string(),
            Icon::new(IconName::GalleryVerticalEnd),
            None,
        ),
        (
            AppRoute::Settings,
            rust_i18n::t!("nav.settings").to_string(),
            Icon::new(IconName::Settings),
            None,
        ),
    ];

    div()
        .w(width)
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .bg(sidebar_bg)
        .text_color(sidebar_fg)
        .border_r_1()
        .border_color(sidebar_border)
        .child(
            // Brand Header
            div()
                .h(px(60.0))
                .px(if collapsed { px(14.0) } else { px(16.0) })
                .flex()
                .items_center()
                .gap_3()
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
                .when(!collapsed, |this| {
                    this.child(
                        div()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(sidebar_fg)
                                    .child(rust_i18n::t!("app.name").to_string()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .truncate()
                                    .child(rust_i18n::t!("app.tagline").to_string()),
                            ),
                    )
                }),
        )
        .child(
            // Primary Navigation
            div()
                .flex_1()
                .p_3()
                .flex()
                .flex_col()
                .gap_1()
                .children(nav_items.into_iter().enumerate().map(|(idx, (item_route, label, icon, badge))| {
                    let is_active = route == item_route;
                    let store_handle = store_entity.clone();

                    div()
                        .id(SharedString::from(format!("sidebar-nav-{idx}")))
                        .w_full()
                        .h(px(38.0))
                        .px(if collapsed { px(0.0) } else { px(12.0) })
                        .rounded(px(8.0))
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
                            d.text_color(muted_fg)
                                .hover(|h| h.bg(sidebar_accent).text_color(sidebar_fg))
                        })
                        .on_click(move |_ev, _window, cx| {
                            store_handle.update(cx, |s, cx| s.set_route(item_route, cx));
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .when(collapsed, |d| d.w_full().justify_center())
                                .child(icon.size(px(16.0)))
                                .when(!collapsed, |d| d.child(div().text_sm().child(label))),
                        )
                        .when(!collapsed, |d| {
                            d.when_some(badge, |d, count| {
                                d.child(
                                    div()
                                        .px_2()
                                        .py(px(2.0))
                                        .rounded(px(999.0))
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
                })),
        )
        .child(
            // Storage Footer Card
            div()
                .p_3()
                .border_t_1()
                .border_color(sidebar_border)
                .child(if collapsed {
                    let store_handle = store_entity.clone();
                    div().flex().justify_center().child(
                        Button::new("sidebar-open-folder-icon")
                            .ghost()
                            .small()
                            .icon(Icon::new(IconName::FolderOpen))
                            .tooltip(rust_i18n::t!("sidebar.open_folder").to_string())
                            .on_click(move |_ev, _window, cx| {
                                store_handle.read(cx).open_download_folder();
                            }),
                    )
                } else {
                    let store_handle = store_entity.clone();
                    div()
                        .p_3()
                        .rounded(px(10.0))
                        .bg(sidebar_accent)
                        .border_1()
                        .border_color(sidebar_border)
                        .flex()
                        .flex_col()
                        .gap_2()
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
                                        .child(rust_i18n::t!("sidebar.storage_title").to_string()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(sidebar_fg)
                                        .child(storage.total_bytes.format_bytes()),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(
                                    rust_i18n::t!("sidebar.files_count", count = storage.file_count)
                                        .to_string(),
                                )
                                .child(
                                    rust_i18n::t!(
                                        "sidebar.media_breakdown",
                                        audio = storage.audio_count,
                                        video = storage.video_count
                                    )
                                    .to_string(),
                                ),
                        )
                        .child(
                            Button::new("sidebar-open-folder")
                                .secondary()
                                .outline()
                                .small()
                                .w_full()
                                .icon(Icon::new(IconName::ExternalLink))
                                .label(rust_i18n::t!("sidebar.open_folder").to_string())
                                .on_click(move |_ev, _window, cx| {
                                    store_handle.read(cx).open_download_folder();
                                }),
                        )
                }),
        )
}
