use gpui_kit::{
    component::{ActiveTheme, Icon},
    prelude::FluentBuilder,
    *,
};

use crate::core::models::MediaKind;
use crate::ui::state::AppStore;

/// Full-window visual overlay shown while dragging a link or shortcut file over Downtone.
pub fn render_drop_overlay(store_entity: &Entity<AppStore>, cx: &App) -> Option<AnyElement> {
    let store = store_entity.read(cx);
    if !store.drop_overlay.active {
        return None;
    }

    let count = store.drop_overlay.count;
    let preview = store.drop_overlay.preview.clone();
    let default_opts = store
        .config
        .default_options_for(store.config.default_media_kind);
    let preset_badge = match default_opts.media_kind {
        MediaKind::Audio => format!(
            "{} · {} · {}",
            rust_i18n::t!("modal.mode_audio"),
            default_opts.format.label(),
            default_opts.quality.label()
        ),
        MediaKind::Video => format!(
            "{} · {} · {}",
            rust_i18n::t!("modal.mode_video"),
            default_opts.format.label(),
            default_opts.quality.label()
        ),
    };

    let title = if count > 1 {
        rust_i18n::t!("drop.title_many", count = count).to_string()
    } else {
        rust_i18n::t!("drop.title").to_string()
    };
    let subtitle = if !preview.is_empty() {
        preview
    } else {
        rust_i18n::t!("drop.subtitle").to_string()
    };

    let theme = cx.theme();
    let surface = theme.colors.table;
    let fg = theme.colors.foreground;
    let muted_fg = theme.colors.muted_foreground;
    let secondary_bg = theme.colors.secondary;
    let border = theme.colors.border;
    let accent: Hsla = rgb(0x6366f1).into();
    let backdrop: Hsla = if theme.is_dark() {
        Hsla {
            h: 0.0,
            s: 0.0,
            l: 0.03,
            a: 0.72,
        }
    } else {
        Hsla {
            h: 0.0,
            s: 0.0,
            l: 0.98,
            a: 0.80,
        }
    };

    Some(
        deferred(
            div()
                .absolute()
                .inset_0()
                .p_6()
                .bg(backdrop)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(460.0))
                        .max_w_full()
                        .p_8()
                        .rounded(px(16.0))
                        .bg(surface)
                        .border_2()
                        .border_color(accent)
                        .shadow_xl()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .size(px(52.0))
                                .rounded(px(14.0))
                                .bg(accent.opacity(0.16))
                                .text_color(accent)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(Icon::empty().path("icons/link.svg").size(px(24.0))),
                        )
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(fg)
                                .text_center()
                                .child(title),
                        )
                        .child(
                            div()
                                .max_w(px(400.0))
                                .text_xs()
                                .text_color(muted_fg)
                                .text_center()
                                .truncate()
                                .child(subtitle),
                        )
                        .when(!preset_badge.is_empty(), |d| {
                            d.child(
                                div()
                                    .mt_1()
                                    .px_3()
                                    .py_1()
                                    .rounded(px(999.0))
                                    .bg(secondary_bg)
                                    .border_1()
                                    .border_color(border)
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(preset_badge),
                            )
                        }),
                ),
        )
        .with_priority(40)
        .into_any_element(),
    )
}
