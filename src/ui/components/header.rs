use gpui_kit::{
    assets::IconName as AssetIcon,
    component::{
        ActiveTheme, Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
        input::{Input, InputState},
        spinner::Spinner,
    },
    prelude::FluentBuilder,
    *,
};

use crate::core::models::{ByteFormat, DurationFormat, MediaKind, SearchSource};
use crate::core::service::LoadingPhase;
use crate::ui::components::new_download_modal::open_new_download_modal;
use crate::ui::motion::{PANEL_ENTRANCE_MS, fade_in, fade_slide_in, pulse_opacity};
use crate::ui::state::AppStore;

/// Renders the sticky top bar matching cURLFetch: sidebar toggle, global search input with
/// a pixel-matched floating dropdown directly underneath it, live bandwidth/loading status pill,
/// and `+ New Download` primary CTA.
pub fn render_header(
    store_entity: &Entity<AppStore>,
    search_input: &Entity<InputState>,
    cx: &App,
) -> impl IntoElement {
    let store = store_entity.read(cx);
    let collapsed = store.sidebar_collapsed;
    let active_count = store.active_download_count;
    let total_speed_bps = store.total_speed_bps;
    let queue_loading = store.queue_loading.clone();

    let theme = cx.theme();
    let bg = theme.colors.background;
    let border = theme.colors.border;
    let muted = theme.colors.muted;
    let muted_fg = theme.colors.muted_foreground;
    let fg = theme.colors.foreground;
    let success = theme.colors.success;
    let accent = theme.colors.sidebar_primary;

    let toggle_store = store_entity.clone();
    let modal_store = store_entity.clone();
    let dropdown_panel = render_search_dropdown_panel(store_entity, cx);

    let speed_pill: AnyElement = if queue_loading.is_loading() {
        let loading_label = match &queue_loading.phase {
            Some(LoadingPhase::QueuingTracks { processed, total }) if *total > 1 => {
                rust_i18n::t!("header.queuing_tracks", current = processed, total = total)
                    .to_string()
            }
            _ => rust_i18n::t!("header.loading_playlist").to_string(),
        };
        let pill_text = if active_count > 0 {
            if total_speed_bps > 0.0 {
                format!(
                    "{loading_label} · {} · {}",
                    rust_i18n::t!("header.active_count", count = active_count),
                    total_speed_bps.format_speed()
                )
            } else {
                format!(
                    "{loading_label} · {}",
                    rust_i18n::t!("header.active_count", count = active_count)
                )
            }
        } else {
            loading_label
        };
        fade_in(
            div()
                .px_3()
                .h(px(30.0))
                .rounded(px(999.0))
                .bg(muted)
                .border_1()
                .border_color(accent.opacity(0.55))
                .flex()
                .items_center()
                .gap_2()
                .child(Spinner::new().xsmall().color(accent))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .child(pill_text),
                ),
            "header-pill-loading",
            PANEL_ENTRANCE_MS,
        )
        .into_any_element()
    } else if active_count > 0 {
        let speed_text = if total_speed_bps > 0.0 {
            format!(
                "{} · {}",
                rust_i18n::t!("header.active_count", count = active_count),
                total_speed_bps.format_speed()
            )
        } else {
            rust_i18n::t!("header.active_count", count = active_count).to_string()
        };
        fade_in(
            div()
                .px_3()
                .h(px(30.0))
                .rounded(px(999.0))
                .bg(muted)
                .border_1()
                .border_color(success.opacity(0.45))
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .relative()
                        .size(px(12.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(pulse_opacity(
                            div()
                                .absolute()
                                .size(px(12.0))
                                .rounded(px(999.0))
                                .bg(success.opacity(0.35)),
                            "header-active-halo",
                            0.15,
                            0.85,
                        ))
                        .child(pulse_opacity(
                            div().size(px(7.0)).rounded(px(999.0)).bg(success),
                            "header-active-dot",
                            0.65,
                            1.0,
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .child(speed_text),
                ),
            "header-pill-active",
            PANEL_ENTRANCE_MS,
        )
        .into_any_element()
    } else {
        fade_in(
            div()
                .px_3()
                .h(px(30.0))
                .rounded(px(999.0))
                .bg(muted)
                .border_1()
                .border_color(border)
                .flex()
                .items_center()
                .gap_2()
                .child(div().size(px(7.0)).rounded(px(999.0)).bg(muted_fg))
                .child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(rust_i18n::t!("header.idle").to_string()),
                ),
            "header-pill-idle",
            PANEL_ENTRANCE_MS,
        )
        .into_any_element()
    };

    div()
        .h(px(60.0))
        .w_full()
        .px_5()
        .bg(bg)
        .border_b_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            // Left: Sidebar toggle + Search bar (with exact-width deferred dropdown anchored to input)
            div()
                .flex()
                .items_center()
                .gap_3()
                .flex_1()
                .min_w_0()
                .max_w(px(540.0))
                .child(
                    Button::new("header-sidebar-toggle")
                        .ghost()
                        .small()
                        .icon(Icon::new(if collapsed {
                            IconName::PanelLeftOpen
                        } else {
                            IconName::PanelLeftClose
                        }))
                        .tooltip(
                            if collapsed {
                                rust_i18n::t!("sidebar.expand")
                            } else {
                                rust_i18n::t!("sidebar.collapse")
                            }
                            .to_string(),
                        )
                        .on_click(move |_ev, _window, cx| {
                            toggle_store.update(cx, |s, cx| s.toggle_sidebar(cx));
                        }),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w(px(180.0))
                        .on_mouse_down(MouseButton::Left, |_ev, _window, cx| {
                            cx.stop_propagation();
                        })
                        .child(crate::ui::blur_on_click_out(
                            search_input,
                            Input::new(search_input).cleanable(true).prefix(
                                Icon::new(IconName::Search)
                                    .size(px(15.0))
                                    .text_color(muted_fg),
                            ),
                        ))
                        .when_some(dropdown_panel, |d, panel| {
                            d.child(deferred(panel).with_priority(10))
                        }),
                ),
        )
        .child(
            // Right: Live Status/Loading Pill + Primary CTA
            div()
                .flex()
                .items_center()
                .gap_3()
                .flex_shrink_0()
                .child(speed_pill)
                .child(
                    Button::new("header-new-download-btn")
                        .primary()
                        .icon(Icon::new(IconName::Plus))
                        .label(rust_i18n::t!("header.new_download").to_string())
                        .on_click(move |_ev, window, cx| {
                            open_new_download_modal(modal_store.clone(), window, cx);
                        }),
                ),
        )
}

/// Renders the floating search dropdown directly anchored to the search input wrapper (`left_0().w_full()`),
/// matching the search input's exact width at every window size.
fn render_search_dropdown_panel(store_entity: &Entity<AppStore>, cx: &App) -> Option<AnyElement> {
    let store = store_entity.read(cx);
    if !store.online_search.open {
        return None;
    }

    let source = store.search_source;
    let loading = store.online_search.loading;
    let results = store.online_search.results.clone();
    let queued_urls = store.online_search.queued_urls.clone();
    let error = store.online_search.error.clone();
    let query_display = store.search_query.trim().to_string();

    let theme = cx.theme();
    let surface = theme.colors.table;
    let head_bg = theme.colors.table_head;
    let muted = theme.colors.muted;
    let border = theme.colors.border;
    let row_border = theme.colors.table_row_border;
    let fg = theme.colors.foreground;
    let muted_fg = theme.colors.muted_foreground;
    let accent = theme.colors.sidebar_primary;
    let accent_fg = theme.colors.sidebar_primary_foreground;
    let hover_bg = theme.colors.secondary;
    let success = theme.colors.success;
    let danger = theme.colors.danger;

    let close_store = store_entity.clone();

    let source_name = match source {
        SearchSource::YouTube => rust_i18n::t!("header.source_youtube").to_string(),
        SearchSource::Music => rust_i18n::t!("header.source_music").to_string(),
        SearchSource::Local => rust_i18n::t!("header.source_local").to_string(),
    };

    let source_tab = |src: SearchSource, label: String| {
        let active = source == src;
        let src_store = store_entity.clone();
        div()
            .id(SharedString::from(format!("header-src-{}", src.as_str())))
            .px(px(10.0))
            .py(px(4.0))
            .rounded(px(5.0))
            .text_xs()
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .cursor_pointer()
            .when(active, |d| d.bg(accent).text_color(accent_fg))
            .when(!active, |d| {
                d.text_color(muted_fg)
                    .hover(move |h| h.bg(hover_bg).text_color(fg))
            })
            .on_click(move |_ev, _window, cx| {
                src_store.update(cx, |s, cx| s.set_search_source(src, cx));
            })
            .child(label)
    };

    let status_text = if !source.is_online() {
        String::new()
    } else if loading {
        rust_i18n::t!("header.searching", source = &source_name).to_string()
    } else if error.is_some() {
        rust_i18n::t!("header.search_error_label").to_string()
    } else if query_display.len() < 2 {
        String::new()
    } else {
        rust_i18n::t!("header.search_results_count", count = results.len()).to_string()
    };

    let body: AnyElement = if !source.is_online() {
        div()
            .py_3()
            .px_3()
            .text_xs()
            .text_color(muted_fg)
            .child(rust_i18n::t!("header.search_local_hint").to_string())
            .into_any_element()
    } else if query_display.len() < 2 {
        div()
            .py_3()
            .px_3()
            .text_xs()
            .text_color(muted_fg)
            .child(rust_i18n::t!("header.search_type_hint", source = &source_name).to_string())
            .into_any_element()
    } else if loading && results.is_empty() {
        div()
            .py_5()
            .px_4()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .text_xs()
            .text_color(muted_fg)
            .child(Icon::new(IconName::Search).size(px(14.0)))
            .child(rust_i18n::t!("header.searching", source = &source_name).to_string())
            .into_any_element()
    } else if let Some(err) = error {
        div()
            .p_3()
            .text_xs()
            .text_color(danger)
            .child(err)
            .into_any_element()
    } else if results.is_empty() {
        div()
            .py_5()
            .px_4()
            .text_center()
            .text_xs()
            .text_color(muted_fg)
            .child(rust_i18n::t!("header.search_no_results", query = query_display).to_string())
            .into_any_element()
    } else {
        let rows: Vec<AnyElement> = results
            .into_iter()
            .enumerate()
            .map(|(idx, track)| {
                let is_queued = queued_urls.contains(&track.url);
                let audio_store = store_entity.clone();
                let video_store = store_entity.clone();
                let track_audio = track.clone();
                let track_video = track.clone();

                let subtitle = match (
                    track.uploader.as_deref().filter(|s| !s.trim().is_empty()),
                    track.duration_secs.filter(|d| *d > 0),
                ) {
                    (Some(artist), Some(dur)) => format!("{artist} · {}", dur.format_duration()),
                    (Some(artist), None) => artist.to_string(),
                    (None, Some(dur)) => dur.format_duration(),
                    (None, None) => track.url.clone(),
                };

                let row_icon: AnyElement = if source == SearchSource::Music {
                    Icon::new(AssetIcon::AudioLines)
                        .size(px(14.0))
                        .text_color(accent)
                        .into_any_element()
                } else {
                    Icon::new(IconName::Play)
                        .size(px(14.0))
                        .text_color(accent)
                        .into_any_element()
                };

                div()
                    .id(SharedString::from(format!("header-search-row-{idx}")))
                    .w_full()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(row_border)
                    .hover(move |h| h.bg(muted))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .size(px(28.0))
                                    .rounded(px(6.0))
                                    .bg(accent.opacity(0.14))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .child(row_icon),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(1.0))
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(fg)
                                            .truncate()
                                            .child(track.title),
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
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .flex_shrink_0()
                            .when(is_queued, |d| {
                                d.child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .rounded(px(5.0))
                                        .bg(success.opacity(0.16))
                                        .text_color(success)
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(rust_i18n::t!("header.search_queued").to_string()),
                                )
                            })
                            .child(
                                Button::new(SharedString::from(format!(
                                    "header-search-audio-{idx}"
                                )))
                                .primary()
                                .xsmall()
                                .rounded(px(6.0))
                                .icon(Icon::new(AssetIcon::AudioLines))
                                .label(rust_i18n::t!("modal.mode_audio").to_string())
                                .on_click(
                                    move |_ev, _window, cx| {
                                        audio_store.update(cx, |s, cx| {
                                            s.queue_search_result(
                                                track_audio.clone(),
                                                MediaKind::Audio,
                                                cx,
                                            );
                                        });
                                    },
                                ),
                            )
                            .when(source == SearchSource::YouTube, |d| {
                                d.child(
                                    Button::new(SharedString::from(format!(
                                        "header-search-video-{idx}"
                                    )))
                                    .secondary()
                                    .outline()
                                    .xsmall()
                                    .rounded(px(6.0))
                                    .icon(Icon::new(IconName::Play))
                                    .label(rust_i18n::t!("modal.mode_video").to_string())
                                    .on_click(
                                        move |_ev, _window, cx| {
                                            video_store.update(cx, |s, cx| {
                                                s.queue_search_result(
                                                    track_video.clone(),
                                                    MediaKind::Video,
                                                    cx,
                                                );
                                            });
                                        },
                                    ),
                                )
                            }),
                    )
                    .into_any_element()
            })
            .collect();

        div()
            .id("header-search-results-scroll")
            .w_full()
            .max_h(px(360.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .children(rows)
            .into_any_element()
    };

    Some(
        div()
            .absolute()
            .top_full()
            .left_0()
            .w_full()
            .pt(px(6.0))
            .on_mouse_down(MouseButton::Left, |_ev, _window, cx| {
                cx.stop_propagation();
            })
            .child(fade_slide_in(
                div()
                    .w_full()
                    .rounded(px(10.0))
                    .bg(surface)
                    .border_1()
                    .border_color(border)
                    .shadow_lg()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    // Dropdown Top Bar: Source Switcher (YouTube | Music | Local) + Status + Close
                    .child(
                        div()
                            .w_full()
                            .px_3()
                            .py(px(6.0))
                            .bg(head_bg)
                            .border_b_1()
                            .border_color(border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .p(px(2.0))
                                    .rounded(px(7.0))
                                    .bg(muted)
                                    .border_1()
                                    .border_color(border)
                                    .flex()
                                    .items_center()
                                    .gap(px(2.0))
                                    .child(source_tab(
                                        SearchSource::YouTube,
                                        rust_i18n::t!("header.source_youtube").to_string(),
                                    ))
                                    .child(source_tab(
                                        SearchSource::Music,
                                        rust_i18n::t!("header.source_music").to_string(),
                                    ))
                                    .child(source_tab(
                                        SearchSource::Local,
                                        rust_i18n::t!("header.source_local").to_string(),
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .when(!status_text.is_empty(), |d| {
                                        d.child(
                                            div().text_xs().text_color(muted_fg).child(status_text),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id("header-search-close")
                                            .size(px(22.0))
                                            .rounded(px(5.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .text_color(muted_fg)
                                            .hover(move |h| h.bg(hover_bg).text_color(fg))
                                            .on_click(move |_ev, _window, cx| {
                                                close_store.update(cx, |s, cx| {
                                                    s.close_search_dropdown(cx);
                                                });
                                            })
                                            .child(Icon::new(IconName::Close).size(px(12.0))),
                                    ),
                            ),
                    )
                    .child(body),
                "header-search-dropdown-panel",
                -6.0,
                PANEL_ENTRANCE_MS,
            ))
            .into_any_element(),
    )
}
