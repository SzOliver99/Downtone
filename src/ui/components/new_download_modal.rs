use gpui_kit::{
    assets::IconName as AssetIcon,
    component::{
        ActiveTheme, Icon, IconName, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
        switch::Switch,
    },
    prelude::FluentBuilder,
    *,
};
use std::cell::Cell;
use std::rc::Rc;

use crate::core::models::{
    AudioFormat, AudioQuality, DefaultUrlNormalizer, DownloadFormat, DownloadOptions,
    DownloadQuality, MediaKind, MediaUrlNormalizer, VideoFormat, VideoQuality,
};
use crate::ui::motion::{PANEL_ENTRANCE_MS, fade_slide_in, fade_slide_x};
use crate::ui::state::AppStore;

struct ModalFormState {
    media_kind: MediaKind,
    audio_format: AudioFormat,
    audio_quality: AudioQuality,
    video_format: VideoFormat,
    video_quality: VideoQuality,
    embed_metadata: bool,
    embed_thumbnail: bool,
    embed_subtitles: bool,
    start_immediately: bool,
    show_advanced: bool,
    validation_error: Option<String>,
}

impl ModalFormState {
    fn to_options(&self) -> DownloadOptions {
        match self.media_kind {
            MediaKind::Audio => DownloadOptions {
                media_kind: MediaKind::Audio,
                format: DownloadFormat::Audio(self.audio_format),
                quality: DownloadQuality::Audio(self.audio_quality),
                embed_metadata: self.embed_metadata,
                embed_thumbnail: self.embed_thumbnail,
                embed_subtitles: false,
                output_dir: None,
            },
            MediaKind::Video => DownloadOptions {
                media_kind: MediaKind::Video,
                format: DownloadFormat::Video(self.video_format),
                quality: DownloadQuality::Video(self.video_quality),
                embed_metadata: self.embed_metadata,
                embed_thumbnail: self.embed_thumbnail,
                embed_subtitles: self.embed_subtitles,
                output_dir: None,
            },
        }
    }
}

fn try_submit(
    store_entity: &Entity<AppStore>,
    form_entity: &Entity<ModalFormState>,
    url_input: &Entity<InputState>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let raw = url_input.read(cx).value().to_string();
    let normalizer = DefaultUrlNormalizer;
    if normalizer.normalize(&raw).is_none() {
        form_entity.update(cx, |f, cx| {
            f.validation_error = Some(rust_i18n::t!("modal.invalid_url").to_string());
            cx.notify();
        });
        return false;
    }

    let (options, start_now) = {
        let f = form_entity.read(cx);
        (f.to_options(), f.start_immediately)
    };

    store_entity.update(cx, |store, _cx| {
        store.enqueue_single(raw, options, start_now, false);
    });
    window.close_dialog(cx);
    true
}

/// Opens the cURLFetch-inspired "New Download" modal tailored for both Audio and Video downloads.
pub fn open_new_download_modal(store_entity: Entity<AppStore>, window: &mut Window, cx: &mut App) {
    let cfg = store_entity.read(cx).config.clone();

    // Persist state entities outside the render closure so dialog rebuilds never reset inputs.
    let url_input = cx.new(|cx| {
        InputState::new(window, cx).placeholder(rust_i18n::t!("modal.url_placeholder").to_string())
    });

    let form_entity = cx.new(|_| ModalFormState {
        media_kind: cfg.default_media_kind,
        audio_format: cfg.default_audio_format,
        audio_quality: cfg.default_audio_quality,
        video_format: cfg.default_video_format,
        video_quality: cfg.default_video_quality,
        embed_metadata: cfg.embed_metadata,
        embed_thumbnail: cfg.embed_thumbnail,
        embed_subtitles: cfg.embed_subtitles,
        start_immediately: cfg.auto_start_downloads,
        show_advanced: false,
        validation_error: None,
    });

    // Submit on Enter inside the URL field
    let enter_store = store_entity.clone();
    let enter_form = form_entity.clone();
    let enter_input = url_input.clone();
    let window_handle = window.window_handle();
    cx.subscribe(&url_input, move |_state, ev, cx| {
        if let InputEvent::PressEnter { .. } = ev {
            let store = enter_store.clone();
            let form = enter_form.clone();
            let input = enter_input.clone();
            let _ = window_handle.update(cx, |_root, window, cx| {
                try_submit(&store, &form, &input, window, cx);
            });
        } else if let InputEvent::Change = ev {
            enter_form.update(cx, |f, cx| {
                if f.validation_error.is_some() {
                    f.validation_error = None;
                    cx.notify();
                }
            });
        }
    })
    .detach();

    let needs_focus = Rc::new(Cell::new(true));

    window.open_dialog(cx, move |dialog, window, cx| {
        if needs_focus.replace(false) {
            url_input.focus_handle(cx).focus(window, cx);
        }

        let theme = cx.theme();
        let border = theme.colors.border;
        let muted = theme.colors.muted;
        let muted_fg = theme.colors.muted_foreground;
        let fg = theme.colors.foreground;
        let danger = theme.colors.danger;

        let form = form_entity.read(cx);
        let media_kind = form.media_kind;
        let audio_format = form.audio_format;
        let audio_quality = form.audio_quality;
        let video_format = form.video_format;
        let video_quality = form.video_quality;
        let embed_metadata = form.embed_metadata;
        let embed_thumbnail = form.embed_thumbnail;
        let embed_subtitles = form.embed_subtitles;
        let start_immediately = form.start_immediately;
        let show_advanced = form.show_advanced;
        let validation_error = form.validation_error.clone();

        let form_audio = form_entity.clone();
        let form_video = form_entity.clone();
        let form_adv = form_entity.clone();
        let form_meta = form_entity.clone();
        let form_thumb = form_entity.clone();
        let form_subs = form_entity.clone();
        let form_start = form_entity.clone();

        let submit_store = store_entity.clone();
        let submit_form = form_entity.clone();
        let submit_input = url_input.clone();

        let format_pills = match media_kind {
            MediaKind::Audio => fade_slide_x(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(AudioFormat::ALL.iter().copied().map(|fmt| {
                        let active = audio_format == fmt;
                        let form_h = form_entity.clone();
                        let btn =
                            Button::new(SharedString::from(format!("modal-afmt-{}", fmt.as_str())))
                                .small()
                                .label(fmt.label())
                                .on_click(move |_ev, _window, cx| {
                                    form_h.update(cx, |f, cx| {
                                        f.audio_format = fmt;
                                        cx.notify();
                                    });
                                });
                        if active {
                            btn.primary()
                        } else {
                            btn.secondary().outline()
                        }
                    })),
                "modal-format-audio",
                -10.0,
                PANEL_ENTRANCE_MS,
            )
            .into_any_element(),
            MediaKind::Video => fade_slide_x(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(VideoFormat::ALL.iter().copied().map(|fmt| {
                        let active = video_format == fmt;
                        let form_h = form_entity.clone();
                        let btn =
                            Button::new(SharedString::from(format!("modal-vfmt-{}", fmt.as_str())))
                                .small()
                                .label(fmt.label())
                                .on_click(move |_ev, _window, cx| {
                                    form_h.update(cx, |f, cx| {
                                        f.video_format = fmt;
                                        cx.notify();
                                    });
                                });
                        if active {
                            btn.primary()
                        } else {
                            btn.secondary().outline()
                        }
                    })),
                "modal-format-video",
                10.0,
                PANEL_ENTRANCE_MS,
            )
            .into_any_element(),
        };

        let quality_pills = match media_kind {
            MediaKind::Audio => fade_slide_x(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(AudioQuality::ALL.iter().copied().map(|qual| {
                        let active = audio_quality == qual;
                        let form_h = form_entity.clone();
                        let btn =
                            Button::new(SharedString::from(format!("modal-aq-{}", qual.as_str())))
                                .small()
                                .label(qual.label())
                                .on_click(move |_ev, _window, cx| {
                                    form_h.update(cx, |f, cx| {
                                        f.audio_quality = qual;
                                        cx.notify();
                                    });
                                });
                        if active {
                            btn.primary()
                        } else {
                            btn.secondary().outline()
                        }
                    })),
                "modal-quality-audio",
                -10.0,
                PANEL_ENTRANCE_MS,
            )
            .into_any_element(),
            MediaKind::Video => fade_slide_x(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(VideoQuality::ALL.iter().copied().map(|qual| {
                        let active = video_quality == qual;
                        let form_h = form_entity.clone();
                        let btn =
                            Button::new(SharedString::from(format!("modal-vq-{}", qual.as_str())))
                                .small()
                                .label(qual.label())
                                .on_click(move |_ev, _window, cx| {
                                    form_h.update(cx, |f, cx| {
                                        f.video_quality = qual;
                                        cx.notify();
                                    });
                                });
                        if active {
                            btn.primary()
                        } else {
                            btn.secondary().outline()
                        }
                    })),
                "modal-quality-video",
                10.0,
                PANEL_ENTRANCE_MS,
            )
            .into_any_element(),
        };

        dialog
            .w(px(560.0))
            .title(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .child(rust_i18n::t!("modal.title").to_string()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::NORMAL)
                            .text_color(muted_fg)
                            .child(rust_i18n::t!("modal.subtitle").to_string()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .py_2()
                    // URL Input
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(rust_i18n::t!("modal.url_label").to_string()),
                            )
                            .child(crate::ui::blur_on_click_out(
                                &url_input,
                                Input::new(&url_input).cleanable(true),
                            ))
                            .when_some(validation_error, |d, err| {
                                d.child(fade_slide_in(
                                    div().text_xs().text_color(danger).child(err),
                                    "modal-url-error",
                                    -8.0,
                                    PANEL_ENTRANCE_MS,
                                ))
                            }),
                    )
                    // Audio vs Video Segmented Switcher
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(rust_i18n::t!("modal.mode_label").to_string()),
                            )
                            .child(
                                div()
                                    .p_1()
                                    .rounded(px(10.0))
                                    .bg(muted)
                                    .border_1()
                                    .border_color(border)
                                    .grid()
                                    .grid_cols(2)
                                    .gap_1()
                                    .child({
                                        let btn = Button::new("modal-mode-audio")
                                            .w_full()
                                            .icon(Icon::new(AssetIcon::AudioLines))
                                            .label(rust_i18n::t!("modal.mode_audio").to_string())
                                            .on_click(move |_ev, _window, cx| {
                                                form_audio.update(cx, |f, cx| {
                                                    f.media_kind = MediaKind::Audio;
                                                    cx.notify();
                                                });
                                            });
                                        if media_kind == MediaKind::Audio {
                                            btn.primary()
                                        } else {
                                            btn.ghost()
                                        }
                                    })
                                    .child({
                                        let btn = Button::new("modal-mode-video")
                                            .w_full()
                                            .icon(Icon::new(IconName::Play))
                                            .label(rust_i18n::t!("modal.mode_video").to_string())
                                            .on_click(move |_ev, _window, cx| {
                                                form_video.update(cx, |f, cx| {
                                                    f.media_kind = MediaKind::Video;
                                                    cx.notify();
                                                });
                                            });
                                        if media_kind == MediaKind::Video {
                                            btn.primary()
                                        } else {
                                            btn.ghost()
                                        }
                                    }),
                            ),
                    )
                    // Format Pills
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(rust_i18n::t!("modal.format_label").to_string()),
                            )
                            .child(format_pills),
                    )
                    // Quality Pills
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(rust_i18n::t!("modal.quality_label").to_string()),
                            )
                            .child(quality_pills),
                    )
                    // Collapsible Advanced Options Drawer
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .pt_1()
                            .border_t_1()
                            .border_color(border)
                            .child(
                                Button::new("modal-toggle-advanced")
                                    .ghost()
                                    .small()
                                    .icon(Icon::new(if show_advanced {
                                        IconName::ChevronDown
                                    } else {
                                        IconName::ChevronRight
                                    }))
                                    .label(
                                        if show_advanced {
                                            rust_i18n::t!("modal.advanced_hide")
                                        } else {
                                            rust_i18n::t!("modal.advanced_show")
                                        }
                                        .to_string(),
                                    )
                                    .on_click(move |_ev, _window, cx| {
                                        form_adv.update(cx, |f, cx| {
                                            f.show_advanced = !f.show_advanced;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .when(show_advanced, |d| {
                                d.child(fade_slide_in(
                                    div()
                                        .p_3()
                                        .rounded(px(10.0))
                                        .bg(muted)
                                        .border_1()
                                        .border_color(border)
                                        .flex()
                                        .flex_col()
                                        .gap_3()
                                        .child(
                                            Switch::new("modal-sw-metadata")
                                                .checked(embed_metadata)
                                                .label(
                                                    rust_i18n::t!("modal.embed_metadata")
                                                        .to_string(),
                                                )
                                                .on_change(move |checked, _window, cx| {
                                                    let v = *checked;
                                                    form_meta.update(cx, |f, cx| {
                                                        f.embed_metadata = v;
                                                        cx.notify();
                                                    });
                                                }),
                                        )
                                        .child(
                                            Switch::new("modal-sw-thumbnail")
                                                .checked(embed_thumbnail)
                                                .label(
                                                    rust_i18n::t!("modal.embed_thumbnail")
                                                        .to_string(),
                                                )
                                                .on_change(move |checked, _window, cx| {
                                                    let v = *checked;
                                                    form_thumb.update(cx, |f, cx| {
                                                        f.embed_thumbnail = v;
                                                        cx.notify();
                                                    });
                                                }),
                                        )
                                        .when(media_kind == MediaKind::Video, |inner| {
                                            inner.child(
                                                Switch::new("modal-sw-subtitles")
                                                    .checked(embed_subtitles)
                                                    .label(
                                                        rust_i18n::t!("modal.embed_subtitles")
                                                            .to_string(),
                                                    )
                                                    .on_change(move |checked, _window, cx| {
                                                        let v = *checked;
                                                        form_subs.update(cx, |f, cx| {
                                                            f.embed_subtitles = v;
                                                            cx.notify();
                                                        });
                                                    }),
                                            )
                                        })
                                        .child(
                                            Switch::new("modal-sw-start")
                                                .checked(start_immediately)
                                                .label(
                                                    rust_i18n::t!("modal.start_immediately")
                                                        .to_string(),
                                                )
                                                .on_change(move |checked, _window, cx| {
                                                    let v = *checked;
                                                    form_start.update(cx, |f, cx| {
                                                        f.start_immediately = v;
                                                        cx.notify();
                                                    });
                                                }),
                                        ),
                                    "modal-advanced-drawer",
                                    -12.0,
                                    PANEL_ENTRANCE_MS,
                                ))
                            }),
                    ),
            )
            .footer(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("modal-cancel")
                            .secondary()
                            .outline()
                            .label(rust_i18n::t!("modal.cancel").to_string())
                            .on_click(|_ev, window, cx| {
                                window.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("modal-submit")
                            .primary()
                            .icon(Icon::new(IconName::ArrowDown))
                            .label(
                                if start_immediately {
                                    rust_i18n::t!("modal.submit_start")
                                } else {
                                    rust_i18n::t!("modal.submit")
                                }
                                .to_string(),
                            )
                            .on_click(move |_ev, window, cx| {
                                try_submit(&submit_store, &submit_form, &submit_input, window, cx);
                            }),
                    ),
            )
    });
}
