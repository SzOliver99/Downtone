pub mod components;
pub mod motion;
pub mod pages;
pub mod platform_drop;
pub mod state;
pub mod theme;

use gpui_kit::*;

/// Wraps a focusable input/textarea so clicking anywhere outside its bounds cleanly blurs focus.
pub fn blur_on_click_out<T: Focusable + 'static>(
    entity: &Entity<T>,
    child: impl IntoElement,
) -> Div {
    let handle_entity = entity.clone();
    div()
        .w_full()
        .on_mouse_down_out(move |_ev, window, cx| {
            if handle_entity.focus_handle(cx).is_focused(window) {
                window.blur(cx);
            }
        })
        .child(child)
}
