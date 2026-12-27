//! Shared, stateless UI primitives for `aegis-workbench` (risk/tone pills,
//! chips, breadcrumbs, section headings, and hazard badges).
//!
//! All colours come from [`Tokens`] or the color-blind-safe risk palette,
//! matching both light and dark themes.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::time::Duration;

use aegis_client::table::Tone;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Animation, AnimationElement, AnimationExt as _, App, BoxShadow, Div, ElementId, FocusHandle,
    Hsla, InteractiveElement, IntoElement, ListAlignment, ListOffset, ListState, MouseButton,
    ParentElement as _, Pixels, Role, SharedString, Stateful, StatefulInteractiveElement, Styled,
    Text, Window, div, px,
};
use gpui_component::notification::Notification;
use gpui_component::{ActiveTheme as _, StyledExt as _, Theme, WindowExt as _, h_flex};

use super::color;
use crate::theme::Tokens;

thread_local! {
    /// How often each text was drawn in this frame; `None` while no screen
    /// reader listens.
    static SAID: RefCell<Option<HashMap<u64, usize>>> = const { RefCell::new(None) };
    /// Whether the mouse button went down on a [`Pressable`].
    static PRESSED: Cell<bool> = const { Cell::new(false) };
    /// The colour of the focus ring in this frame.
    static RING: Cell<Hsla> = const { Cell::new(gpui::black()) };
}

/// Makes a box with a click action a whole button.
pub(super) trait Pressable: StatefulInteractiveElement {
    /// Read out as a button, reached with Tab, used with Enter or Space. Its
    /// texts are its name. A mouse click leaves the keyboard to the page
    /// around it, so that its arrow keys go on working. Not for parts of a
    /// list or table that has the keyboard itself.
    fn pressable(self) -> Self {
        // Inside the box, so nothing cuts it off.
        let ring = BoxShadow::new(px(0.), px(0.), RING.get())
            .spread_radius(px(2.))
            .inset();
        self.role(Role::Button)
            .tab_index(0)
            .focus_visible(|s| s.shadow(vec![ring]))
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                window.prevent_default();
                PRESSED.set(true);
            })
    }
}

impl<E: StatefulInteractiveElement> Pressable for E {}

/// A page or panel that has the keyboard while none of its fields has it.
pub(super) trait HoldsKeyboard: InteractiveElement {
    /// Takes the keyboard on a click, also on a click on a [`Pressable`].
    fn holds_keyboard(self, handle: &FocusHandle) -> Self {
        let own = handle.clone();
        self.track_focus(handle)
            .capture_any_mouse_down(|_, _, _| PRESSED.set(false))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if PRESSED.take() {
                    window.focus(&own, cx);
                }
            })
    }
}

impl<E: InteractiveElement> HoldsKeyboard for E {}

/// Starts a frame for [`said`] and [`Pressable`]. The outermost view calls
/// this first.
pub(super) fn begin_texts(window: &Window, cx: &App) {
    RING.set(cx.theme().ring);
    SAID.set(window.is_a11y_active().then(HashMap::new));
}

/// Makes every panel draw again in each frame while a screen reader listens.
///
/// The dock takes a panel that did not change from a cache, and gpui then
/// leaves everything in it out of what the screen reader gets. A panel is
/// taken only if its text style is the same as before, so this changes a
/// colour nobody sees.
// ponytail: remove when gpui keeps the accessible nodes of cached views.
pub(super) fn heard_panels<E: Styled>(root: E) -> E {
    thread_local!(static ODD: Cell<bool> = const { Cell::new(false) });
    if !speaking() {
        return root;
    }
    let odd = !ODD.get();
    ODD.set(odd);
    root.text_bg(gpui::hsla(0., 0., if odd { 1. } else { 0. }, 0.))
}

/// Whether a screen reader listens, so labels are worth building.
pub(super) fn speaking() -> bool {
    SAID.with_borrow(Option::is_some)
}

/// `text`, also for a screen reader: gpui shows a plain string to the eyes
/// only. Text that an element already has as its label is drawn plainly.
pub(super) fn said(text: impl Into<SharedString>) -> Text {
    let text = text.into();
    let id = SAID.with_borrow_mut(|said| {
        let mut hash = DefaultHasher::new();
        let seen = said.as_mut().filter(|_| !text.is_empty())?;
        text.hash(&mut hash);
        let nth = seen.entry(hash.finish()).or_default();
        *nth += 1;
        // Two equal texts need two ids.
        nth.hash(&mut hash);
        Some(ElementId::Integer(hash.finish()))
    });
    match id {
        Some(id) => Text::new(id, text),
        None => Text::new_inaccessible(text),
    }
}

/// The height of a row of one line, for the rows of a list not drawn yet.
pub(super) const ROW_HEIGHT: Pixels = px(28.);

/// The place in a list of `gpui::list`, which draws only the rows in view.
pub(super) fn rows_in_view() -> ListState {
    ListState::new(0, ListAlignment::Top, px(200.))
}

/// Tells `list` how many rows there are now. It stays where it is.
pub(super) fn fit_rows(list: &ListState, count: usize) {
    if list.item_count() != count {
        let top = list.logical_scroll_top();
        list.reset_with_uniform_height(count, ROW_HEIGHT);
        list.scroll_to(top);
    }
}

/// Scrolls `list` as little as needed to show row `ix`. No row is higher
/// than `most`, as far as one can tell before it is drawn.
pub(super) fn reveal_row(list: &ListState, ix: usize, most: Pixels) {
    let top = list.logical_scroll_top().item_ix;
    if ix <= top || list.bounds_for_item(ix).is_some() {
        list.scroll_to_reveal_item(ix);
        return;
    }
    // Not drawn since the rows changed, so its place is a guess.
    if most * (ix - top + 1) > list.viewport_bounds().size.height {
        let item_ix = ix.saturating_sub(2);
        let offset_in_item = px(0.);
        list.scroll_to(ListOffset {
            item_ix,
            offset_in_item,
        });
    }
}

/// Fade-in entrance for popovers and inline panels: 160 ms ease-out.
/// [`App::reduce_motion`](gpui::App::reduce_motion) renders the end state
/// statically, so the animation never blocks anyone.
#[must_use]
pub fn fade_in<E>(id: impl Into<ElementId>, el: E) -> AnimationElement<E>
where
    E: IntoElement + Styled + 'static,
{
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(160)).with_easing(gpui::ease_out_quint()),
        |el, t| el.opacity(t),
    )
}

/// Monospace font family for code blocks and raw Markdown source, per
/// platform (`Menlo` exists only on macOS, so hard-coding it broke Windows
/// and Linux with a fallback font).
#[must_use]
pub fn mono_font() -> SharedString {
    if cfg!(target_os = "macos") {
        "SF Mono".into()
    } else if cfg!(target_os = "windows") {
        "Consolas".into()
    } else {
        "DejaVu Sans Mono".into()
    }
}

/// Duration of one eased canvas zoom step.
pub const ZOOM_ANIM_MS: u128 = 180;

/// Quintic ease-out, matching `gpui::ease_out_quint`.
#[must_use]
pub fn ease_out_quint(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u * u * u
}

/// Pushes a toast notification when the window carries the gpui-component
/// root. The real app opens its window through gpui-kit, so it does; a bare
/// test window does not, and there the status-bar note alone is shown.
pub fn toast(window: &mut Window, note: Notification, cx: &mut App) {
    if window
        .root::<gpui_component::Root>()
        .is_some_and(|root| root.is_some())
    {
        window.push_notification(note, cx);
    }
}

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
pub fn segment(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    state: Segment,
    t: &Tokens,
) -> Stateful<Div> {
    let base = (div().id(id).pressable().role(Role::RadioButton))
        .aria_toggled((state != Segment::Other).into())
        .px_2()
        .py_0p5()
        .rounded_sm()
        .text_xs();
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
    base.cursor_pointer().child(said(label.into()))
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
        .child(said(text.into()))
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
        .child(said(text.into()))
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
                    .child(said(seg.clone())),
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
