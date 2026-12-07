use gpui_kit::{
    assets::IconName as AssetIcon,
    component::{
        ActiveTheme, Disableable, Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
    },
    *,
};

use crate::core::models::{
    ByteFormat, DownloadFormat, DownloadOptions, DownloadQuality, DurationFormat, MediaKind,
};
use crate::core::service::EngineCommand;
use crate::ui::motion::{PANEL_ENTRANCE_MS, fade_slide_in};
use crate::ui::state::{AppRoute, AppStore, LibraryFilter};

const LIBRARY_ROW_HEIGHT: f32 = 64.0;

/// Renders the Downloaded Library page with All / Audio / Video filtering,
/// quick Play / Open Folder / Re-download / Delete actions, virtualized with `uniform_list`.
pub fn render_library(store_entity: &Entity<AppStore>, cx: &App) -> impl IntoElement {
    let store = store_entity.read(cx);
    let filter = store.library_filter;
    let filtered_indices = store.filtered_history_indices();
    let has_any = !store.history.is_empty();

    let theme = cx.theme();
    let fg = theme.colors.foreground;
    let muted = theme.colors.muted;
    let muted_fg = theme.colors.muted_foreground;
    let border = theme.colors.border;
    let table_bg = theme.colors.table;

    let filter_all_store = store_entity.clone();
    let filter_audio_store = store_entity.clone();
    let filter_video_store = store_entity.clone();
    let clear_store = store_entity.clone();
    let list_store = store_entity.clone();

    div()
        .w_full()
        .h_full()
        .min_h_0()
        .flex()
        .flex_col()
        .gap_5()
        // Page Header + Filter Pills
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
                                .child(rust_i18n::t!("library.title").to_string()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(rust_i18n::t!("library.subtitle").to_string()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child({
                            let btn = Button::new("lib-filter-all")
                                .small()
                                .label(rust_i18n::t!("library.filter_all").to_string())
                                .on_click(move |_ev, _window, cx| {
                                    filter_all_store.update(cx, |s, cx| {
                                        s.set_library_filter(LibraryFilter::All, cx)
                                    });
                                });
                            if filter == LibraryFilter::All {
                                btn.primary()
                            } else {
                                btn.secondary().outline()
                            }
                        })
                        .child({
                            let btn = Button::new("lib-filter-audio")
                                .small()
                                .icon(Icon::new(AssetIcon::AudioLines))
                                .label(rust_i18n::t!("library.filter_audio").to_string())
                                .on_click(move |_ev, _window, cx| {
                                    filter_audio_store.update(cx, |s, cx| {
                                        s.set_library_filter(LibraryFilter::Audio, cx);
                                    });
                                });
                            if filter == LibraryFilter::Audio {
                                btn.primary()
                            } else {
                                btn.secondary().outline()
                            }
                        })
                        .child({
                            let btn = Button::new("lib-filter-video")
                                .small()
                                .icon(Icon::new(IconName::Play))
                                .label(rust_i18n::t!("library.filter_video").to_string())
                                .on_click(move |_ev, _window, cx| {
                                    filter_video_store.update(cx, |s, cx| {
                                        s.set_library_filter(LibraryFilter::Video, cx);
                                    });
                                });
                            if filter == LibraryFilter::Video {
                                btn.primary()
                            } else {
                                btn.secondary().outline()
                            }
                        })
                        .child(
                            Button::new("lib-clear-history")
                                .ghost()
                                .small()
                                .disabled(!has_any)
                                .icon(Icon::new(IconName::Delete))
                                .label(rust_i18n::t!("library.clear_history").to_string())
                                .on_click(move |_ev, _window, cx| {
                                    clear_store
                                        .read(cx)
                                        .orchestrator
                                        .send(EngineCommand::ClearHistory);
                                }),
                        ),
                ),
        )
        // Virtualized Content List or Empty State
        .child(if filtered_indices.is_empty() {
            fade_slide_in(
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
                            .child(Icon::new(IconName::FolderOpen).size(px(22.0))),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .child(rust_i18n::t!("library.empty_title").to_string()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(rust_i18n::t!("library.empty_desc").to_string()),
                    ),
                SharedString::from(format!("library-empty-state-{filter:?}")),
                14.0,
                PANEL_ENTRANCE_MS,
            )
            .into_any_element()
        } else {
            let row_count = filtered_indices.len();
            div()
                .w_full()
                .flex_1()
                .min_h(px(240.0))
                .rounded(px(12.0))
                .bg(table_bg)
                .border_1()
                .border_color(border)
                .overflow_hidden()
                .child(
                    uniform_list("library-list", row_count, move |range, _window, cx| {
                        let store = list_store.read(cx);
                        let theme = cx.theme();
                        let fg = theme.colors.foreground;
                        let muted = theme.colors.muted;
                        let muted_fg = theme.colors.muted_foreground;
                        let border = theme.colors.border;
                        let hover_bg = theme.colors.table_hover;
                        let row_border = theme.colors.table_row_border;
                        let info = theme.colors.info;
                        let progress_bar = theme.colors.progress_bar;
                        let warning = theme.colors.warning;

                        range
                            .filter_map(|visible_idx| {
                                let hist_idx = *filtered_indices.get(visible_idx)?;
                                let entry = store.history.get(hist_idx)?;

                                let entry_id = entry.id;
                                let title = entry.title.clone();
                                let url = entry.url.clone();
                                let media_kind = entry.media_kind;
                                let is_video = media_kind == MediaKind::Video;
                                let format_str = entry.format.to_ascii_uppercase();
                                let format_raw = entry.format.clone();
                                let quality_raw = entry.quality.clone();
                                let output_path = entry.output_path.clone();
                                let file_exists =
                                    !output_path.as_os_str().is_empty() && output_path.exists();

                                let mut meta_parts = Vec::new();
                                if let Some(up) = &entry.uploader {
                                    meta_parts.push(up.clone());
                                }
                                if let Some(dur) = entry.duration_secs {
                                    meta_parts.push(dur.format_duration());
                                }
                                if let Some(sz) = entry.file_size_bytes {
                                    meta_parts.push(sz.format_bytes());
                                }
                                if !file_exists && !output_path.as_os_str().is_empty() {
                                    meta_parts
                                        .push(rust_i18n::t!("library.file_missing").to_string());
                                }
                                let meta_line = if meta_parts.is_empty() {
                                    entry.url.clone()
                                } else {
                                    meta_parts.join(" · ")
                                };

                                let open_file_path = output_path.clone();
                                let open_dir_path = output_path.clone();
                                let redownload_store = list_store.clone();
                                let delete_store = list_store.clone();

                                Some(
                                    div()
                                        .id(SharedString::from(format!("lib-row-{entry_id}")))
                                        .w_full()
                                        .h(px(LIBRARY_ROW_HEIGHT))
                                        .px_4()
                                        .border_b_1()
                                        .border_color(row_border)
                                        .hover(move |h| h.bg(hover_bg))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_4()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(220.0))
                                                .flex()
                                                .items_center()
                                                .gap_3()
                                                .overflow_hidden()
                                                .child(
                                                    div()
                                                        .size(px(36.0))
                                                        .rounded(px(8.0))
                                                        .flex_shrink_0()
                                                        .bg(muted)
                                                        .border_1()
                                                        .border_color(border)
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_color(if is_video {
                                                            info
                                                        } else {
                                                            progress_bar
                                                        })
                                                        .child(if is_video {
                                                            Icon::new(IconName::Play).size(px(16.0))
                                                        } else {
                                                            Icon::new(AssetIcon::AudioLines)
                                                                .size(px(16.0))
                                                        }),
                                                )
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
                                                                .text_color(
                                                                    if !file_exists
                                                                        && !output_path
                                                                            .as_os_str()
                                                                            .is_empty()
                                                                    {
                                                                        warning
                                                                    } else {
                                                                        muted_fg
                                                                    },
                                                                )
                                                                .truncate()
                                                                .child(meta_line),
                                                        ),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .flex_shrink_0()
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
                                                        .child(format_str),
                                                )
                                                .child(
                                                    div()
                                                        .px_2()
                                                        .py(px(3.0))
                                                        .rounded(px(6.0))
                                                        .bg(muted)
                                                        .text_xs()
                                                        .text_color(muted_fg)
                                                        .child(quality_raw.clone()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .flex_shrink_0()
                                                .child(
                                                    Button::new(SharedString::from(format!(
                                                        "lib-play-{entry_id}"
                                                    )))
                                                    .ghost()
                                                    .small()
                                                    .disabled(!file_exists)
                                                    .icon(Icon::new(IconName::Play))
                                                    .tooltip(
                                                        rust_i18n::t!("library.open_file")
                                                            .to_string(),
                                                    )
                                                    .on_click(move |_ev, _window, _cx| {
                                                        AppStore::open_file_or_parent(
                                                            &open_file_path,
                                                            false,
                                                        );
                                                    }),
                                                )
                                                .child(
                                                    Button::new(SharedString::from(format!(
                                                        "lib-dir-{entry_id}"
                                                    )))
                                                    .ghost()
                                                    .small()
                                                    .disabled(output_path.as_os_str().is_empty())
                                                    .icon(Icon::new(IconName::Folder))
                                                    .tooltip(
                                                        rust_i18n::t!("library.open_folder")
                                                            .to_string(),
                                                    )
                                                    .on_click(move |_ev, _window, _cx| {
                                                        AppStore::open_file_or_parent(
                                                            &open_dir_path,
                                                            true,
                                                        );
                                                    }),
                                                )
                                                .child(
                                                    Button::new(SharedString::from(format!(
                                                        "lib-redl-{entry_id}"
                                                    )))
                                                    .ghost()
                                                    .small()
                                                    .icon(Icon::new(IconName::RotateCw))
                                                    .tooltip(
                                                        rust_i18n::t!("library.redownload")
                                                            .to_string(),
                                                    )
                                                    .on_click(move |_ev, _window, cx| {
                                                        redownload_store.update(cx, |s, cx| {
                                                            let opts = DownloadOptions {
                                                                media_kind,
                                                                format: DownloadFormat::from_db(
                                                                    media_kind,
                                                                    &format_raw,
                                                                ),
                                                                quality: DownloadQuality::from_db(
                                                                    media_kind,
                                                                    &quality_raw,
                                                                ),
                                                                embed_metadata: s
                                                                    .config
                                                                    .embed_metadata,
                                                                embed_thumbnail: s
                                                                    .config
                                                                    .embed_thumbnail,
                                                                embed_subtitles: s
                                                                    .config
                                                                    .embed_subtitles
                                                                    && media_kind
                                                                        == MediaKind::Video,
                                                                output_dir: None,
                                                            };
                                                            s.enqueue_single(
                                                                url.clone(),
                                                                opts,
                                                                true,
                                                                true,
                                                            );
                                                            s.set_route(AppRoute::Dashboard, cx);
                                                        });
                                                    }),
                                                )
                                                .child(
                                                    Button::new(SharedString::from(format!(
                                                        "lib-del-{entry_id}"
                                                    )))
                                                    .ghost()
                                                    .small()
                                                    .icon(Icon::new(IconName::Delete))
                                                    .tooltip(
                                                        rust_i18n::t!("library.delete").to_string(),
                                                    )
                                                    .on_click(move |_ev, _window, cx| {
                                                        delete_store.read(cx).orchestrator.send(
                                                            EngineCommand::DeleteHistoryItem(
                                                                entry_id,
                                                            ),
                                                        );
                                                    }),
                                                ),
                                        ),
                                )
                            })
                            .collect()
                    })
                    .size_full(),
                )
                .into_any_element()
        })
}
