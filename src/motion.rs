// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Short animations. All of them end at once when animations are off in the settings.

use std::time::Duration;

use gpui::{
    Animation, AnimationElement, AnimationExt, ElementId, IntoElement, Rgba, SpringAnimation,
    SpringConfig, Styled, ease_out_quint, px,
};

/// Follows a value without swinging past it. Can be interrupted at any time.
pub fn spring(to: f32) -> SpringAnimation<f32> {
    SpringAnimation::new(SpringConfig::new(620., 50., 1.)).to(to)
}

fn short() -> Animation {
    Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint())
}

/// Fades in when something with a new `id` is drawn.
pub fn fade_in<E: IntoElement + Styled + 'static>(
    element: E,
    id: impl Into<ElementId>,
) -> AnimationElement<E> {
    element.with_animation(id, short(), |element, part| element.opacity(part))
}

/// Like `fade_in`, and moves `by` pixels down into its place.
pub fn drop_in<E: IntoElement + Styled + 'static>(
    element: E,
    by: f32,
    id: impl Into<ElementId>,
) -> AnimationElement<E> {
    element.with_animation(id, short(), move |element, part| {
        element.relative().top(px((part - 1.) * by)).opacity(part)
    })
}

pub fn mix(from: Rgba, to: Rgba, part: f32) -> Rgba {
    let part = part.clamp(0., 1.);
    let mix = |from: f32, to: f32| from + (to - from) * part;
    Rgba {
        r: mix(from.r, to.r),
        g: mix(from.g, to.g),
        b: mix(from.b, to.b),
        a: mix(from.a, to.a),
    }
}
