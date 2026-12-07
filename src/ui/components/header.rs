use gpui_kit::{
    component::{
        ActiveTheme, Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
        input::{Input, InputState},
    },
    *,
};

use crate::core::models::ByteFormat;
use crate::ui::components::new_download_modal::open_new_download_modal;
use crate::ui::motion::{PANEL_ENTRANCE_MS, fade_in, pulse_opacity};
use crate::ui::state::AppStore;

/// Renders the sticky top bar matching cURLFetch: sidebar toggle, global search input,
/// live animated bandwidth status pill, and `+ New Download` primary CTA.
pub fn render_header(
    store_entity: &Entity<AppStore>,
    search_input: &Entity<InputState>,
    cx: &App,
) -> impl IntoElement {
    let store = store_entity.read(cx);
    let collapsed = store.sidebar_collapsed;
    let active_count = store.active_download_count;
    let total_speed_bps = store.total_speed_bps;

    let theme = cx.theme();
    let bg = theme.colors.background;
    let border = theme.colors.border;
    let muted = theme.colors.muted;
    let muted_fg = theme.colors.muted_foreground;
    let fg = theme.colors.foreground;
    let success = theme.colors.success;

    let toggle_store = store_entity.clone();
    let modal_store = store_entity.clone();

    let speed_pill: AnyElement = if active_count > 0 {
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
            // Left: Sidebar toggle + Search bar
            div()
                .flex()
                .items_center()
                .gap_3()
                .flex_1()
                .max_w(px(520.0))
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
                    div().flex_1().child(
                        Input::new(search_input).cleanable(true).prefix(
                            Icon::new(IconName::Search)
                                .size(px(15.0))
                                .text_color(muted_fg),
                        ),
                    ),
                ),
        )
        .child(
            // Right: Live Bandwidth Pill + Primary CTA
            div().flex().items_center().gap_3().child(speed_pill).child(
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
