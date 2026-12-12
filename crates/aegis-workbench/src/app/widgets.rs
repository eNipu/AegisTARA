//! Shared, stateless UI primitives for `aegis-workbench` (risk/tone pills,
//! chips, breadcrumbs, section headings, and hazard badges).
//!
//! All colours come from [`Tokens`] or the color-blind-safe risk palette,
//! matching both light and dark themes.

use aegis_client::table::Tone;
use gpui::prelude::FluentBuilder as _;
use gpui::{Div, Hsla, ParentElement as _, SharedString, Styled as _, div, px};
use gpui_component::{StyledExt as _, Theme, h_flex};

use super::color;
use crate::theme::Tokens;

/// Color-blind-safe `(background, foreground)` pair for a risk/impact [`Tone`].
#[must_use]
pub fn tone_pill_colors(tone: Tone, dark_mode: bool, tokens: &Tokens) -> (Hsla, Hsla) {
    let (bg, fg) = match (tone, dark_mode) {
        (Tone::VeryLow, false) => ("#E1F5EE", "#005A40"),
        (Tone::Low, false) => ("#E3F2FD", "#0B4F7A"),
        (Tone::Medium, false) => ("#FEF3D6", "#7A4D00"),
        (Tone::High, false) => ("#FDE6DC", "#8F2D00"),
        (Tone::VeryLow, true) => ("#0E3329", "#72DFBD"),
        (Tone::Low, true) => ("#123047", "#8BD0F7"),
        (Tone::Medium, true) => ("#3D2B08", "#F5C451"),
        (Tone::High, true) => ("#451C0C", "#FF9E75"),
        (Tone::Unrated, _) => (tokens.raised.as_str(), tokens.ink_muted.as_str()),
    };
    (color(bg), color(fg))
}

/// Compact rounded badge pill with explicit background and foreground colours.
pub fn pill_box(bg: Hsla, fg: Hsla) -> Div {
    div()
        .px_1p5()
        .py_0p5()
        .rounded_sm()
        .bg(bg)
        .text_xs()
        .font_semibold()
        .text_color(fg)
}

/// The row below a page header that holds its columns side by side.
///
/// The columns get the full height, so each can scroll. A plain `h_flex`
/// centres its children, and a tall column would then slide up under the
/// page header.
pub fn columns() -> Div {
    div().flex().flex_1().w_full().min_h_0()
}

/// Bordered neutral chip styled from the active GPUI [`Theme`].
pub fn chip_box(theme: &Theme) -> Div {
    h_flex()
        .items_center()
        .gap_1()
        .px_2()
        .py_0p5()
        .rounded_sm()
        .bg(theme.title_bar)
        .border_1()
        .border_color(theme.border)
        .text_xs()
}

/// Bordered chip with explicit background and border colours.
pub fn styled_chip(bg: Hsla, border: Hsla) -> Div {
    h_flex()
        .items_center()
        .gap_1()
        .px_2()
        .py_0p5()
        .rounded_sm()
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_xs()
}

/// How one state of a [`segment`] is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Segment {
    /// The state the element has.
    Current,
    /// The state the user picked but did not apply yet.
    Picked,
    /// Any other state.
    Other,
}

/// One state in a row of mutually exclusive states, see [`segments`].
pub fn segment(label: impl Into<SharedString>, state: Segment, t: &Tokens) -> Div {
    let base = div().px_2().py_0p5().rounded_sm().text_xs();
    let base = match state {
        Segment::Current => base
            .bg(color(&t.accent_wash))
            .text_color(color(&t.ink))
            .font_semibold(),
        Segment::Picked => base
            .bg(color(&t.accent))
            .text_color(color(&t.surface))
            .font_semibold(),
        Segment::Other => base.text_color(color(&t.ink_muted)),
    };
    base.cursor_pointer().child(label.into())
}

/// The frame around the [`segment`]s of one element.
pub fn segments(t: &Tokens) -> Div {
    h_flex()
        .flex_shrink_0()
        .p_0p5()
        .gap_0p5()
        .rounded_md()
        .border_1()
        .border_color(color(&t.line))
        .bg(color(&t.surface))
}

/// Small uppercase-style section heading used in the inspector, overview, and
/// bottom dock.
pub fn section_heading(text: impl Into<SharedString>, muted: Hsla) -> Div {
    div()
        .text_xs()
        .font_semibold()
        .text_color(muted)
        .child(text.into())
}

/// Prominent warning or error pill for scope hazards (read-only lock, active
/// attacker-profile exclusions).
pub fn hazard_pill(text: impl Into<SharedString>, severe: bool, dark_mode: bool) -> Div {
    let (bg, fg) = match (severe, dark_mode) {
        (true, false) => ("#FDE6DC", "#8F2D00"),
        (false, false) => ("#FEF3D6", "#7A4D00"),
        (true, true) => ("#451C0C", "#FF9E75"),
        (false, true) => ("#3D2B08", "#F5C451"),
    };
    h_flex()
        .items_center()
        .gap_1()
        .px_1p5()
        .py_0p5()
        .rounded_sm()
        .bg(color(bg))
        .text_xs()
        .font_semibold()
        .text_color(color(fg))
        .child(text.into())
}

/// Thin vertical divider for status bars and toolbars.
pub fn bar_sep(line: Hsla) -> Div {
    div().w(px(1.)).h(px(12.)).flex_shrink_0().bg(line)
}

/// Per-tab v3 breadcrumb trail (`Project › Scope › View`), with optional system
/// colour swatch on the scope segment.
pub fn breadcrumb_bar(
    segments: &[SharedString],
    system_color: Option<Hsla>,
    tokens: &Tokens,
) -> Div {
    let muted = color(&tokens.ink_muted);
    let ink = color(&tokens.ink);
    let last = segments.len().saturating_sub(1);
    let items = segments.iter().enumerate().map(|(ix, seg)| {
        let is_last = ix == last;
        let show_swatch = ix == 1 && system_color.is_some();
        h_flex()
            .items_center()
            .gap_1()
            .when(ix > 0, |d| d.child(div().text_color(muted).child("›")))
            .when(show_swatch, |d| {
                d.child(
                    div()
                        .size(px(8.))
                        .rounded(px(2.))
                        .flex_shrink_0()
                        .bg(system_color.unwrap_or(muted)),
                )
            })
            .child(
                div()
                    .when(is_last, |d| d.font_semibold().text_color(ink))
                    .when(!is_last, |d| d.text_color(muted))
                    .child(seg.clone()),
            )
    });
    h_flex()
        .w_full()
        .items_center()
        .gap_1()
        .px_3()
        .py_1()
        .bg(color(&tokens.surface))
        .border_b_1()
        .border_color(color(&tokens.line))
        .text_xs()
        .children(items)
}
