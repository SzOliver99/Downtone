use gpui_kit::{
    assets::IconName as AssetIcon,
    component::{ActiveTheme, Icon, IconName},
    prelude::FluentBuilder,
    *,
};

use crate::ui::state::AppStore;

pub const CUSTOM_TITLEBAR_HEIGHT: Pixels = px(34.0);

struct TitlebarDragState {
    should_move: bool,
}

/// Custom client-side window titlebar (opt-in via `--custom-titlebar` / `--titlebar`).
/// Provides window dragging, double-click maximize/restore, and explicit
/// Fullscreen, Minimize, Maximize/Restore, and Close controls for Linux/WSL environments.
pub fn render_custom_titlebar(
    store_entity: &Entity<AppStore>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let active_count = store_entity.read(cx).active_download_count;
    let is_maximized = window.is_maximized();
    let is_fullscreen = window.is_fullscreen();

    let drag_state = window.use_state(cx, |_window, _cx| TitlebarDragState {
        should_move: false,
    });

    let theme = cx.theme();
    let bg = theme.colors.sidebar;
    let border = theme.colors.border;
    let fg = theme.colors.foreground;
    let muted_fg = theme.colors.muted_foreground;
    let accent = theme.colors.sidebar_primary;
    let accent_fg = theme.colors.sidebar_primary_foreground;
    let hover_bg = theme.colors.secondary;
    let danger_bg = theme.colors.danger;
    let danger_fg = theme.colors.danger_foreground;

    div()
        .id("custom-titlebar")
        .w_full()
        .h(CUSTOM_TITLEBAR_HEIGHT)
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .bg(bg)
        .border_b_1()
        .border_color(border)
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down_out(window.listener_for(&drag_state, |state, _, _, _| {
            state.should_move = false;
        }))
        .on_mouse_down(
            MouseButton::Left,
            window.listener_for(&drag_state, |state, ev: &MouseDownEvent, window, _| {
                if window.default_prevented() {
                    state.should_move = false;
                    return;
                }
                if ev.click_count == 2 {
                    state.should_move = false;
                    window.zoom_window();
                } else {
                    state.should_move = true;
                }
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            window.listener_for(&drag_state, |state, _, _, _| {
                state.should_move = false;
            }),
        )
        .on_mouse_move(window.listener_for(
            &drag_state,
            |state, ev: &MouseMoveEvent, window, cx| {
                if ev.pressed_button != Some(MouseButton::Left) {
                    state.should_move = false;
                    return;
                }
                if state.should_move {
                    state.should_move = false;
                    cx.stop_active_drag(window);
                    window.start_window_move();
                }
            },
        ))
        // Left: App emblem + title + live download indicator
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .pl_3()
                .child(
                    div()
                        .size(px(18.0))
                        .rounded(px(5.0))
                        .bg(accent)
                        .text_color(accent_fg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(AssetIcon::AudioWaveform).size(px(11.0))),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child(rust_i18n::t!("app.name").to_string()),
                )
                .when(active_count > 0, |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(format!(
                                "· {}",
                                rust_i18n::t!("header.active_count", count = active_count)
                            )),
                    )
                }),
        )
        // Right: Window controls (Fullscreen, Minimize, Maximize/Restore, Close)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .h_full()
                .flex_shrink_0()
                // Fullscreen toggle
                .child(
                    div()
                        .id("titlebar-fullscreen")
                        .w(px(38.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(muted_fg)
                        .hover(move |s| s.bg(hover_bg).text_color(fg))
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .on_click(|_, window, cx| {
                            cx.stop_propagation();
                            window.toggle_fullscreen();
                        })
                        .child(
                            Icon::new(if is_fullscreen {
                                AssetIcon::Minimize2
                            } else {
                                AssetIcon::Maximize2
                            })
                            .size(px(13.0)),
                        ),
                )
                // Minimize (send to taskbar / tray)
                .child(
                    div()
                        .id("titlebar-minimize")
                        .w(px(38.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(fg)
                        .hover(move |s| s.bg(hover_bg).text_color(fg))
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .on_click(|_, window, cx| {
                            cx.stop_propagation();
                            window.minimize_window();
                        })
                        .child(Icon::new(IconName::WindowMinimize).size(px(14.0))),
                )
                // Maximize / Restore
                .child(
                    div()
                        .id("titlebar-maximize")
                        .w(px(38.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(fg)
                        .hover(move |s| s.bg(hover_bg).text_color(fg))
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .on_click(|_, window, cx| {
                            cx.stop_propagation();
                            window.zoom_window();
                        })
                        .child(
                            Icon::new(if is_maximized {
                                IconName::WindowRestore
                            } else {
                                IconName::WindowMaximize
                            })
                            .size(px(14.0)),
                        ),
                )
                // Close / Exit
                .child(
                    div()
                        .id("titlebar-close")
                        .w(px(42.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(fg)
                        .hover(move |s| s.bg(danger_bg).text_color(danger_fg))
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .on_click(|_, window, cx| {
                            cx.stop_propagation();
                            window.remove_window();
                            cx.quit();
                        })
                        .child(Icon::new(IconName::WindowClose).size(px(14.0))),
                ),
        )
}
