//! System item definition tab (`SystemItem.dc.html`): the components,
//! trust boundaries and data flows drawn as one schematic. The layout is the
//! display list `aegis_client::item_diagram` returns; this view paints it.

use aegis_canvas::{Align, Item, Paint, Point};
use aegis_client::item_diagram::ItemDiagram;
use gpui::{
    Bounds, Context, FocusHandle, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    PathBuilder, Pixels, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, canvas, div, point, px,
};
use gpui_component::{ActiveTheme as _, StyledExt as _, h_flex};

use super::color;
use super::panels::dock_panel;
use super::widgets::breadcrumb_bar;
use crate::theme::{Tokens, dark, light};

/// The item definition schematic.
pub struct ItemTab {
    focus_handle: FocusHandle,
    title: SharedString,
    project_name: SharedString,
    diagram: Option<ItemDiagram>,
    light: Tokens,
    dark: Tokens,
}

dock_panel!(ItemTab, "ItemTab");

impl ItemTab {
    /// Builds the tab around `diagram`.
    pub fn new(
        title: SharedString,
        project_name: SharedString,
        diagram: Option<ItemDiagram>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            title,
            project_name,
            diagram,
            light: light(),
            dark: dark(),
        }
    }

    /// The drawing on show; `None` for a project without components.
    #[must_use]
    pub fn diagram(&self) -> Option<&ItemDiagram> {
        self.diagram.as_ref()
    }

    /// Shows `diagram`, built by the workbench after an edit.
    pub fn set_diagram(
        &mut self,
        project_name: SharedString,
        diagram: Option<ItemDiagram>,
        cx: &mut Context<Self>,
    ) {
        self.project_name = project_name;
        self.diagram = diagram;
        cx.notify();
    }
}

fn paint_color(paint: Paint, t: &Tokens) -> Hsla {
    match paint {
        Paint::Sheet => color(&t.sidebar),
        Paint::Panel => color(&t.surface),
        Paint::Ink => color(&t.ink),
        Paint::Graphite | Paint::Tone(_) => color(&t.ink_muted),
        Paint::Rule => color(&t.line_strong),
        Paint::Wash => color(&t.raised),
        Paint::Accent => color(&t.accent),
        Paint::AccentWash => color(&t.accent_wash),
    }
}

impl Render for ItemTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = if cx.theme().is_dark() {
            &self.dark
        } else {
            &self.light
        }
        .clone();
        let (ink, muted, line) = (color(&t.ink), color(&t.ink_muted), color(&t.line));
        let crumbs = [self.project_name.clone(), self.title.clone()];
        let root = div()
            .id("item-tab")
            .size_full()
            .flex()
            .flex_col()
            .bg(color(&t.sidebar))
            .text_color(ink)
            .child(breadcrumb_bar(&crumbs, None, &t));
        let Some(d) = &self.diagram else {
            return root.child(
                div()
                    .p_3()
                    .text_sm()
                    .text_color(muted)
                    .child("No components yet."),
            );
        };
        let header = h_flex()
            .gap_3()
            .px_3()
            .py_1p5()
            .bg(color(&t.raised))
            .border_b_1()
            .border_color(line)
            .text_xs()
            .text_color(muted)
            .child(format!("{} components", d.components))
            .child(format!("{} trust boundaries", d.boundaries))
            .child(format!("{} data flows", d.flows));

        let lines: Vec<(Vec<Point>, Hsla, f32)> = d
            .list
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Polyline { points, stroke } => Some((
                    points.clone(),
                    paint_color(stroke.paint, &t),
                    stroke.width.max(1.0),
                )),
                Item::Curve {
                    from,
                    c1,
                    c2,
                    to,
                    stroke,
                } => Some((
                    vec![*from, *c1, *c2, *to],
                    paint_color(stroke.paint, &t),
                    -stroke.width.max(1.0),
                )),
                _ => None,
            })
            .collect();
        let layer = canvas(
            move |_, _, _| {},
            move |bounds: Bounds<Pixels>, (), window, _| {
                let at = |p: &Point| point(bounds.origin.x + px(p.x), bounds.origin.y + px(p.y));
                for (pts, col, w) in &lines {
                    let mut pb = PathBuilder::stroke(px(w.abs()));
                    if *w < 0.0 && pts.len() == 4 {
                        pb.move_to(at(&pts[0]));
                        pb.cubic_bezier_to(at(&pts[3]), at(&pts[1]), at(&pts[2]));
                    } else if let Some((first, rest)) = pts.split_first() {
                        pb.move_to(at(first));
                        for p in rest {
                            pb.line_to(at(p));
                        }
                    }
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, *col);
                    }
                }
            },
        )
        .size_full()
        .absolute()
        .top_0()
        .left_0();

        let mut surface = div()
            .relative()
            .w(px(d.size.w))
            .h(px(d.size.h))
            .child(layer);
        for (n, item) in d.list.items.iter().enumerate() {
            match item {
                Item::Rect {
                    rect,
                    fill,
                    stroke,
                    radius,
                    ..
                } => {
                    let mut el = div()
                        .absolute()
                        .left(px(rect.origin.x))
                        .top(px(rect.origin.y))
                        .w(px(rect.size.w))
                        .h(px(rect.size.h))
                        .rounded(px(*radius));
                    if let Some(f) = fill {
                        el = el.bg(paint_color(*f, &t));
                    }
                    if let Some(s) = stroke {
                        el = el.border_1().border_color(paint_color(s.paint, &t));
                    }
                    surface = surface.child(el);
                }
                Item::Text {
                    at,
                    text,
                    size,
                    bold,
                    paint,
                    align,
                } => {
                    let mut el = div()
                        .id(("item-text", n))
                        .absolute()
                        .top(px(at.y - size))
                        .text_size(px(*size))
                        .text_color(paint_color(*paint, &t))
                        .child(text.clone());
                    el = match align {
                        Align::Start => el.left(px(at.x)),
                        Align::End => el.right(px(d.size.w - at.x)),
                    };
                    if *bold {
                        el = el.font_semibold();
                    }
                    surface = surface.child(el);
                }
                _ => {}
            }
        }
        root.child(header).child(
            div()
                .id("item-canvas")
                .flex_1()
                .overflow_scroll()
                .p_3()
                .child(surface),
        )
    }
}
