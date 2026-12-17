use gpui_kit::{
    component::{
        ActiveTheme, Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
    },
    prelude::FluentBuilder,
    *,
};

use crate::core::service::NoticeLevel;
use crate::ui::motion::{PANEL_ENTRANCE_MS, fade_slide_x};
use crate::ui::state::AppStore;

/// Renders the floating swipe-to-dismiss toast notification stack in the top-right corner.
/// Dragging any toast left or right past [`TOAST_DISMISS_THRESHOLD_PX`] cancels/dismisses it on release.
pub fn render_toast_overlay(store_entity: &Entity<AppStore>, cx: &App) -> Option<AnyElement> {
    let store = store_entity.read(cx);
    if store.toasts.is_empty() {
        return None;
    }

    let toasts = store.toasts.clone();
    let drag = store.toast_drag;

    let theme = cx.theme();
    let surface = theme.colors.table;
    let border = theme.colors.border;
    let fg = theme.colors.foreground;
    let muted_fg = theme.colors.muted_foreground;
    let hover_bg = theme.colors.secondary;
    let info = theme.colors.info;
    let success = theme.colors.success;
    let warning = theme.colors.warning;
    let danger = theme.colors.danger;

    let items: Vec<AnyElement> = toasts
        .into_iter()
        .rev()
        .map(|toast| {
            let toast_id = toast.id;
            let is_dragging = drag.toast_id == Some(toast_id);
            let offset_x = if is_dragging { drag.offset_x } else { 0.0 };
            let drag_opacity = if is_dragging {
                (1.0 - (offset_x.abs() / 220.0)).clamp(0.18, 1.0)
            } else {
                1.0
            };

            let (accent, icon_name) = match toast.level {
                NoticeLevel::Info => (info, IconName::Info),
                NoticeLevel::Success => (success, IconName::Check),
                NoticeLevel::Warning => (warning, IconName::TriangleAlert),
                NoticeLevel::Error => (danger, IconName::Close),
            };

            let has_update_action = toast.update_info.is_some();
            let drag_start_store = store_entity.clone();
            let close_store = store_entity.clone();
            let click_store = store_entity.clone();
            let btn_store = store_entity.clone();

            let card = div()
                .id(SharedString::from(format!("toast-card-{toast_id}")))
                .w_full()
                .p_3()
                .rounded(px(10.0))
                .bg(surface)
                .border_1()
                .border_color(border)
                .shadow_lg()
                .flex()
                .items_start()
                .gap_3()
                .when(is_dragging, |d| d.cursor_grabbing())
                .when(!is_dragging, |d| d.cursor_grab())
                .on_mouse_down(MouseButton::Left, move |ev, _window, cx| {
                    let x: f32 = ev.position.x.into();
                    drag_start_store.update(cx, |s, cx| s.begin_toast_drag(toast_id, x, cx));
                })
                .when(has_update_action, |d| {
                    d.on_click(move |_ev, _window, cx| {
                        click_store.update(cx, |s, cx| {
                            if !s.consume_suppressed_toast_click(toast_id)
                                && !s.toast_drag.did_drag
                            {
                                s.install_available_update(cx);
                            }
                        });
                    })
                })
                // Accent icon badge
                .child(
                    div()
                        .size(px(24.0))
                        .rounded(px(999.0))
                        .bg(accent.opacity(0.16))
                        .text_color(accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .mt(px(1.0))
                        .child(Icon::new(icon_name).size(px(13.0))),
                )
                // Message & optional title + Update action button
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .when_some(toast.title, |d, title| {
                            d.child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(fg)
                                    .child(title),
                            )
                        })
                        .child(
                            div()
                                .text_xs()
                                .text_color(fg)
                                .child(toast.message),
                        )
                        .when(has_update_action, |d| {
                            d.child(
                                div()
                                    .pt_1()
                                    .on_mouse_down(MouseButton::Left, |_ev, _window, cx| {
                                        cx.stop_propagation();
                                    })
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "toast-update-btn-{toast_id}"
                                        )))
                                        .primary()
                                        .xsmall()
                                        .rounded(px(6.0))
                                        .label(rust_i18n::t!("update.action_btn").to_string())
                                        .on_click(move |_ev, _window, cx| {
                                            btn_store.update(cx, |s, cx| {
                                                s.install_available_update(cx);
                                            });
                                        }),
                                    ),
                            )
                        }),
                )
                // Close button
                .child(
                    div()
                        .id(SharedString::from(format!("toast-close-{toast_id}")))
                        .size(px(20.0))
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .cursor_pointer()
                        .text_color(muted_fg)
                        .hover(move |h| h.bg(hover_bg).text_color(fg))
                        .on_mouse_down(MouseButton::Left, |_ev, _window, cx| {
                            cx.stop_propagation();
                        })
                        .on_click(move |_ev, _window, cx| {
                            close_store.update(cx, |s, cx| s.dismiss_toast(toast_id, cx));
                        })
                        .child(Icon::new(IconName::Close).size(px(12.0))),
                );

            // Outer wrapper applies live drag offset & fade AFTER `fade_slide_x` finishes,
            // so the entrance animation never overwrites `.left()` or `.opacity()` during drag.
            div()
                .relative()
                .left(px(offset_x))
                .opacity(drag_opacity)
                .w_full()
                .child(fade_slide_x(
                    card,
                    SharedString::from(format!("toast-enter-{toast_id}")),
                    24.0,
                    PANEL_ENTRANCE_MS,
                ))
                .into_any_element()
        })
        .collect();

    Some(
        deferred(
            div()
                .absolute()
                .top(px(70.0))
                .right(px(20.0))
                .w(px(360.0))
                .flex()
                .flex_col()
                .gap_2()
                .children(items),
        )
        .with_priority(30)
        .into_any_element(),
    )
}
