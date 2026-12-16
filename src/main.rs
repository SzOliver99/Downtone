#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

rust_i18n::i18n!("locales", fallback = "en");

mod core;
mod ui;

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{
    assets::AllAssets,
    component::{
        ActiveTheme,
        input::{InputEvent, InputState, TextareaState},
        slider::{SliderEvent, SliderState},
    },
    prelude::FluentBuilder,
    *,
};

use crate::core::config::{AppConfig, ConfigStore, TomlConfigStore};
use crate::core::engine::YtDlpEngine;
use crate::core::installer::SystemProvisioner;
use crate::core::service::{DownloadOrchestrator, OrchestratorHandle};
use crate::core::storage::SqliteStorage;
use crate::ui::components::header::render_header;
use crate::ui::components::sidebar::render_sidebar;
use crate::ui::components::titlebar::render_custom_titlebar;
use crate::ui::motion::{PAGE_TRANSITION_MS, fade_slide_in};
use crate::ui::pages::batch_import::render_batch_import;
use crate::ui::pages::dashboard::render_dashboard;
use crate::ui::pages::library::render_library;
use crate::ui::pages::settings::render_settings;
use crate::ui::state::{AppRoute, AppStore};
use crate::ui::theme::apply_theme;

/// Command-line flags parsed at startup.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct CliArgs {
    custom_titlebar: bool,
    show_help: bool,
}

impl CliArgs {
    fn parse_from<I, S>(args: I, env_custom_titlebar: Option<&str>) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut parsed = Self {
            custom_titlebar: env_custom_titlebar
                .map(|v| {
                    matches!(
                        v.trim().to_ascii_lowercase().as_str(),
                        "1" | "true" | "yes" | "on"
                    )
                })
                .unwrap_or(false),
            show_help: false,
        };

        for arg in args.into_iter().skip(1) {
            match arg.as_ref() {
                "--custom-titlebar" | "--titlebar" | "--csd" | "-t" => {
                    parsed.custom_titlebar = true;
                }
                "--no-custom-titlebar" => {
                    parsed.custom_titlebar = false;
                }
                "-h" | "--help" => {
                    parsed.show_help = true;
                }
                _ => {}
            }
        }

        parsed
    }

    fn print_help() {
        println!(
            "Downtone — Native GPUI Audio & Video Downloader\n\n\
             Usage: downtone [OPTIONS]\n\n\
             Options:\n  \
               -t, --custom-titlebar, --titlebar, --csd   Enable custom in-app titlebar with\n                                             \
                                                            Minimize, Maximize, Fullscreen, and Exit buttons\n                                             \
                                                            (also via DOWNTONE_CUSTOM_TITLEBAR=1)\n  \
                   --no-custom-titlebar                     Force native OS window decorations\n  \
               -h, --help                                   Print this help message"
        );
    }
}

/// Root desktop shell implementing the cURLFetch layout:
/// optional custom titlebar + fixed left sidebar + right vertical pane (sticky top header + route view).
struct AppShell {
    store: Entity<AppStore>,
    custom_titlebar: bool,
    search_input: Entity<InputState>,
    playlist_input: Entity<InputState>,
    bulk_textarea: Entity<TextareaState>,
    output_dir_input: Entity<InputState>,
    proxy_input: Entity<InputState>,
    cookies_file_input: Entity<InputState>,
    concurrency_slider: Entity<SliderState>,
    last_locale: String,
    _subscriptions: Vec<Subscription>,
}

impl AppShell {
    fn new(
        orchestrator: OrchestratorHandle,
        initial_config: AppConfig,
        custom_titlebar: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        apply_theme(initial_config.theme, Some(window), cx);
        cx.set_reduce_motion(!initial_config.animations_enabled);

        let store = cx.new(|cx| AppStore::new(orchestrator, initial_config.clone(), cx));
        let last_locale = rust_i18n::locale().to_string();

        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(rust_i18n::t!("header.search_placeholder").to_string())
        });
        let playlist_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(rust_i18n::t!("batch.playlist_placeholder").to_string())
        });
        let bulk_textarea = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(rust_i18n::t!("batch.bulk_placeholder").to_string())
        });

        let output_dir_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(
                initial_config.output_dir.to_string_lossy().to_string(),
                window,
                cx,
            );
            state
        });
        let proxy_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder(rust_i18n::t!("settings.proxy_placeholder").to_string());
            if let Some(proxy) = &initial_config.proxy_url {
                state.set_value(proxy.clone(), window, cx);
            }
            state
        });
        let cookies_file_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder(rust_i18n::t!("settings.cookies_file_placeholder").to_string());
            if let Some(path) = &initial_config.cookies_file_path {
                state.set_value(path.to_string_lossy().to_string(), window, cx);
            }
            state
        });
        let concurrency_slider = cx.new(|_| {
            SliderState::new()
                .min(1.0)
                .max(8.0)
                .step(1.0)
                .default_value(initial_config.max_concurrent_downloads as f32)
        });

        let mut subscriptions = Vec::new();

        // Re-render shell whenever AppStore updates
        subscriptions.push(cx.observe(&store, |_this, _store, cx| {
            cx.notify();
        }));

        // Wire global search input -> AppStore
        {
            let store_h = store.clone();
            subscriptions.push(cx.subscribe_in(
                &search_input,
                window,
                move |_this, state, ev, _window, cx| {
                    if let InputEvent::Change = ev {
                        let query = state.read(cx).value().to_string();
                        store_h.update(cx, |s, cx| s.set_search_query(query, cx));
                    }
                },
            ));
        }

        // Wire Playlist URL Enter key -> inspect playlist
        {
            let store_h = store.clone();
            subscriptions.push(cx.subscribe_in(
                &playlist_input,
                window,
                move |_this, state, ev, _window, cx| {
                    if let InputEvent::PressEnter { .. } = ev {
                        let url = state.read(cx).value().to_string();
                        if !url.trim().is_empty() {
                            store_h.update(cx, |s, cx| s.inspect_playlist(url, cx));
                        }
                    }
                },
            ));
        }

        // Wire Settings Output Dir input -> draft_config
        {
            let store_h = store.clone();
            subscriptions.push(cx.subscribe_in(
                &output_dir_input,
                window,
                move |_this, state, ev, _window, cx| {
                    if let InputEvent::Change = ev {
                        let raw = state.read(cx).value().to_string();
                        store_h.update(cx, |s, cx| {
                            s.draft_config.output_dir = PathBuf::from(raw);
                            cx.notify();
                        });
                    }
                },
            ));
        }

        // Wire Settings Proxy input -> draft_config
        {
            let store_h = store.clone();
            subscriptions.push(cx.subscribe_in(
                &proxy_input,
                window,
                move |_this, state, ev, _window, cx| {
                    if let InputEvent::Change = ev {
                        let raw = state.read(cx).value().trim().to_string();
                        store_h.update(cx, |s, cx| {
                            s.draft_config.proxy_url =
                                if raw.is_empty() { None } else { Some(raw) };
                            cx.notify();
                        });
                    }
                },
            ));
        }

        // Wire Settings Cookies File input -> draft_config
        {
            let store_h = store.clone();
            subscriptions.push(cx.subscribe_in(
                &cookies_file_input,
                window,
                move |_this, state, ev, _window, cx| {
                    if let InputEvent::Change = ev {
                        let raw = state.read(cx).value().trim().to_string();
                        store_h.update(cx, |s, cx| {
                            s.draft_config.cookies_file_path = if raw.is_empty() {
                                None
                            } else {
                                Some(PathBuf::from(raw))
                            };
                            cx.notify();
                        });
                    }
                },
            ));
        }

        // Wire Settings Concurrency slider -> draft_config
        {
            let store_h = store.clone();
            subscriptions.push(cx.subscribe_in(
                &concurrency_slider,
                window,
                move |_this, _slider, ev, _window, cx| {
                    let val = match ev {
                        SliderEvent::Change(v) | SliderEvent::Release(v) => v.start(),
                    };
                    let clamped = (val.round() as usize).clamp(1, 8);
                    store_h.update(cx, |s, cx| {
                        s.draft_config.max_concurrent_downloads = clamped;
                        cx.notify();
                    });
                },
            ));
        }

        Self {
            store,
            custom_titlebar,
            search_input,
            playlist_input,
            bulk_textarea,
            output_dir_input,
            proxy_input,
            cookies_file_input,
            concurrency_slider,
            last_locale,
            _subscriptions: subscriptions,
        }
    }

    fn sync_localized_placeholders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = rust_i18n::locale().to_string();
        if current == self.last_locale {
            return;
        }
        self.last_locale = current;

        self.search_input.update(cx, |i, cx| {
            i.set_placeholder(
                rust_i18n::t!("header.search_placeholder").to_string(),
                window,
                cx,
            );
        });
        self.playlist_input.update(cx, |i, cx| {
            i.set_placeholder(
                rust_i18n::t!("batch.playlist_placeholder").to_string(),
                window,
                cx,
            );
        });
        self.bulk_textarea.update(cx, |t, cx| {
            t.set_placeholder(
                rust_i18n::t!("batch.bulk_placeholder").to_string(),
                window,
                cx,
            );
        });
        self.proxy_input.update(cx, |i, cx| {
            i.set_placeholder(
                rust_i18n::t!("settings.proxy_placeholder").to_string(),
                window,
                cx,
            );
        });
        self.cookies_file_input.update(cx, |i, cx| {
            i.set_placeholder(
                rust_i18n::t!("settings.cookies_file_placeholder").to_string(),
                window,
                cx,
            );
        });
    }
}

impl Render for AppShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Keep persistent input placeholders synchronized with the active locale
        self.sync_localized_placeholders(window, cx);

        // Flush any pending toast notifications / clickable update prompts queued by background events
        let store_handle = self.store.clone();
        let should_quit = self.store.update(cx, |store, cx| {
            store.flush_notifications(&store_handle, window, cx);
            store.should_quit_for_update
        });
        if should_quit {
            cx.quit();
        }

        let (route, route_seq) = {
            let s = self.store.read(cx);
            (s.route, s.route_transition_seq)
        };
        let theme = cx.theme();
        let bg = theme.colors.background;
        let fg = theme.colors.foreground;

        let uses_full_viewport = matches!(
            route,
            AppRoute::Dashboard | AppRoute::Library | AppRoute::Settings
        );
        let page_content: AnyElement = match route {
            AppRoute::Dashboard => render_dashboard(&self.store, cx).into_any_element(),
            AppRoute::Library => render_library(&self.store, cx).into_any_element(),
            AppRoute::BatchImport => {
                render_batch_import(&self.store, &self.playlist_input, &self.bulk_textarea, cx)
                    .into_any_element()
            }
            AppRoute::Settings => render_settings(
                &self.store,
                &self.output_dir_input,
                &self.proxy_input,
                &self.cookies_file_input,
                &self.concurrency_slider,
                cx,
            )
            .into_any_element(),
        };

        let animated_page = fade_slide_in(
            div()
                .w_full()
                .when(uses_full_viewport, |d| {
                    d.h_full().min_h_0().flex().flex_col()
                })
                .child(page_content),
            SharedString::from(format!("page-transition-{route_seq}")),
            18.0,
            PAGE_TRANSITION_MS,
        );

        let main_pane: AnyElement = match route {
            AppRoute::Dashboard | AppRoute::Library => div()
                .flex_1()
                .w_full()
                .min_h_0()
                .overflow_hidden()
                .p_6()
                .child(animated_page)
                .into_any_element(),
            // Settings manages its own inner scroll pane so its unsaved-changes bar stays pinned to the bottom edge.
            AppRoute::Settings => div()
                .flex_1()
                .w_full()
                .min_h_0()
                .overflow_hidden()
                .child(animated_page)
                .into_any_element(),
            AppRoute::BatchImport => div()
                .id("main-scroll-pane")
                .flex_1()
                .w_full()
                .overflow_y_scroll()
                .p_6()
                .child(animated_page)
                .into_any_element(),
        };

        let titlebar_el = self
            .custom_titlebar
            .then(|| render_custom_titlebar(&self.store, window, cx).into_any_element());

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(bg)
            .text_color(fg)
            .overflow_hidden()
            .when_some(titlebar_el, |d, bar| d.child(bar))
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .child(render_sidebar(&self.store, cx))
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(render_header(&self.store, &self.search_input, cx))
                            .child(main_pane),
                    ),
            )
    }
}

fn main() {
    let env_custom_titlebar = std::env::var("DOWNTONE_CUSTOM_TITLEBAR").ok();
    let cli = CliArgs::parse_from(std::env::args(), env_custom_titlebar.as_deref());
    if cli.show_help {
        CliArgs::print_help();
        return;
    }

    // 1. Start multi-threaded Tokio runtime for async SQLite & yt-dlp orchestration
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to start Tokio runtime");

    // 2. Load persistent config from OS-specific config dir (~/.config/downtone/config.toml)
    let config_store = Arc::new(TomlConfigStore::default_location());
    let initial_config = config_store.load().unwrap_or_else(|err| {
        eprintln!("Failed to load config ({err}), using defaults");
        AppConfig::default()
    });
    rust_i18n::set_locale(initial_config.locale.code());

    // 3. Connect SQLite database in OS-specific local data dir (~/.local/share/downtone/downtone.db)
    let db_path = AppConfig::default_database_path();
    let storage = Arc::new(
        runtime
            .block_on(SqliteStorage::connect(&db_path))
            .expect("failed to initialize SQLite database"),
    );

    // 4. Construct trait-based provisioner, yt-dlp engine, and orchestrator
    let provisioner = Arc::new(SystemProvisioner::default_location());
    let engine = Arc::new(YtDlpEngine::new(Arc::clone(&provisioner)));
    let orchestrator = DownloadOrchestrator::spawn(
        runtime.handle(),
        engine,
        Arc::clone(&storage),
        Arc::clone(&storage),
        provisioner,
        config_store,
        initial_config.clone(),
    );

    let custom_titlebar = cli.custom_titlebar;

    // 5. Launch native GPUI desktop application with complete Lucide/GPUI Kit SVG icon catalog
    gpui_kit::application()
        .with_assets(AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);

            let window_bounds =
                WindowBounds::Windowed(Bounds::centered(None, size(px(1180.0), px(760.0)), cx));
            let options = WindowOptions {
                window_bounds: Some(window_bounds),
                window_min_size: Some(size(px(900.0), px(600.0))),
                window_decorations: custom_titlebar.then_some(WindowDecorations::Client),
                titlebar: Some(TitlebarOptions {
                    title: Some(SharedString::from("Downtone")),
                    appears_transparent: custom_titlebar,
                    traffic_light_position: None,
                }),
                app_owns_titlebar_drag: custom_titlebar,
                ..Default::default()
            };

            let orchestrator = orchestrator.clone();
            let initial_config = initial_config.clone();

            // `gpui_kit::open_window` automatically wraps the returned view in `base::Root`.
            // Do NOT wrap `AppShell` in another `Root::new(...)`, or Linux CSD `WindowBorder`
            // gets applied twice and adds an extra 20px outer padding ring around the app.
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| {
                    AppShell::new(orchestrator, initial_config, custom_titlebar, window, cx)
                })
            })
            .expect("failed to open Downtone window");
        });

    // Keep Tokio runtime alive until GUI closes
    drop(runtime);
}

#[cfg(test)]
mod i18n_tests {
    #[test]
    fn loads_english_and_hungarian_locales() {
        rust_i18n::set_locale("en");
        assert_eq!(rust_i18n::t!("nav.dashboard"), "Downloads");
        assert_eq!(rust_i18n::t!("header.new_download"), "New Download");
        assert_eq!(rust_i18n::t!("header.active_count", count = 3), "3 active");
        assert_eq!(
            rust_i18n::t!("sidebar.media_breakdown", audio = 4, video = 2),
            "4 audio · 2 video"
        );
        assert_eq!(
            rust_i18n::t!("sudo_modal.title"),
            "Administrator Password Required"
        );
        assert_eq!(
            rust_i18n::t!("settings.tool_restart_required"),
            "Restart required"
        );
        assert_eq!(rust_i18n::t!("settings.animations_label"), "UI animations");
        assert_eq!(
            rust_i18n::t!("settings.unsaved_changes"),
            "You have unsaved changes"
        );
        assert_eq!(
            rust_i18n::t!("update.available_title", version = "0.2.0"),
            "Update available (v0.2.0)"
        );
        assert_eq!(
            rust_i18n::t!("toast.tool_restart_required", tool = "ffmpeg"),
            "ffmpeg was installed. Please restart Downtone to be able to use it."
        );
        assert_eq!(
            rust_i18n::t!("settings.sources_title"),
            "Music Sources & Site Access"
        );
        assert_eq!(
            rust_i18n::t!("settings.cookies_label"),
            "Browser Cookies for yt-dlp"
        );

        rust_i18n::set_locale("hu");
        assert_eq!(rust_i18n::t!("nav.dashboard"), "Letöltések");
        assert_eq!(rust_i18n::t!("header.new_download"), "Új letöltés");
        assert_eq!(rust_i18n::t!("header.active_count", count = 3), "3 aktív");
        assert_eq!(
            rust_i18n::t!("sidebar.media_breakdown", audio = 4, video = 2),
            "4 hang · 2 videó"
        );
        assert_eq!(
            rust_i18n::t!("sudo_modal.title"),
            "Rendszergazdai jelszó szükséges"
        );
        assert_eq!(
            rust_i18n::t!("settings.tool_restart_required"),
            "Újraindítás szükséges"
        );
        assert_eq!(
            rust_i18n::t!("settings.animations_label"),
            "Felületi animációk"
        );
        assert_eq!(
            rust_i18n::t!("settings.unsaved_changes"),
            "Nem mentett módosításaid vannak"
        );
        assert_eq!(
            rust_i18n::t!("update.available_title", version = "0.2.0"),
            "Frissítés érhető el (v0.2.0)"
        );
        assert_eq!(
            rust_i18n::t!("toast.tool_restart_required", tool = "ffmpeg"),
            "A(z) ffmpeg telepítve lett. Indítsd újra a Downtone-t a használatához."
        );
        assert_eq!(
            rust_i18n::t!("settings.sources_title"),
            "Zeneforrások és oldalhozzáférés"
        );
        assert_eq!(
            rust_i18n::t!("settings.cookies_label"),
            "Böngésző sütik (yt-dlp)"
        );

        rust_i18n::set_locale("en");
    }
}

#[cfg(test)]
mod cli_and_asset_tests {
    use super::CliArgs;
    use gpui_kit::{AssetSource, assets::AllAssets};

    #[test]
    fn parses_custom_titlebar_flags_and_env() {
        assert!(!CliArgs::parse_from(["downtone"], None).custom_titlebar);
        assert!(CliArgs::parse_from(["downtone", "--custom-titlebar"], None).custom_titlebar);
        assert!(CliArgs::parse_from(["downtone", "--titlebar"], None).custom_titlebar);
        assert!(CliArgs::parse_from(["downtone", "-t"], None).custom_titlebar);
        assert!(CliArgs::parse_from(["downtone"], Some("1")).custom_titlebar);
        assert!(
            !CliArgs::parse_from(["downtone", "--no-custom-titlebar"], Some("1")).custom_titlebar
        );
        assert!(CliArgs::parse_from(["downtone", "--help"], None).show_help);
    }

    #[test]
    fn embeds_all_required_svg_icons() {
        for path in [
            "icons/audio-waveform.svg",
            "icons/audio-lines.svg",
            "icons/play.svg",
            "icons/pause.svg",
            "icons/hard-drive.svg",
            "icons/folder-open.svg",
            "icons/settings.svg",
            "icons/window-minimize.svg",
            "icons/window-maximize.svg",
            "icons/window-restore.svg",
            "icons/window-close.svg",
            "icons/maximize-2.svg",
            "icons/minimize-2.svg",
        ] {
            let loaded = AllAssets
                .load(path)
                .unwrap_or_else(|e| panic!("failed to load {path}: {e}"));
            assert!(loaded.is_some(), "expected icon asset {path} to exist");
        }
    }
}
