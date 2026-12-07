use std::time::Duration;

use gpui_kit::{
    Animation, AnimationElement, AnimationExt, ElementId, IntoElement, SpringConfig, Styled,
    pulsating_between, px,
};

/// Crisp, well-damped spring (~200ms settle) for the collapsible sidebar.
pub const SPRING_SIDEBAR: SpringConfig = SpringConfig::new(380.0, 36.0, 1.0);

/// Responsive spring for live download progress bar interpolation between yt-dlp ticks.
pub const SPRING_PROGRESS: SpringConfig = SpringConfig::new(300.0, 32.0, 1.0);

/// Page route transition duration (fade + upward glide).
pub const PAGE_TRANSITION_MS: u64 = 170;

/// Drawer / banner / card entrance duration.
pub const PANEL_ENTRANCE_MS: u64 = 160;

/// Per-item cascade delay for staggered card grids and stacked panels.
pub const STAGGER_STEP_MS: u64 = 28;

/// Synced breathing pulse cycle for active download indicators.
pub const PULSE_CYCLE_MS: u64 = 1100;

/// Smooth cubic ease-out curve (`1 - (1 - t)^3`) — decelerates gracefully without
/// burning almost all motion in the first 2 frames like quintic easing does.
pub fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

/// Returns an easing function over `delay_ms + duration_ms` that holds at `0.0`
/// for `delay_ms` and then eases smoothly `0.0 -> 1.0` with [`ease_out_cubic`].
pub fn delayed_ease_out_cubic(delay_ms: u64, duration_ms: u64) -> impl Fn(f32) -> f32 {
    let total = (delay_ms + duration_ms).max(1) as f32;
    let delay_frac = (delay_ms as f32) / total;
    let active_frac = (1.0 - delay_frac).max(f32::EPSILON);
    move |t| {
        if t <= delay_frac {
            0.0
        } else {
            ease_out_cubic((t - delay_frac) / active_frac)
        }
    }
}

/// Applies a smooth fade + vertical glide entrance animation to any styled element.
///
/// Uses `relative().top(...)` so the glide never shifts sibling layout or causes scroll jumps,
/// and automatically respects OS reduced-motion preferences via GPUI's [`AnimationExt`].
pub fn fade_slide_in<E>(
    element: E,
    id: impl Into<ElementId>,
    offset_y_px: f32,
    duration_ms: u64,
) -> AnimationElement<E>
where
    E: Styled + IntoElement + 'static,
{
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(duration_ms)).with_easing(ease_out_cubic),
        move |el, delta| {
            let clamped = delta.clamp(0.0, 1.0);
            el.relative()
                .top(px(offset_y_px * (1.0 - clamped)))
                .opacity(clamped)
        },
    )
}

/// Applies a delayed fade + vertical glide entrance animation for cascading staggered cards.
pub fn fade_slide_in_delayed<E>(
    element: E,
    id: impl Into<ElementId>,
    offset_y_px: f32,
    delay_ms: u64,
    duration_ms: u64,
) -> AnimationElement<E>
where
    E: Styled + IntoElement + 'static,
{
    let total_ms = delay_ms + duration_ms;
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(total_ms))
            .with_easing(delayed_ease_out_cubic(delay_ms, duration_ms)),
        move |el, delta| {
            let clamped = delta.clamp(0.0, 1.0);
            el.relative()
                .top(px(offset_y_px * (1.0 - clamped)))
                .opacity(clamped)
        },
    )
}

/// Applies a smooth fade + horizontal glide entrance animation to any styled element.
pub fn fade_slide_x<E>(
    element: E,
    id: impl Into<ElementId>,
    offset_x_px: f32,
    duration_ms: u64,
) -> AnimationElement<E>
where
    E: Styled + IntoElement + 'static,
{
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(duration_ms)).with_easing(ease_out_cubic),
        move |el, delta| {
            let clamped = delta.clamp(0.0, 1.0);
            el.relative()
                .left(px(offset_x_px * (1.0 - clamped)))
                .opacity(clamped)
        },
    )
}

/// Applies a pure opacity fade-in animation to any styled element.
pub fn fade_in<E>(element: E, id: impl Into<ElementId>, duration_ms: u64) -> AnimationElement<E>
where
    E: Styled + IntoElement + 'static,
{
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(duration_ms)).with_easing(ease_out_cubic),
        |el, delta| el.opacity(delta.clamp(0.0, 1.0)),
    )
}

/// Applies a phase-locked gentle breathing opacity pulse (for live download status dots).
pub fn pulse_opacity<E>(
    element: E,
    id: impl Into<ElementId>,
    min_opacity: f32,
    max_opacity: f32,
) -> AnimationElement<E>
where
    E: Styled + IntoElement + 'static,
{
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(PULSE_CYCLE_MS))
            .repeat_synced()
            .with_easing(pulsating_between(min_opacity, max_opacity)),
        |el, value| el.opacity(value.clamp(0.0, 1.0)),
    )
}

/// Computes a staggered entrance delay (in ms) for card/item `index`.
pub const fn stagger_delay_ms(index: usize, step_ms: u64) -> u64 {
    (index as u64) * step_ms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_presets_are_well_damped_and_settle() {
        let (_, sidebar_zeta) = SPRING_SIDEBAR.canonical();
        let (_, progress_zeta) = SPRING_PROGRESS.canonical();
        assert!(sidebar_zeta > 0.7 && sidebar_zeta < 1.2);
        assert!(progress_zeta > 0.7 && progress_zeta < 1.2);
    }

    #[test]
    fn ease_out_cubic_and_delayed_curve_behave_monotonically() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert!(ease_out_cubic(0.5) > 0.8 && ease_out_cubic(0.5) < 0.95);

        let delayed = delayed_ease_out_cubic(100, 300);
        assert_eq!(delayed(0.0), 0.0);
        assert_eq!(delayed(0.25), 0.0);
        assert!(delayed(0.625) > 0.8 && delayed(0.625) < 0.95);
        assert!((delayed(1.0) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn computes_staggered_delays() {
        assert_eq!(stagger_delay_ms(0, STAGGER_STEP_MS), 0);
        assert_eq!(stagger_delay_ms(1, STAGGER_STEP_MS), STAGGER_STEP_MS);
        assert_eq!(stagger_delay_ms(3, STAGGER_STEP_MS), STAGGER_STEP_MS * 3);
    }
}
