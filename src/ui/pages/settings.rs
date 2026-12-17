use std::collections::HashSet;

use gpui_kit::{
    assets::IconName as AssetIcon,
    component::{
        ActiveTheme, Disableable, Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
        input::{Input, InputState},
        slider::{Slider, SliderState},
        switch::Switch,
    },
    prelude::FluentBuilder,
    *,
};

use crate::core::config::{AppConfig, BrowserCookiesSource, Locale, ThemePreference};
use crate::core::installer::{ExternalTool, SystemProvisioner, ToolStatus};
use crate::core::models::{AudioFormat, AudioQuality, MediaKind, VideoFormat, VideoQuality};
use crate::core::updater::CURRENT_VERSION;
use crate::ui::components::sudo_password_modal::open_sudo_password_modal;
use crate::ui::motion::{
    PANEL_ENTRANCE_MS, SPRING_SIDEBAR, STAGGER_STEP_MS, fade_slide_in, fade_slide_in_delayed,
    stagger_delay_ms,
};
use crate::ui::state::AppStore;

const STICKY_FOOTER_HEIGHT: f32 = 58.0;

/// Renders the cURLFetch-inspired Settings page with:
/// - Card 1: General & Localization (Language, Theme, Auto-start, UI Animations)
/// - Card 2: Directory & Engine (Output Folder + Browse, Subfolder organization,
///   Concurrency Slider, Default Audio & Video Format/Quality, Embed Toggles, Proxy)
/// - Card 3: Music Sources & Site Access (Zero-config link resolvers & Browser Cookies)
/// - Card 4: Downloader Engine Tools (`yt-dlp` & `ffmpeg` detection & install/update)
/// - Spring-animated sticky bottom Apply / Revert footer that slides up only on unsaved changes
pub fn render_settings(
    store_entity: &Entity<AppStore>,
    output_dir_input: &Entity<InputState>,
    proxy_input: &Entity<InputState>,
    cookies_file_input: &Entity<InputState>,
    concurrency_slider: &Entity<SliderState>,
    cx: &App,
) -> impl IntoElement {
    let store = store_entity.read(cx);
    let route_seq = store.route_transition_seq;
    let draft = store.draft_config.clone();
    let tools = store.tools.clone();
    let checking_tools = store.checking_tools;
    let installing_tools = store.installing_tools.clone();
    let restart_required_tools = store.restart_required_tools.clone();
    let is_dirty = store.draft_config != store.config;

    let theme = cx.theme();
    let fg = theme.colors.foreground;
    let muted = theme.colors.muted;
    let muted_fg = theme.colors.muted_foreground;
    let border = theme.colors.border;

    let general_card = render_general_card(store_entity, &draft, route_seq, cx);
    let engine_card = render_engine_card(
        store_entity,
        &draft,
        output_dir_input,
        proxy_input,
        concurrency_slider,
        route_seq,
        cx,
    );
    let music_sources_card =
        render_music_sources_card(store_entity, &draft, cookies_file_input, route_seq, cx);
    let tools_card = render_tools_card(
        store_entity,
        tools,
        checking_tools,
        &installing_tools,
        &restart_required_tools,
        route_seq,
        cx,
    );
    let sticky_footer = render_sticky_footer_bar(
        store_entity,
        output_dir_input,
        proxy_input,
        cookies_file_input,
        concurrency_slider,
        is_dirty,
        cx,
    );

    div()
        .size_full()
        .min_h_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(
            div()
                .id("settings-scroll-pane")
                .flex_1()
                .w_full()
                .min_h_0()
                .overflow_y_scroll()
                .p_6()
                .child(
                    div()
                        .w_full()
                        .max_w(px(900.0))
                        .pb_4()
                        .flex()
                        .flex_col()
                        .gap_5()
                        // Page Header
                        .child(
                            div()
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
                                                .child(rust_i18n::t!("settings.title").to_string()),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(muted_fg)
                                                .child(
                                                    rust_i18n::t!("settings.subtitle").to_string(),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .px_2()
                                        .py(px(2.0))
                                        .rounded(px(999.0))
                                        .bg(muted)
                                        .border_1()
                                        .border_color(border)
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(muted_fg)
                                        .flex_shrink_0()
                                        .child(format!(
                                            "{} v{CURRENT_VERSION}",
                                            rust_i18n::t!("app.name")
                                        )),
                                ),
                        )
                        .child(general_card)
                        .child(engine_card)
                        .child(music_sources_card)
                        .child(tools_card),
                ),
        )
        .child(sticky_footer)
}

#[inline(never)]
fn render_general_card(
    store_entity: &Entity<AppStore>,
    draft: &AppConfig,
    route_seq: u64,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let fg = theme.colors.foreground;
    let muted_fg = theme.colors.muted_foreground;
    let border = theme.colors.border;
    let card_bg = theme.colors.table;

    let en_store = store_entity.clone();
    let hu_store = store_entity.clone();
    let th_sys_store = store_entity.clone();
    let th_light_store = store_entity.clone();
    let th_dark_store = store_entity.clone();
    let autostart_store = store_entity.clone();
    let animations_store = store_entity.clone();

    fade_slide_in_delayed(
        div()
            .w_full()
            .p_5()
            .rounded(px(12.0))
            .bg(card_bg)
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
                    .pb_3()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .child(rust_i18n::t!("settings.general_title").to_string()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(rust_i18n::t!("settings.general_desc").to_string()),
                    ),
            )
            // Language Row
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(fg)
                            .child(rust_i18n::t!("settings.language_label").to_string()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child({
                                let btn = Button::new("set-lang-en")
                                    .small()
                                    .icon(Icon::new(IconName::Globe))
                                    .label(Locale::En.display_name())
                                    .on_click(move |_ev, _window, cx| {
                                        en_store.update(cx, |s, cx| {
                                            s.preview_locale(Locale::En, cx);
                                        });
                                    });
                                if draft.locale == Locale::En {
                                    btn.primary()
                                } else {
                                    btn.secondary().outline()
                                }
                            })
                            .child({
                                let btn = Button::new("set-lang-hu")
                                    .small()
                                    .icon(Icon::new(IconName::Globe))
                                    .label(Locale::Hu.display_name())
                                    .on_click(move |_ev, _window, cx| {
                                        hu_store.update(cx, |s, cx| {
                                            s.preview_locale(Locale::Hu, cx);
                                        });
                                    });
                                if draft.locale == Locale::Hu {
                                    btn.primary()
                                } else {
                                    btn.secondary().outline()
                                }
                            }),
                    ),
            )
            // Theme Row
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(fg)
                            .child(rust_i18n::t!("settings.theme_label").to_string()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child({
                                let btn = Button::new("set-theme-system")
                                    .small()
                                    .label(rust_i18n::t!("settings.theme_system").to_string())
                                    .on_click(move |_ev, window, cx| {
                                        th_sys_store.update(cx, |s, cx| {
                                            s.preview_theme(ThemePreference::System, window, cx);
                                        });
                                    });
                                if draft.theme == ThemePreference::System {
                                    btn.primary()
                                } else {
                                    btn.secondary().outline()
                                }
                            })
                            .child({
                                let btn = Button::new("set-theme-light")
                                    .small()
                                    .icon(Icon::new(IconName::Sun))
                                    .label(rust_i18n::t!("settings.theme_light").to_string())
                                    .on_click(move |_ev, window, cx| {
                                        th_light_store.update(cx, |s, cx| {
                                            s.preview_theme(ThemePreference::Light, window, cx);
                                        });
                                    });
                                if draft.theme == ThemePreference::Light {
                                    btn.primary()
                                } else {
                                    btn.secondary().outline()
                                }
                            })
                            .child({
                                let btn = Button::new("set-theme-dark")
                                    .small()
                                    .icon(Icon::new(IconName::Moon))
                                    .label(rust_i18n::t!("settings.theme_dark").to_string())
                                    .on_click(move |_ev, window, cx| {
                                        th_dark_store.update(cx, |s, cx| {
                                            s.preview_theme(ThemePreference::Dark, window, cx);
                                        });
                                    });
                                if draft.theme == ThemePreference::Dark {
                                    btn.primary()
                                } else {
                                    btn.secondary().outline()
                                }
                            }),
                    ),
            )
            // Auto-start Switch
            .child(
                div()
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
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(rust_i18n::t!("settings.auto_start_label").to_string()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child(rust_i18n::t!("settings.auto_start_desc").to_string()),
                            ),
                    )
                    .child(
                        Switch::new("set-sw-autostart")
                            .checked(draft.auto_start_downloads)
                            .on_change(move |checked, _window, cx| {
                                let v = *checked;
                                autostart_store.update(cx, |s, cx| {
                                    s.draft_config.auto_start_downloads = v;
                                    cx.notify();
                                });
                            }),
                    ),
            )
            // UI Animations Switch
            .child(
                div()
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
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(rust_i18n::t!("settings.animations_label").to_string()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child(rust_i18n::t!("settings.animations_desc").to_string()),
                            ),
                    )
                    .child(
                        Switch::new("set-sw-animations")
                            .checked(draft.animations_enabled)
                            .on_change(move |checked, _window, cx| {
                                let v = *checked;
                                animations_store.update(cx, |s, cx| {
                                    s.preview_animations(v, cx);
                                });
                            }),
                    ),
            ),
        SharedString::from(format!("settings-card-0-{route_seq}")),
        16.0,
        stagger_delay_ms(0, STAGGER_STEP_MS),
        PANEL_ENTRANCE_MS,
    )
    .into_any_element()
}

#[inline(never)]
fn render_engine_card(
    store_entity: &Entity<AppStore>,
    draft: &AppConfig,
    output_dir_input: &Entity<InputState>,
    proxy_input: &Entity<InputState>,
    concurrency_slider: &Entity<SliderState>,
    route_seq: u64,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let fg = theme.colors.foreground;
    let muted_fg = theme.colors.muted_foreground;
    let border = theme.colors.border;
    let card_bg = theme.colors.table;

    let browse_store = store_entity.clone();
    let browse_input = output_dir_input.clone();
    let sep_dirs_store = store_entity.clone();

    let defaults_section = render_engine_defaults_section(store_entity, draft, cx);
    let embed_and_proxy_section =
        render_engine_embed_and_proxy_section(store_entity, draft, proxy_input, cx);

    fade_slide_in_delayed(
        div()
            .w_full()
            .p_5()
            .rounded(px(12.0))
            .bg(card_bg)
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
                    .pb_3()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .child(rust_i18n::t!("settings.engine_title").to_string()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(rust_i18n::t!("settings.engine_desc").to_string()),
                    ),
            )
            // Output Directory + Native Folder Picker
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
                            .child(rust_i18n::t!("settings.output_dir_label").to_string()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div().flex_1().child(crate::ui::blur_on_click_out(
                                    output_dir_input,
                                    Input::new(output_dir_input),
                                )),
                            )
                            .child(
                                Button::new("set-browse-dir")
                                    .secondary()
                                    .outline()
                                    .icon(Icon::new(IconName::FolderOpen))
                                    .label(rust_i18n::t!("settings.browse_btn").to_string())
                                    .on_click(move |_ev, window, cx| {
                                        let window_handle = window.window_handle();
                                        let input = browse_input.clone();
                                        let store = browse_store.clone();
                                        cx.spawn(async move |cx| {
                                            let folder = cx
                                                .background_executor()
                                                .spawn(async {
                                                    rfd::FileDialog::new().pick_folder()
                                                })
                                                .await;
                                            if let Some(folder) = folder {
                                                let path_str =
                                                    folder.to_string_lossy().to_string();
                                                let _ = window_handle.update(
                                                    cx,
                                                    |_root, window, cx| {
                                                        input.update(cx, |i, cx| {
                                                            i.set_value(path_str, window, cx);
                                                        });
                                                        store.update(cx, |s, cx| {
                                                            s.draft_config.output_dir = folder;
                                                            cx.notify();
                                                        });
                                                    },
                                                );
                                            }
                                        })
                                        .detach();
                                    }),
                            ),
                    ),
            )
            // Separate Audio / Video Subfolders Toggle
            .child(
                div()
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
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(
                                        rust_i18n::t!("settings.separate_dirs_label").to_string(),
                                    ),
                            )
                            .child(
                                div().text_xs().text_color(muted_fg).child(
                                    rust_i18n::t!("settings.separate_dirs_desc").to_string(),
                                ),
                            ),
                    )
                    .child(
                        Switch::new("set-sw-sepdirs")
                            .checked(draft.separate_media_folders)
                            .on_change(move |checked, _window, cx| {
                                let v = *checked;
                                sep_dirs_store.update(cx, |s, cx| {
                                    s.draft_config.separate_media_folders = v;
                                    cx.notify();
                                });
                            }),
                    ),
            )
            // Concurrency Slider (1..=8)
            .child(
                div()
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
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(rust_i18n::t!("settings.concurrency_label").to_string()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(fg)
                                    .child(
                                        rust_i18n::t!(
                                            "settings.concurrency_value",
                                            count = draft.max_concurrent_downloads
                                        )
                                        .to_string(),
                                    ),
                            ),
                    )
                    .child(Slider::new(concurrency_slider).horizontal()),
            )
            .child(defaults_section)
            .child(embed_and_proxy_section),
        SharedString::from(format!("settings-card-1-{route_seq}")),
        16.0,
        stagger_delay_ms(1, STAGGER_STEP_MS),
        PANEL_ENTRANCE_MS,
    )
    .into_any_element()
}

#[inline(never)]
fn render_engine_defaults_section(
    store_entity: &Entity<AppStore>,
    draft: &AppConfig,
    cx: &App,
) -> AnyElement {
    let fg = cx.theme().colors.foreground;
    let def_audio_store = store_entity.clone();
    let def_video_store = store_entity.clone();

    div()
        .flex()
        .flex_col()
        .gap_4()
        // Default Mode (Audio vs Video)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .child(rust_i18n::t!("settings.default_mode_label").to_string()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child({
                            let btn = Button::new("set-def-audio")
                                .small()
                                .icon(Icon::new(AssetIcon::AudioLines))
                                .label(rust_i18n::t!("modal.mode_audio").to_string())
                                .on_click(move |_ev, _window, cx| {
                                    def_audio_store.update(cx, |s, cx| {
                                        s.draft_config.default_media_kind = MediaKind::Audio;
                                        cx.notify();
                                    });
                                });
                            if draft.default_media_kind == MediaKind::Audio {
                                btn.primary()
                            } else {
                                btn.secondary().outline()
                            }
                        })
                        .child({
                            let btn = Button::new("set-def-video")
                                .small()
                                .icon(Icon::new(IconName::Play))
                                .label(rust_i18n::t!("modal.mode_video").to_string())
                                .on_click(move |_ev, _window, cx| {
                                    def_video_store.update(cx, |s, cx| {
                                        s.draft_config.default_media_kind = MediaKind::Video;
                                        cx.notify();
                                    });
                                });
                            if draft.default_media_kind == MediaKind::Video {
                                btn.primary()
                            } else {
                                btn.secondary().outline()
                            }
                        }),
                ),
        )
        // Default Audio Format & Quality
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
                        .child(rust_i18n::t!("settings.default_audio_label").to_string()),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .children(AudioFormat::ALL.iter().copied().map(|fmt| {
                            let active = draft.default_audio_format == fmt;
                            let store_h = store_entity.clone();
                            let btn = Button::new(SharedString::from(format!(
                                "set-afmt-{}",
                                fmt.as_str()
                            )))
                            .small()
                            .label(fmt.label())
                            .on_click(move |_ev, _window, cx| {
                                store_h.update(cx, |s, cx| {
                                    s.draft_config.default_audio_format = fmt;
                                    cx.notify();
                                });
                            });
                            if active {
                                btn.primary()
                            } else {
                                btn.secondary().outline()
                            }
                        }))
                        .children(AudioQuality::ALL.iter().copied().map(|qual| {
                            let active = draft.default_audio_quality == qual;
                            let store_h = store_entity.clone();
                            let btn = Button::new(SharedString::from(format!(
                                "set-aq-{}",
                                qual.as_str()
                            )))
                            .small()
                            .label(qual.label())
                            .on_click(move |_ev, _window, cx| {
                                store_h.update(cx, |s, cx| {
                                    s.draft_config.default_audio_quality = qual;
                                    cx.notify();
                                });
                            });
                            if active { btn.primary() } else { btn.ghost() }
                        })),
                ),
        )
        // Default Video Format & Quality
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
                        .child(rust_i18n::t!("settings.default_video_label").to_string()),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .children(VideoFormat::ALL.iter().copied().map(|fmt| {
                            let active = draft.default_video_format == fmt;
                            let store_h = store_entity.clone();
                            let btn = Button::new(SharedString::from(format!(
                                "set-vfmt-{}",
                                fmt.as_str()
                            )))
                            .small()
                            .label(fmt.label())
                            .on_click(move |_ev, _window, cx| {
                                store_h.update(cx, |s, cx| {
                                    s.draft_config.default_video_format = fmt;
                                    cx.notify();
                                });
                            });
                            if active {
                                btn.primary()
                            } else {
                                btn.secondary().outline()
                            }
                        }))
                        .children(VideoQuality::ALL.iter().copied().map(|qual| {
                            let active = draft.default_video_quality == qual;
                            let store_h = store_entity.clone();
                            let btn = Button::new(SharedString::from(format!(
                                "set-vq-{}",
                                qual.as_str()
                            )))
                            .small()
                            .label(qual.label())
                            .on_click(move |_ev, _window, cx| {
                                store_h.update(cx, |s, cx| {
                                    s.draft_config.default_video_quality = qual;
                                    cx.notify();
                                });
                            });
                            if active { btn.primary() } else { btn.ghost() }
                        })),
                ),
        )
        .into_any_element()
}

#[inline(never)]
fn render_engine_embed_and_proxy_section(
    store_entity: &Entity<AppStore>,
    draft: &AppConfig,
    proxy_input: &Entity<InputState>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let fg = theme.colors.foreground;
    let muted = theme.colors.muted;
    let border = theme.colors.border;

    let embed_meta_store = store_entity.clone();
    let embed_thumb_store = store_entity.clone();
    let embed_subs_store = store_entity.clone();

    div()
        .flex()
        .flex_col()
        .gap_4()
        // Embed Defaults
        .child(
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
                    Switch::new("set-sw-meta")
                        .checked(draft.embed_metadata)
                        .label(rust_i18n::t!("settings.embed_metadata_label").to_string())
                        .on_change(move |checked, _window, cx| {
                            let v = *checked;
                            embed_meta_store.update(cx, |s, cx| {
                                s.draft_config.embed_metadata = v;
                                cx.notify();
                            });
                        }),
                )
                .child(
                    Switch::new("set-sw-thumb")
                        .checked(draft.embed_thumbnail)
                        .label(rust_i18n::t!("settings.embed_thumbnail_label").to_string())
                        .on_change(move |checked, _window, cx| {
                            let v = *checked;
                            embed_thumb_store.update(cx, |s, cx| {
                                s.draft_config.embed_thumbnail = v;
                                cx.notify();
                            });
                        }),
                )
                .child(
                    Switch::new("set-sw-subs")
                        .checked(draft.embed_subtitles)
                        .label(rust_i18n::t!("settings.embed_subtitles_label").to_string())
                        .on_change(move |checked, _window, cx| {
                            let v = *checked;
                            embed_subs_store.update(cx, |s, cx| {
                                s.draft_config.embed_subtitles = v;
                                cx.notify();
                            });
                        }),
                ),
        )
        // Global Proxy Config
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
                        .child(rust_i18n::t!("settings.proxy_label").to_string()),
                )
                .child(crate::ui::blur_on_click_out(
                    proxy_input,
                    Input::new(proxy_input).cleanable(true),
                )),
        )
        .into_any_element()
}

#[inline(never)]
fn render_music_sources_card(
    store_entity: &Entity<AppStore>,
    draft: &AppConfig,
    cookies_file_input: &Entity<InputState>,
    route_seq: u64,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let fg = theme.colors.foreground;
    let muted_fg = theme.colors.muted_foreground;
    let border = theme.colors.border;
    let card_bg = theme.colors.table;
    let info = theme.colors.info;
    let warning = theme.colors.warning;

    let show_windows_dpapi_note = cfg!(target_os = "windows")
        && matches!(
            draft.cookies_from_browser,
            BrowserCookiesSource::Chrome
                | BrowserCookiesSource::Edge
                | BrowserCookiesSource::Brave
                | BrowserCookiesSource::Opera
                | BrowserCookiesSource::Vivaldi
        );

    let browse_cookies_store = store_entity.clone();
    let browse_cookies_input = cookies_file_input.clone();

    fade_slide_in_delayed(
        div()
            .w_full()
            .p_5()
            .rounded(px(12.0))
            .bg(card_bg)
            .border_1()
            .border_color(border)
            .flex()
            .flex_col()
            .gap_4()
            // Card Header
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .pb_3()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .child(rust_i18n::t!("settings.sources_title").to_string()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(rust_i18n::t!("settings.sources_desc").to_string()),
                    ),
            )
            // Zero-config info banner
            .child(
                div()
                    .w_full()
                    .p_3()
                    .rounded(px(10.0))
                    .bg(info.opacity(0.10))
                    .border_1()
                    .border_color(info.opacity(0.35))
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .flex_shrink_0()
                            .mt(px(2.0))
                            .child(Icon::new(AssetIcon::AudioLines).size(px(14.0)).text_color(info)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(fg)
                            .child(rust_i18n::t!("settings.sources_zero_config_note").to_string()),
                    ),
            )
            // Browser Cookies for yt-dlp (--cookies-from-browser)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(rust_i18n::t!("settings.cookies_label").to_string()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child(rust_i18n::t!("settings.cookies_desc").to_string()),
                            ),
                    )
                    .child(
                        div().flex().flex_wrap().gap_2().children(
                            BrowserCookiesSource::ALL.iter().copied().map(|src| {
                                let active = draft.cookies_from_browser == src;
                                let store_h = store_entity.clone();
                                let label = if src == BrowserCookiesSource::None {
                                    rust_i18n::t!("settings.cookies_off").to_string()
                                } else {
                                    src.label().to_string()
                                };
                                let btn = Button::new(SharedString::from(format!(
                                    "set-cookies-{}",
                                    src.as_str()
                                )))
                                .small()
                                .label(label)
                                .on_click(move |_ev, _window, cx| {
                                    store_h.update(cx, |s, cx| {
                                        s.draft_config.cookies_from_browser = src;
                                        cx.notify();
                                    });
                                });
                                if active {
                                    btn.primary()
                                } else {
                                    btn.secondary().outline()
                                }
                            }),
                        ),
                    )
                    .when(show_windows_dpapi_note, |d| {
                        d.child(fade_slide_in(
                            div()
                                .w_full()
                                .p_3()
                                .rounded(px(10.0))
                                .bg(warning.opacity(0.10))
                                .border_1()
                                .border_color(warning.opacity(0.35))
                                .flex()
                                .items_start()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .mt(px(2.0))
                                        .child(
                                            Icon::new(IconName::TriangleAlert)
                                                .size(px(14.0))
                                                .text_color(warning),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .text_color(fg)
                                        .child(
                                            rust_i18n::t!("settings.cookies_windows_dpapi_note")
                                                .to_string(),
                                        ),
                                ),
                            "settings-cookies-dpapi-note",
                            -8.0,
                            PANEL_ENTRANCE_MS,
                        ))
                    }),
            )
            // Optional cookies.txt File Picker (--cookies)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(
                                        rust_i18n::t!("settings.cookies_file_label").to_string(),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child(rust_i18n::t!("settings.cookies_file_desc").to_string()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().child(crate::ui::blur_on_click_out(
                                cookies_file_input,
                                Input::new(cookies_file_input).cleanable(true),
                            )))
                            .child(
                                Button::new("set-browse-cookies-file")
                                    .secondary()
                                    .outline()
                                    .icon(Icon::new(IconName::FolderOpen))
                                    .label(rust_i18n::t!("settings.browse_btn").to_string())
                                    .on_click(move |_ev, window, cx| {
                                        let window_handle = window.window_handle();
                                        let input = browse_cookies_input.clone();
                                        let store = browse_cookies_store.clone();
                                        cx.spawn(async move |cx| {
                                            let file = cx
                                                .background_executor()
                                                .spawn(async {
                                                    rfd::FileDialog::new()
                                                        .add_filter("Cookies", &["txt"])
                                                        .pick_file()
                                                })
                                                .await;
                                            if let Some(file) = file {
                                                let path_str =
                                                    file.to_string_lossy().to_string();
                                                let _ = window_handle.update(
                                                    cx,
                                                    |_root, window, cx| {
                                                        input.update(cx, |i, cx| {
                                                            i.set_value(path_str, window, cx);
                                                        });
                                                        store.update(cx, |s, cx| {
                                                            s.draft_config.cookies_file_path =
                                                                Some(file);
                                                            cx.notify();
                                                        });
                                                    },
                                                );
                                            }
                                        })
                                        .detach();
                                    }),
                            ),
                    ),
            ),
        SharedString::from(format!("settings-card-2-{route_seq}")),
        16.0,
        stagger_delay_ms(2, STAGGER_STEP_MS),
        PANEL_ENTRANCE_MS,
    )
    .into_any_element()
}

#[inline(never)]
fn render_tools_card(
    store_entity: &Entity<AppStore>,
    tools: Vec<ToolStatus>,
    checking_tools: bool,
    installing_tools: &HashSet<ExternalTool>,
    restart_required_tools: &HashSet<ExternalTool>,
    route_seq: u64,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let fg = theme.colors.foreground;
    let muted_fg = theme.colors.muted_foreground;
    let border = theme.colors.border;
    let card_bg = theme.colors.table;
    let info = theme.colors.info;

    let show_windows_ffmpeg_note = cfg!(target_os = "windows")
        && tools
            .iter()
            .any(|t| t.tool == ExternalTool::Ffmpeg && !t.installed)
        && !restart_required_tools.contains(&ExternalTool::Ffmpeg);

    let recheck_store = store_entity.clone();
    let tool_rows: Vec<AnyElement> = tools
        .into_iter()
        .map(|st| {
            let is_busy = installing_tools.contains(&st.tool);
            let needs_restart = !st.installed && restart_required_tools.contains(&st.tool);
            render_tool_row(store_entity, st, is_busy, needs_restart, cx)
        })
        .collect();

    fade_slide_in_delayed(
        div()
            .w_full()
            .p_5()
            .rounded(px(12.0))
            .bg(card_bg)
            .border_1()
            .border_color(border)
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pb_3()
                    .border_b_1()
                    .border_color(border)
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
                                    .child(rust_i18n::t!("settings.tools_title").to_string()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child(rust_i18n::t!("settings.tools_desc").to_string()),
                            ),
                    )
                    .child(
                        Button::new("set-recheck-tools")
                            .secondary()
                            .outline()
                            .small()
                            .icon(Icon::new(IconName::RefreshCw))
                            .loading(checking_tools)
                            .label(rust_i18n::t!("settings.tool_recheck").to_string())
                            .on_click(move |_ev, _window, cx| {
                                recheck_store.update(cx, |s, cx| s.recheck_tools(cx));
                            }),
                    ),
            )
            .when(show_windows_ffmpeg_note, |d| {
                d.child(fade_slide_in(
                    div()
                        .w_full()
                        .p_3()
                        .rounded(px(10.0))
                        .bg(info.opacity(0.10))
                        .border_1()
                        .border_color(info.opacity(0.4))
                        .flex()
                        .items_start()
                        .gap_2()
                        .child(
                            div()
                                .flex_shrink_0()
                                .mt(px(2.0))
                                .child(
                                    Icon::new(IconName::RefreshCw)
                                        .size(px(14.0))
                                        .text_color(info),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(fg)
                                .child(
                                    rust_i18n::t!("settings.tool_winget_restart_note").to_string(),
                                ),
                        ),
                    "settings-winget-note",
                    -10.0,
                    PANEL_ENTRANCE_MS,
                ))
            })
            .children(tool_rows),
        SharedString::from(format!("settings-card-3-{route_seq}")),
        16.0,
        stagger_delay_ms(3, STAGGER_STEP_MS),
        PANEL_ENTRANCE_MS,
    )
    .into_any_element()
}

#[inline(never)]
fn render_tool_row(
    store_entity: &Entity<AppStore>,
    st: ToolStatus,
    is_busy: bool,
    needs_restart: bool,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let fg = theme.colors.foreground;
    let muted = theme.colors.muted;
    let muted_fg = theme.colors.muted_foreground;
    let border = theme.colors.border;
    let success = theme.colors.success;
    let warning = theme.colors.warning;
    let info = theme.colors.info;

    let tool = st.tool;
    let is_installed = st.installed;
    let install_store = store_entity.clone();
    let badge_color = if is_installed {
        success
    } else if needs_restart {
        info
    } else {
        warning
    };

    let detail = if is_installed {
        let ver = st.version.unwrap_or_else(|| "detected".to_string());
        let path_s = st
            .path
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        format!("v{ver} · {path_s}")
    } else if needs_restart {
        rust_i18n::t!("settings.tool_restart_hint", tool = tool.display_name()).to_string()
    } else {
        st.hint.unwrap_or_default()
    };

    let state_key = if is_installed {
        "installed"
    } else if needs_restart {
        "restart"
    } else {
        "missing"
    };

    div()
        .p_3()
        .rounded(px(10.0))
        .bg(muted)
        .border_1()
        .border_color(if needs_restart {
            info.opacity(0.5)
        } else {
            border
        })
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .flex_1()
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
                                .text_color(fg)
                                .child(tool.display_name()),
                        )
                        .child(fade_slide_in(
                            div()
                                .px_2()
                                .py(px(1.0))
                                .rounded(px(999.0))
                                .bg(badge_color.opacity(0.16))
                                .text_color(badge_color)
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .child(
                                    if is_installed {
                                        rust_i18n::t!("settings.tool_installed")
                                    } else if needs_restart {
                                        rust_i18n::t!("settings.tool_restart_required")
                                    } else {
                                        rust_i18n::t!("settings.tool_missing")
                                    }
                                    .to_string(),
                                ),
                            SharedString::from(format!(
                                "tool-badge-{}-{state_key}",
                                tool.display_name()
                            )),
                            -6.0,
                            PANEL_ENTRANCE_MS,
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(if needs_restart { info } else { muted_fg })
                        .when(is_installed, |d| d.truncate())
                        .child(detail),
                ),
        )
        .child({
            let is_up_to_date = is_installed && !st.update_available && !is_busy;
            let label = if !is_installed {
                rust_i18n::t!("settings.tool_install").to_string()
            } else if st.update_available || is_busy {
                match &st.latest_version {
                    Some(ver) => format!("{} (v{ver})", rust_i18n::t!("settings.tool_update")),
                    None => rust_i18n::t!("settings.tool_update").to_string(),
                }
            } else {
                rust_i18n::t!("settings.tool_latest").to_string()
            };
            Button::new(SharedString::from(format!(
                "set-tool-{}",
                tool.display_name()
            )))
            .secondary()
            .outline()
            .small()
            .loading(is_busy)
            .disabled(needs_restart || is_up_to_date)
            .label(label)
            .on_click(move |_ev, window, cx| {
                if SystemProvisioner::requires_sudo_password(tool) {
                    open_sudo_password_modal(install_store.clone(), tool, is_installed, window, cx);
                } else {
                    install_store.update(cx, |s, cx| s.install_tool(tool, cx));
                }
            })
        })
        .into_any_element()
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn render_sticky_footer_bar(
    store_entity: &Entity<AppStore>,
    output_dir_input: &Entity<InputState>,
    proxy_input: &Entity<InputState>,
    cookies_file_input: &Entity<InputState>,
    concurrency_slider: &Entity<SliderState>,
    is_dirty: bool,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let fg = theme.colors.foreground;
    let border = theme.colors.border;
    let bar_bg = theme.colors.table;
    let warning = theme.colors.warning;

    let unsaved_label = rust_i18n::t!("settings.unsaved_changes").to_string();
    let revert_label = rust_i18n::t!("settings.revert_btn").to_string();
    let apply_label = rust_i18n::t!("settings.apply_btn").to_string();

    let revert_store = store_entity.clone();
    let revert_out = output_dir_input.clone();
    let revert_proxy = proxy_input.clone();
    let revert_cookies_file = cookies_file_input.clone();
    let revert_slider = concurrency_slider.clone();
    let apply_store = store_entity.clone();

    let target_phase: f32 = if is_dirty { 1.0 } else { 0.0 };

    div()
        .w_full()
        .flex_shrink_0()
        .overflow_hidden()
        .with_spring(
            "settings-sticky-footer-spring",
            SpringAnimation::new(SPRING_SIDEBAR)
                .to(target_phase)
                .from(0.0_f32)
                .with_epsilon(0.005),
            move |container, phase: f32| {
                let t = phase.clamp(0.0, 1.0);
                if t <= 0.005 {
                    return container.h(px(0.0));
                }

                container.h(px(STICKY_FOOTER_HEIGHT * t)).child(
                    div()
                        .relative()
                        .top(px(20.0 * (1.0 - t)))
                        .opacity(t)
                        .w_full()
                        .h(px(STICKY_FOOTER_HEIGHT))
                        .px_6()
                        .bg(bar_bg)
                        .border_t_1()
                        .border_color(border)
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .w_full()
                                .max_w(px(900.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_4()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(div().size(px(8.0)).rounded(px(999.0)).bg(warning))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(fg)
                                                .child(unsaved_label),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_3()
                                        .child(
                                            Button::new("set-revert")
                                                .secondary()
                                                .outline()
                                                .small()
                                                .icon(Icon::new(IconName::Undo2))
                                                .label(revert_label)
                                                .on_click(move |_ev, window, cx| {
                                                    let cfg = revert_store.update(cx, |s, cx| {
                                                        s.revert_settings(window, cx);
                                                        s.draft_config.clone()
                                                    });
                                                    revert_out.update(cx, |i, cx| {
                                                        i.set_value(
                                                            cfg.output_dir
                                                                .to_string_lossy()
                                                                .to_string(),
                                                            window,
                                                            cx,
                                                        );
                                                    });
                                                    revert_proxy.update(cx, |i, cx| {
                                                        i.set_value(
                                                            cfg.proxy_url.unwrap_or_default(),
                                                            window,
                                                            cx,
                                                        );
                                                    });
                                                    revert_cookies_file.update(cx, |i, cx| {
                                                        i.set_value(
                                                            cfg.cookies_file_path
                                                                .map(|p| {
                                                                    p.to_string_lossy().to_string()
                                                                })
                                                                .unwrap_or_default(),
                                                            window,
                                                            cx,
                                                        );
                                                    });
                                                    revert_slider.update(cx, |sl, cx| {
                                                        sl.set_value(
                                                            cfg.max_concurrent_downloads as f32,
                                                            window,
                                                            cx,
                                                        );
                                                    });
                                                }),
                                        )
                                        .child(
                                            Button::new("set-apply")
                                                .primary()
                                                .small()
                                                .icon(Icon::new(IconName::Check))
                                                .label(apply_label)
                                                .on_click(move |_ev, window, cx| {
                                                    apply_store.update(cx, |s, cx| {
                                                        s.apply_settings(window, cx)
                                                    });
                                                }),
                                        ),
                                ),
                        ),
                )
            },
        )
        .into_any_element()
}
