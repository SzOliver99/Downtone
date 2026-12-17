use gpui_kit::{
    component::{
        ActiveTheme, Icon, IconName, WindowExt,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
    },
    prelude::FluentBuilder,
    *,
};
use std::cell::Cell;
use std::rc::Rc;

use crate::core::installer::{ExternalTool, SystemProvisioner};
use crate::ui::state::AppStore;

struct SudoFormState {
    validation_error: Option<String>,
}

fn try_submit_sudo(
    store_entity: &Entity<AppStore>,
    form_entity: &Entity<SudoFormState>,
    password_input: &Entity<InputState>,
    tool: ExternalTool,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let password = password_input.read(cx).value().to_string();
    if password.is_empty() {
        form_entity.update(cx, |f, cx| {
            f.validation_error = Some(rust_i18n::t!("sudo_modal.empty_password").to_string());
            cx.notify();
        });
        return false;
    }

    // Immediately clear input text before closing dialog
    password_input.update(cx, |input, cx| {
        input.set_value("", window, cx);
    });

    store_entity.update(cx, |store, cx| {
        store.install_tool_with_sudo(tool, Some(password), cx);
    });
    window.close_dialog(cx);
    true
}

/// Opens a masked password prompt dialog for installing or updating system tools (e.g. `ffmpeg`) via `sudo`.
pub fn open_sudo_password_modal(
    store_entity: Entity<AppStore>,
    tool: ExternalTool,
    is_update: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let command_preview = SystemProvisioner::linux_ffmpeg_command(is_update)
        .unwrap_or("sudo apt-get install -y ffmpeg")
        .to_string();

    let password_input = cx.new(|cx| {
        InputState::new(window, cx)
            .masked(true)
            .placeholder(rust_i18n::t!("sudo_modal.password_placeholder").to_string())
    });

    let form_entity = cx.new(|_| SudoFormState {
        validation_error: None,
    });

    // Submit on Enter and clear validation errors on edit
    let enter_store = store_entity.clone();
    let enter_form = form_entity.clone();
    let enter_input = password_input.clone();
    let window_handle = window.window_handle();
    cx.subscribe(&password_input, move |_state, ev, cx| {
        if let InputEvent::PressEnter { .. } = ev {
            let store = enter_store.clone();
            let form = enter_form.clone();
            let input = enter_input.clone();
            let _ = window_handle.update(cx, |_root, window, cx| {
                try_submit_sudo(&store, &form, &input, tool, window, cx);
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
            password_input.focus_handle(cx).focus(window, cx);
        }

        let theme = cx.theme();
        let border = theme.colors.border;
        let muted = theme.colors.muted;
        let muted_fg = theme.colors.muted_foreground;
        let fg = theme.colors.foreground;
        let danger = theme.colors.danger;
        let warning = theme.colors.warning;

        let validation_error = form_entity.read(cx).validation_error.clone();

        let submit_store = store_entity.clone();
        let submit_form = form_entity.clone();
        let submit_input = password_input.clone();

        dialog
            .w(px(480.0))
            .title(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .size(px(34.0))
                            .rounded(px(8.0))
                            .bg(warning.opacity(0.16))
                            .text_color(warning)
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .child(Icon::new(IconName::Settings).size(px(16.0))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(fg)
                                    .child(rust_i18n::t!("sudo_modal.title").to_string()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(muted_fg)
                                    .child(
                                        rust_i18n::t!(
                                            "sudo_modal.subtitle",
                                            tool = tool.display_name()
                                        )
                                        .to_string(),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .py_2()
                    // Transparent command preview
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(muted_fg)
                                    .child(rust_i18n::t!("sudo_modal.command_label").to_string()),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .px_3()
                                    .py_2()
                                    .rounded(px(8.0))
                                    .bg(muted)
                                    .border_1()
                                    .border_color(border)
                                    .text_xs()
                                    .text_color(fg)
                                    .child(command_preview.clone()),
                            ),
                    )
                    // Masked password input with eye toggle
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
                                    .child(rust_i18n::t!("sudo_modal.password_label").to_string()),
                            )
                            .child(crate::ui::blur_on_click_out(
                                &password_input,
                                Input::new(&password_input).mask_toggle(),
                            ))
                            .when_some(validation_error, |d, err| {
                                d.child(div().text_xs().text_color(danger).child(err))
                            }),
                    )
                    // Security note
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(rust_i18n::t!("sudo_modal.security_note").to_string()),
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
                        Button::new("sudo-cancel")
                            .secondary()
                            .outline()
                            .label(rust_i18n::t!("sudo_modal.cancel").to_string())
                            .on_click(|_ev, window, cx| {
                                window.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("sudo-submit")
                            .primary()
                            .icon(Icon::new(IconName::ArrowDown))
                            .label(
                                rust_i18n::t!("sudo_modal.submit", tool = tool.display_name())
                                    .to_string(),
                            )
                            .on_click(move |_ev, window, cx| {
                                try_submit_sudo(
                                    &submit_store,
                                    &submit_form,
                                    &submit_input,
                                    tool,
                                    window,
                                    cx,
                                );
                            }),
                    ),
            )
    });
}
