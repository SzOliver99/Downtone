use gpui_kit::{
    assets::IconName as AssetIcon,
    component::{
        ActiveTheme, Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
        input::{Input, InputState},
        slider::{Slider, SliderState},
        switch::Switch,
    },
    *,
};

use crate::core::config::{Locale, ThemePreference};
use crate::core::installer::{ExternalTool, SystemProvisioner};
use crate::core::models::{AudioFormat, AudioQuality, MediaKind, VideoFormat, VideoQuality};
use crate::core::service::EngineCommand;
use crate::ui::components::sudo_password_modal::open_sudo_password_modal;
use crate::ui::state::AppStore;

/// Renders the cURLFetch-inspired Settings page with:
/// - Card 1: General & Localization (Language, Theme, Auto-start)
/// - Card 2: Directory & Engine (Output Folder + Browse, Subfolder organization,
///   Concurrency Slider, Default Audio & Video Format/Quality, Embed Toggles, Proxy)
/// - Card 3: Downloader Engine Tools (`yt-dlp` & `ffmpeg` detection & install/update)
/// - Bottom Apply / Revert bar
pub fn render_settings(
    store_entity: &Entity<AppStore>,
    output_dir_input: &Entity<InputState>,
    proxy_input: &Entity<InputState>,
    concurrency_slider: &Entity<SliderState>,
    cx: &App,
) -> impl IntoElement {
    let store = store_entity.read(cx);
    let draft = store.draft_config.clone();
    let tools = store.tools.clone();
    let installing_tools = store.installing_tools.clone();
    let is_dirty = store.draft_config != store.config;

    let theme = cx.theme();
    let fg = theme.colors.foreground;
    let muted = theme.colors.muted;
    let muted_fg = theme.colors.muted_foreground;
    let border = theme.colors.border;
    let card_bg = theme.colors.table;
    let success = theme.colors.success;
    let warning = theme.colors.warning;

    let en_store = store_entity.clone();
    let hu_store = store_entity.clone();
    let th_sys_store = store_entity.clone();
    let th_light_store = store_entity.clone();
    let th_dark_store = store_entity.clone();
    let autostart_store = store_entity.clone();
    let sep_dirs_store = store_entity.clone();
    let def_audio_store = store_entity.clone();
    let def_video_store = store_entity.clone();
    let embed_meta_store = store_entity.clone();
    let embed_thumb_store = store_entity.clone();
    let embed_subs_store = store_entity.clone();
    let browse_store = store_entity.clone();
    let browse_input = output_dir_input.clone();
    let recheck_store = store_entity.clone();
    let revert_store = store_entity.clone();
    let revert_out = output_dir_input.clone();
    let revert_proxy = proxy_input.clone();
    let revert_slider = concurrency_slider.clone();
    let apply_store = store_entity.clone();

    div()
        .w_full()
        .max_w(px(900.0))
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
                        .child(rust_i18n::t!("settings.title").to_string()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(rust_i18n::t!("settings.subtitle").to_string()),
                ),
        )
        // Card 1: General & Localization
        .child(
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
                                                s.preview_theme(
                                                    ThemePreference::System,
                                                    window,
                                                    cx,
                                                );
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
                                                s.preview_theme(
                                                    ThemePreference::Light,
                                                    window,
                                                    cx,
                                                );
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
                                                s.preview_theme(
                                                    ThemePreference::Dark,
                                                    window,
                                                    cx,
                                                );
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
                                        .child(
                                            rust_i18n::t!("settings.auto_start_label").to_string(),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(muted_fg)
                                        .child(
                                            rust_i18n::t!("settings.auto_start_desc").to_string(),
                                        ),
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
                ),
        )
        // Card 2: Directory & Engine
        .child(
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
                                .child(div().flex_1().child(Input::new(output_dir_input)))
                                .child(
                                    Button::new("set-browse-dir")
                                        .secondary()
                                        .outline()
                                        .icon(Icon::new(IconName::FolderOpen))
                                        .label(rust_i18n::t!("settings.browse_btn").to_string())
                                        .on_click(move |_ev, window, cx| {
                                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                                let path_str = folder.to_string_lossy().to_string();
                                                browse_input.update(cx, |i, cx| {
                                                    i.set_value(path_str, window, cx);
                                                });
                                                browse_store.update(cx, |s, cx| {
                                                    s.draft_config.output_dir = folder;
                                                    cx.notify();
                                                });
                                            }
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
                                            rust_i18n::t!("settings.separate_dirs_label")
                                                .to_string(),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(muted_fg)
                                        .child(
                                            rust_i18n::t!("settings.separate_dirs_desc")
                                                .to_string(),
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
                                        .child(
                                            rust_i18n::t!("settings.concurrency_label").to_string(),
                                        ),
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
                                                s.draft_config.default_media_kind =
                                                    MediaKind::Audio;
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
                                                s.draft_config.default_media_kind =
                                                    MediaKind::Video;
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
                                    if active { btn.primary() } else { btn.secondary().outline() }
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
                                    if active { btn.primary() } else { btn.secondary().outline() }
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
                        .child(Input::new(proxy_input).cleanable(true)),
                ),
        )
        // Card 3: External Tools (yt-dlp & ffmpeg)
        .child(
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
                                .label(rust_i18n::t!("settings.tool_recheck").to_string())
                                .on_click(move |_ev, _window, cx| {
                                    recheck_store
                                        .read(cx)
                                        .orchestrator
                                        .send(EngineCommand::CheckTools);
                                }),
                        ),
                )
                .children(tools.into_iter().map(|st| {
                    let tool = st.tool;
                    let is_busy = installing_tools.contains(&tool);
                    let install_store = store_entity.clone();
                    let badge_color = if st.installed { success } else { warning };

                    let detail = if st.installed {
                        let ver = st.version.unwrap_or_else(|| "detected".to_string());
                        let path_s = st
                            .path
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_default();
                        format!("v{ver} · {path_s}")
                    } else {
                        st.hint.unwrap_or_default()
                    };

                    div()
                        .p_3()
                        .rounded(px(10.0))
                        .bg(muted)
                        .border_1()
                        .border_color(border)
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
                                        .child(
                                            div()
                                                .px_2()
                                                .py(px(1.0))
                                                .rounded(px(999.0))
                                                .bg(badge_color.opacity(0.16))
                                                .text_color(badge_color)
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(
                                                    if st.installed {
                                                        rust_i18n::t!("settings.tool_installed")
                                                    } else {
                                                        rust_i18n::t!("settings.tool_missing")
                                                    }
                                                    .to_string(),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(muted_fg)
                                        .truncate()
                                        .child(detail),
                                ),
                        )
                        .child(
                            Button::new(SharedString::from(format!(
                                "set-tool-{}",
                                tool.display_name()
                            )))
                            .secondary()
                            .outline()
                            .small()
                            .loading(is_busy)
                            .label(
                                if st.installed && tool == ExternalTool::YtDlp {
                                    rust_i18n::t!("settings.tool_update")
                                } else {
                                    rust_i18n::t!("settings.tool_install")
                                }
                                .to_string(),
                            )
                            .on_click(move |_ev, window, cx| {
                                if SystemProvisioner::requires_sudo_password(tool) {
                                    open_sudo_password_modal(
                                        install_store.clone(),
                                        tool,
                                        window,
                                        cx,
                                    );
                                } else {
                                    install_store.update(cx, |s, cx| s.install_tool(tool, cx));
                                }
                            }),
                        )
                })),
        )
        // Footer Action Bar (Revert Changes / Apply Settings)
        .child(
            div()
                .w_full()
                .pt_2()
                .pb_6()
                .flex()
                .items_center()
                .justify_end()
                .gap_3()
                .child(
                    Button::new("set-revert")
                        .secondary()
                        .outline()
                        .icon(Icon::new(IconName::Undo2))
                        .label(rust_i18n::t!("settings.revert_btn").to_string())
                        .on_click(move |_ev, window, cx| {
                            let cfg = revert_store.update(cx, |s, cx| {
                                s.revert_settings(window, cx);
                                s.draft_config.clone()
                            });
                            revert_out.update(cx, |i, cx| {
                                i.set_value(cfg.output_dir.to_string_lossy().to_string(), window, cx);
                            });
                            revert_proxy.update(cx, |i, cx| {
                                i.set_value(cfg.proxy_url.unwrap_or_default(), window, cx);
                            });
                            revert_slider.update(cx, |sl, cx| {
                                sl.set_value(cfg.max_concurrent_downloads as f32, window, cx);
                            });
                        }),
                )
                .child({
                    let btn = Button::new("set-apply")
                        .primary()
                        .icon(Icon::new(IconName::Check))
                        .label(rust_i18n::t!("settings.apply_btn").to_string())
                        .on_click(move |_ev, window, cx| {
                            apply_store.update(cx, |s, cx| s.apply_settings(window, cx));
                        });
                    if is_dirty { btn } else { btn.outline() }
                }),
        )
}
