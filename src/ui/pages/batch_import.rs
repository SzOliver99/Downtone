use gpui_kit::{
    assets::IconName as AssetIcon,
    component::{
        ActiveTheme, Disableable, Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
        input::{Input, InputState, Textarea, TextareaState},
    },
    prelude::FluentBuilder,
    *,
};

use crate::core::models::{
    AudioFormat, AudioQuality, DownloadFormat, DownloadQuality, DurationFormat, MediaKind,
    VideoFormat, VideoQuality,
};
use crate::ui::motion::{
    PANEL_ENTRANCE_MS, STAGGER_STEP_MS, fade_slide_in, fade_slide_in_delayed, fade_slide_x,
    stagger_delay_ms,
};
use crate::ui::state::AppStore;

const PLAYLIST_ROW_HEIGHT: f32 = 48.0;

/// Renders the Batch & Playlists page:
/// 1. Shared Audio / Video download preset bar
/// 2. Playlist Inspector with virtualized selectable track list (scales smoothly to 1000+ songs)
/// 3. Bulk multiline URL / YouTube ID importer
pub fn render_batch_import(
    store_entity: &Entity<AppStore>,
    playlist_input: &Entity<InputState>,
    bulk_textarea: &Entity<TextareaState>,
    cx: &App,
) -> impl IntoElement {
    let store = store_entity.read(cx);
    let route_seq = store.route_transition_seq;
    let preset = store.batch_preset.clone();
    let preview_loading = store.playlist_preview.loading;
    let preview_error = store.playlist_preview.error.clone();
    let selected_count = store.playlist_preview.selected_urls.len();
    let total_count = store.playlist_preview.tracks.len();

    let theme = cx.theme();
    let fg = theme.colors.foreground;
    let muted_fg = theme.colors.muted_foreground;
    let border = theme.colors.border;
    let table_bg = theme.colors.table;
    let danger = theme.colors.danger;

    let audio_mode_store = store_entity.clone();
    let video_mode_store = store_entity.clone();
    let inspect_store = store_entity.clone();
    let inspect_input = playlist_input.clone();
    let select_all_store = store_entity.clone();
    let select_none_store = store_entity.clone();
    let queue_sel_store = store_entity.clone();
    let list_store = store_entity.clone();
    let bulk_store = store_entity.clone();
    let bulk_area = bulk_textarea.clone();

    let format_pills = match preset.media_kind {
        MediaKind::Audio => fade_slide_x(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .children(AudioFormat::ALL.iter().copied().map(|fmt| {
                    let active = preset.format == DownloadFormat::Audio(fmt);
                    let store_h = store_entity.clone();
                    let btn =
                        Button::new(SharedString::from(format!("batch-afmt-{}", fmt.as_str())))
                            .small()
                            .label(fmt.label())
                            .on_click(move |_ev, _window, cx| {
                                store_h.update(cx, |s, cx| s.set_batch_audio_format(fmt, cx));
                            });
                    if active {
                        btn.primary()
                    } else {
                        btn.secondary().outline()
                    }
                })),
            "batch-fmt-audio",
            -10.0,
            PANEL_ENTRANCE_MS,
        )
        .into_any_element(),
        MediaKind::Video => fade_slide_x(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .children(VideoFormat::ALL.iter().copied().map(|fmt| {
                    let active = preset.format == DownloadFormat::Video(fmt);
                    let store_h = store_entity.clone();
                    let btn =
                        Button::new(SharedString::from(format!("batch-vfmt-{}", fmt.as_str())))
                            .small()
                            .label(fmt.label())
                            .on_click(move |_ev, _window, cx| {
                                store_h.update(cx, |s, cx| s.set_batch_video_format(fmt, cx));
                            });
                    if active {
                        btn.primary()
                    } else {
                        btn.secondary().outline()
                    }
                })),
            "batch-fmt-video",
            10.0,
            PANEL_ENTRANCE_MS,
        )
        .into_any_element(),
    };

    let quality_pills = match preset.media_kind {
        MediaKind::Audio => fade_slide_x(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .children(AudioQuality::ALL.iter().copied().map(|qual| {
                    let active = preset.quality == DownloadQuality::Audio(qual);
                    let store_h = store_entity.clone();
                    let btn =
                        Button::new(SharedString::from(format!("batch-aq-{}", qual.as_str())))
                            .small()
                            .label(qual.label())
                            .on_click(move |_ev, _window, cx| {
                                store_h.update(cx, |s, cx| s.set_batch_audio_quality(qual, cx));
                            });
                    if active {
                        btn.primary()
                    } else {
                        btn.secondary().outline()
                    }
                })),
            "batch-qual-audio",
            -10.0,
            PANEL_ENTRANCE_MS,
        )
        .into_any_element(),
        MediaKind::Video => fade_slide_x(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .children(VideoQuality::ALL.iter().copied().map(|qual| {
                    let active = preset.quality == DownloadQuality::Video(qual);
                    let store_h = store_entity.clone();
                    let btn =
                        Button::new(SharedString::from(format!("batch-vq-{}", qual.as_str())))
                            .small()
                            .label(qual.label())
                            .on_click(move |_ev, _window, cx| {
                                store_h.update(cx, |s, cx| s.set_batch_video_quality(qual, cx));
                            });
                    if active {
                        btn.primary()
                    } else {
                        btn.secondary().outline()
                    }
                })),
            "batch-qual-video",
            10.0,
            PANEL_ENTRANCE_MS,
        )
        .into_any_element(),
    };

    let list_height = ((total_count as f32) * PLAYLIST_ROW_HEIGHT).min(360.0);

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_5()
        // Page Header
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
                        .child(rust_i18n::t!("batch.title").to_string()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(rust_i18n::t!("batch.subtitle").to_string()),
                ),
        )
        // Preset Selector Card
        .child(fade_slide_in_delayed(
            div()
                .w_full()
                .p_4()
                .rounded(px(12.0))
                .bg(table_bg)
                .border_1()
                .border_color(border)
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child(rust_i18n::t!("batch.preset_title").to_string()),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_4()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child({
                                    let btn = Button::new("batch-mode-audio")
                                        .small()
                                        .icon(Icon::new(AssetIcon::AudioLines))
                                        .label(rust_i18n::t!("modal.mode_audio").to_string())
                                        .on_click(move |_ev, _window, cx| {
                                            audio_mode_store.update(cx, |s, cx| {
                                                s.set_batch_media_kind(MediaKind::Audio, cx);
                                            });
                                        });
                                    if preset.media_kind == MediaKind::Audio {
                                        btn.primary()
                                    } else {
                                        btn.secondary().outline()
                                    }
                                })
                                .child({
                                    let btn = Button::new("batch-mode-video")
                                        .small()
                                        .icon(Icon::new(IconName::Play))
                                        .label(rust_i18n::t!("modal.mode_video").to_string())
                                        .on_click(move |_ev, _window, cx| {
                                            video_mode_store.update(cx, |s, cx| {
                                                s.set_batch_media_kind(MediaKind::Video, cx);
                                            });
                                        });
                                    if preset.media_kind == MediaKind::Video {
                                        btn.primary()
                                    } else {
                                        btn.secondary().outline()
                                    }
                                }),
                        )
                        .child(format_pills)
                        .child(quality_pills),
                ),
            SharedString::from(format!("batch-card-0-{route_seq}")),
            16.0,
            stagger_delay_ms(0, STAGGER_STEP_MS),
            PANEL_ENTRANCE_MS,
        ))
        // Card 1: Playlist & Channel Inspector
        .child(fade_slide_in_delayed(
            div()
                .w_full()
                .p_5()
                .rounded(px(12.0))
                .bg(table_bg)
                .border_1()
                .border_color(border)
                .flex()
                .flex_col()
                .gap_4()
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
                                .child(rust_i18n::t!("batch.playlist_card_title").to_string()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(rust_i18n::t!("batch.playlist_card_desc").to_string()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().child(crate::ui::blur_on_click_out(
                            playlist_input,
                            Input::new(playlist_input).cleanable(true),
                        )))
                        .child(
                            Button::new("batch-inspect-btn")
                                .primary()
                                .loading(preview_loading)
                                .icon(Icon::new(IconName::Search))
                                .label(
                                    if preview_loading {
                                        rust_i18n::t!("batch.inspecting")
                                    } else {
                                        rust_i18n::t!("batch.inspect_btn")
                                    }
                                    .to_string(),
                                )
                                .on_click(move |_ev, _window, cx| {
                                    let url = inspect_input.read(cx).value().to_string();
                                    if !url.trim().is_empty() {
                                        inspect_store
                                            .update(cx, |s, cx| s.inspect_playlist(url, cx));
                                    }
                                }),
                        ),
                )
                .when_some(preview_error, |d, err| {
                    d.child(fade_slide_in(
                        div().text_xs().text_color(danger).child(err),
                        "batch-preview-error",
                        -8.0,
                        PANEL_ENTRANCE_MS,
                    ))
                })
                .when(total_count > 0, |d| {
                    d.child(fade_slide_in(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(muted_fg)
                                            .child(
                                                rust_i18n::t!(
                                                    "batch.selected_count",
                                                    selected = selected_count,
                                                    total = total_count
                                                )
                                                .to_string(),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                Button::new("batch-select-all")
                                                    .ghost()
                                                    .small()
                                                    .label(
                                                        rust_i18n::t!("batch.select_all")
                                                            .to_string(),
                                                    )
                                                    .on_click(move |_ev, _window, cx| {
                                                        select_all_store.update(cx, |s, cx| {
                                                            s.select_all_playlist_tracks(true, cx);
                                                        });
                                                    }),
                                            )
                                            .child(
                                                Button::new("batch-select-none")
                                                    .ghost()
                                                    .small()
                                                    .label(
                                                        rust_i18n::t!("batch.select_none")
                                                            .to_string(),
                                                    )
                                                    .on_click(move |_ev, _window, cx| {
                                                        select_none_store.update(cx, |s, cx| {
                                                            s.select_all_playlist_tracks(false, cx);
                                                        });
                                                    }),
                                            )
                                            .child(
                                                Button::new("batch-queue-selected")
                                                    .primary()
                                                    .small()
                                                    .disabled(selected_count == 0)
                                                    .icon(Icon::new(IconName::ArrowDown))
                                                    .label(
                                                        rust_i18n::t!("batch.queue_selected")
                                                            .to_string(),
                                                    )
                                                    .on_click(move |_ev, _window, cx| {
                                                        queue_sel_store.update(cx, |s, cx| {
                                                            s.queue_selected_playlist_tracks(cx);
                                                        });
                                                    }),
                                            ),
                                    ),
                            )
                            // Virtualized playlist track list — stops scroll bubbling to lock outer page scroll
                            .child(
                                div()
                                    .w_full()
                                    .h(px(list_height))
                                    .rounded(px(10.0))
                                    .border_1()
                                    .border_color(border)
                                    .overflow_hidden()
                                    .on_scroll(|_ev, _window, cx| {
                                        cx.stop_propagation();
                                    })
                                    .child(
                                        uniform_list(
                                            "playlist-preview-scroll",
                                            total_count,
                                            move |range, _window, cx| {
                                                let store = list_store.read(cx);
                                                let theme = cx.theme();
                                                let fg = theme.colors.foreground;
                                                let muted = theme.colors.muted;
                                                let muted_fg = theme.colors.muted_foreground;
                                                let border = theme.colors.border;
                                                let hover_bg = theme.colors.table_hover;
                                                let primary = theme.colors.primary;
                                                let primary_fg = theme.colors.primary_foreground;

                                                range
                                                    .filter_map(|idx| {
                                                        let track =
                                                            store.playlist_preview.tracks.get(idx)?;
                                                        let is_selected = store
                                                            .playlist_preview
                                                            .selected_urls
                                                            .contains(&track.url);
                                                        let track_url = track.url.clone();
                                                        let toggle_store = list_store.clone();
                                                        let duration = track
                                                            .duration_secs
                                                            .map(|d| d.format_duration())
                                                            .unwrap_or_default();

                                                        Some(
                                                            div()
                                                                .id(SharedString::from(format!(
                                                                    "pl-track-{idx}"
                                                                )))
                                                                .w_full()
                                                                .h(px(PLAYLIST_ROW_HEIGHT))
                                                                .px_3()
                                                                .border_b_1()
                                                                .border_color(border)
                                                                .cursor_pointer()
                                                                .hover(move |h| h.bg(hover_bg))
                                                                .flex()
                                                                .items_center()
                                                                .justify_between()
                                                                .gap_3()
                                                                .on_click(
                                                                    move |_ev, _window, cx| {
                                                                        toggle_store.update(
                                                                            cx,
                                                                            |s, cx| {
                                                                                s.toggle_playlist_track(
                                                                                    &track_url, cx,
                                                                                );
                                                                            },
                                                                        );
                                                                    },
                                                                )
                                                                .child(
                                                                    div()
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap_3()
                                                                        .flex_1()
                                                                        .overflow_hidden()
                                                                        .child(
                                                                            div()
                                                                                .size(px(18.0))
                                                                                .flex_shrink_0()
                                                                                .rounded(px(4.0))
                                                                                .border_1()
                                                                                .border_color(
                                                                                    if is_selected {
                                                                                        primary
                                                                                    } else {
                                                                                        border
                                                                                    },
                                                                                )
                                                                                .bg(if is_selected {
                                                                                    primary
                                                                                } else {
                                                                                    muted
                                                                                })
                                                                                .flex()
                                                                                .items_center()
                                                                                .justify_center()
                                                                                .when(
                                                                                    is_selected,
                                                                                    |c| {
                                                                                        c.child(
                                                                                            Icon::new(IconName::Check)
                                                                                                .size(px(12.0))
                                                                                                .text_color(primary_fg),
                                                                                        )
                                                                                    },
                                                                                ),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .flex()
                                                                                .flex_col()
                                                                                .overflow_hidden()
                                                                                .child(
                                                                                    div()
                                                                                        .text_xs()
                                                                                        .font_weight(FontWeight::MEDIUM)
                                                                                        .text_color(fg)
                                                                                        .truncate()
                                                                                        .child(track.title.clone()),
                                                                                )
                                                                                .when_some(
                                                                                    track.uploader.clone(),
                                                                                    |c, up| {
                                                                                        c.child(
                                                                                            div()
                                                                                                .text_xs()
                                                                                                .text_color(muted_fg)
                                                                                                .truncate()
                                                                                                .child(up),
                                                                                        )
                                                                                    },
                                                                                ),
                                                                        ),
                                                                )
                                                                .when(!duration.is_empty(), |c| {
                                                                    c.child(
                                                                        div()
                                                                            .text_xs()
                                                                            .text_color(muted_fg)
                                                                            .flex_shrink_0()
                                                                            .child(duration),
                                                                    )
                                                                }),
                                                        )
                                                    })
                                                    .collect()
                                            },
                                        )
                                        .size_full(),
                                    ),
                            ),
                        SharedString::from(format!("batch-playlist-preview-{total_count}")),
                        14.0,
                        PANEL_ENTRANCE_MS,
                    ))
                }),
            SharedString::from(format!("batch-card-1-{route_seq}")),
            16.0,
            stagger_delay_ms(1, STAGGER_STEP_MS),
            PANEL_ENTRANCE_MS,
        ))
        // Card 2: Bulk URL Textarea Import
        .child(fade_slide_in_delayed(
            div()
                .w_full()
                .p_5()
                .rounded(px(12.0))
                .bg(table_bg)
                .border_1()
                .border_color(border)
                .flex()
                .flex_col()
                .gap_3()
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
                                .child(rust_i18n::t!("batch.bulk_card_title").to_string()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(rust_i18n::t!("batch.bulk_card_desc").to_string()),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .on_scroll(|_ev, _window, cx| {
                            cx.stop_propagation();
                        })
                        .child(crate::ui::blur_on_click_out(
                            bulk_textarea,
                            Textarea::new(bulk_textarea).h(px(140.0)),
                        )),
                )
                .child(
                    div().flex().justify_end().child(
                        Button::new("batch-queue-bulk")
                            .primary()
                            .icon(Icon::new(IconName::Plus))
                            .label(rust_i18n::t!("batch.queue_bulk").to_string())
                            .on_click(move |_ev, window, cx| {
                                let raw = bulk_area.read(cx).value().to_string();
                                if !raw.trim().is_empty() {
                                    bulk_store.update(cx, |s, cx| s.queue_bulk_urls(raw, cx));
                                    bulk_area.update(cx, |t, cx| t.set_value("", window, cx));
                                }
                            }),
                    ),
                ),
            SharedString::from(format!("batch-card-2-{route_seq}")),
            16.0,
            stagger_delay_ms(2, STAGGER_STEP_MS),
            PANEL_ENTRANCE_MS,
        ))
}
