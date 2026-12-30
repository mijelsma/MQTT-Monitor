//! Traffic area is additive. Heat reflects recent activity, even when area
//! represents all messages in the selected window.
use super::*;
use gpui_kit::{
    ClickEvent, Rgba, canvas,
    component::{menu::ContextMenuExt, tooltip::Tooltip},
};
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(super) struct HeatmapState {
    metric: Metric,
    bounds: Rc<Cell<(f32, f32)>>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Metric {
    Rate,
    Bytes,
    #[default]
    Messages,
}

impl Metric {
    fn label(self) -> &'static str {
        match self {
            Self::Rate => t("Msg/s", "Ber./s"),
            Self::Bytes => "B/s",
            Self::Messages => t("Messages", "Berichten"),
        }
    }

    fn amount(self, s: &TrafficStats) -> f64 {
        match self {
            Self::Rate => s.rate,
            Self::Bytes => s.throughput,
            Self::Messages => s.messages as f64,
        }
    }

    fn format(self, value: f64) -> String {
        match self {
            Self::Rate => rate(value),
            Self::Bytes => format!("{}/s", bytes(value)),
            Self::Messages => format!("{value:.0}"),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}
impl Rect {
    fn cut(self, ratio: f32) -> (Rect, Rect) {
        if self.w >= self.h {
            let w = self.w * ratio;
            (
                Rect { w, ..self },
                Rect {
                    x: self.x + w,
                    w: self.w - w,
                    ..self
                },
            )
        } else {
            let h = self.h * ratio;
            (
                Rect { h, ..self },
                Rect {
                    y: self.y + h,
                    h: self.h - h,
                    ..self
                },
            )
        }
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Group,
    Tile,
    Direct,
    Other,
}

#[derive(Clone, Copy)]
struct Item {
    index: usize,
    kind: Kind,
    weight: f64,
    activity: f64,
    topics: u32,
    bounds: Rect,
}

// Divide near half the total, always along the long axis. Sorting by weight
// before subdivision isolates outliers and keeps neighbouring labels together.
fn partition(items: &mut [Item], bounds: Rect) {
    if items.len() < 2 {
        if let Some(item) = items.first_mut() {
            item.bounds = bounds;
        }
        return;
    }
    let sum: f64 = items.iter().map(|x| x.weight).sum();
    let mut left = items[0].weight;
    let mut n = 1;
    while n + 1 < items.len() && left + items[n].weight * 0.5 < sum * 0.5 {
        left += items[n].weight;
        n += 1;
    }
    let (a, b) = bounds.cut((left / sum).clamp(0., 1.) as f32);
    let (first, rest) = items.split_at_mut(n);
    partition(first, a);
    partition(rest, b);
}

fn layout(
    tree: &[Branch],
    parent: usize,
    metric: Metric,
    bounds: Rect,
    depth: usize,
    out: &mut Vec<Item>,
) {
    let branch = &tree[parent];
    let total = metric.amount(&branch.stats);
    if total <= 0. || bounds.w <= 0. || bounds.h <= 0. {
        return;
    }
    let mut direct = Item {
        index: parent,
        kind: Kind::Direct,
        weight: total,
        activity: branch.stats.rate,
        topics: branch.stats.topics,
        bounds,
    };
    let mut items = Vec::new();
    let mut other = Item {
        index: parent,
        kind: Kind::Other,
        weight: 0.,
        activity: 0.,
        topics: 0,
        bounds,
    };
    let mut add = |item: Item| {
        if item.weight <= 0. {
            return;
        }
        let area = (item.weight / total) as f32 * bounds.w * bounds.h;
        if matches!(item.kind, Kind::Other) || area < 740. {
            other.weight += item.weight;
            other.activity += item.activity;
            other.topics += item.topics;
        } else {
            items.push(item);
        }
    };
    for &index in &branch.children {
        let child = &tree[index];
        let weight = metric.amount(&child.stats);
        direct.weight -= weight;
        direct.activity -= child.stats.rate;
        direct.topics = direct.topics.saturating_sub(child.stats.topics);
        add(Item {
            index,
            kind: if child.other { Kind::Other } else { Kind::Tile },
            weight,
            activity: child.stats.rate,
            topics: child.stats.topics,
            bounds,
        });
    }
    // A publish to "a" must still be visible alongside "a/b".
    if direct.topics > 0 && direct.weight > total * 1e-12 {
        if branch.children.is_empty() {
            direct.kind = Kind::Tile;
        }
        add(direct);
    }
    if other.weight > 0. {
        items.push(other);
    }
    items.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    partition(&mut items, bounds);
    for mut item in items {
        let b = item.bounds;
        let has_children = !tree[item.index].children.is_empty();
        if matches!(item.kind, Kind::Tile) && has_children && depth < 2 && b.w >= 118. && b.h >= 88.
        {
            item.kind = Kind::Group;
            item.bounds.h = 23.;
            out.push(item);
            layout(
                tree,
                item.index,
                metric,
                Rect {
                    y: b.y + 23.,
                    h: b.h - 23.,
                    ..b
                },
                depth + 1,
                out,
            );
        } else {
            out.push(item);
        }
    }
}

fn shade(theme: Palette, activity: f64, peak: f64) -> Rgba {
    let fraction = (activity / peak.max(f64::EPSILON)).clamp(0., 1.).sqrt() as f32;
    theme.surface.blend(Rgba {
        a: 0.065 + 0.38 * fraction,
        ..theme.accent
    })
}

impl Workspace {
    pub(super) fn traffic_heatmap(
        &self,
        theme: Palette,
        _: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = &self.traffic.heatmap;
        let metric = state.metric;
        let (w, h) = state.bounds.get();
        let tree = &self.traffic.tree;
        let mut tiles = Vec::new();
        if !tree.is_empty() {
            layout(tree, 0, metric, Rect { x: 0., y: 0., w, h }, 0, &mut tiles);
        }
        let peak = tiles
            .iter()
            .filter(|i| !matches!(i.kind, Kind::Group))
            .map(|i| i.activity)
            .fold(0., f64::max);
        let bounds = state.bounds.clone();
        let controls = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .h(px(36.))
            .gap_1()
            .px_2()
            .text_color(theme.secondary)
            .text_size(px(11.))
            .when(w > 335., |d| {
                d.child(div().mr_1().child(t("Area", "Oppervlak")))
            })
            .children(
                [Metric::Messages, Metric::Rate, Metric::Bytes].map(|choice| {
                    Button::new(("traffic-heat-metric", choice as usize))
                        .small()
                        .ghost()
                        .label(choice.label())
                        .rounded(px(6.))
                        .bg(if metric == choice {
                            theme.selected
                        } else {
                            theme.background
                        })
                        .text_color(if metric == choice {
                            theme.accent
                        } else {
                            theme.secondary
                        })
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.traffic.heatmap.metric = choice;
                            cx.notify();
                        }))
                }),
            )
            .when(w > 455., |d| {
                d.child(div().flex_1())
                    .child(t("Quiet", "Rustig"))
                    .children((0..6).map(|i| {
                        div()
                            .size(px(10.))
                            .rounded(px(2.))
                            .bg(shade(theme, (i * i) as f64, 25.))
                    }))
                    .child(t("Busy", "Druk"))
            });
        let empty = t(
            "No traffic for this metric. Choose another metric or time window.",
            "Geen verkeer voor deze waarde. Kies een andere waarde of periode.",
        );
        let board = div()
            .relative()
            .flex_1()
            .min_h_0()
            .mx_2()
            .mb_2()
            .overflow_hidden()
            .child(
                canvas(
                    move |b, window, _| {
                        let next = (b.size.width.as_f32(), b.size.height.as_f32());
                        if bounds.replace(next) != next {
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .when(tiles.is_empty() && w > 0., |d| {
                d.child(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .max_w(px(310.))
                                .text_center()
                                .text_color(theme.secondary)
                                .child(empty),
                        ),
                )
            })
            .children(
                tiles
                    .into_iter()
                    .filter(|i| i.bounds.w >= 4. && i.bounds.h >= 4.)
                    .map(|item| self.traffic_heat_tile(item, metric, peak, theme, cx)),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_hidden()
            .child(controls)
            .child(board)
            .into_any_element()
    }

    fn traffic_heat_tile(
        &self,
        item: Item,
        metric: Metric,
        peak: f64,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let branch = &self.traffic.tree[item.index];
        let path = branch.path.clone();
        let active = self.traffic.selected.as_ref() == Some(&path);
        let label = match item.kind {
            Kind::Other => format!("{} · {}", t("Other", "Overig"), item.topics),
            Kind::Direct => format!("{} · {}", branch.label, "direct"),
            _ if branch.label.is_empty() => t("(empty)", "(leeg)").to_string(),
            _ => branch.label.clone(),
        };
        let other = matches!(item.kind, Kind::Other);
        let group = matches!(item.kind, Kind::Group);
        let broker = item.index == 0 && self.traffic.focus.is_none();
        let share =
            100. * item.weight / metric.amount(&self.traffic.tree[0].stats).max(f64::EPSILON);
        let value = metric.format(item.weight);
        let summary = if other { label.clone() } else { path.clone() };
        let tooltip = format!(
            "{summary}\n{} {}   ·   {share:.1}%\n{} {}",
            if metric == Metric::Messages {
                metric.label()
            } else {
                ""
            },
            value,
            item.topics,
            if item.topics == 1 { "topic" } else { "topics" }
        );
        let b = item.bounds;
        let expanded = b.h >= 59. && b.w >= 88.;
        let big = b.h >= 95. && b.w >= 145.;
        let background = if group {
            theme.pane
        } else if other {
            theme.control
        } else {
            shade(theme, item.activity, peak)
        };
        let mut cell = div()
            .id(("traffic-heat-tile", item.index * 4 + item.kind as usize))
            .debug_selector(move || format!("traffic-heat-{}", item.index * 4 + item.kind as usize))
            .size_full()
            .cursor_pointer()
            .flex()
            .flex_col()
            .justify_center()
            .overflow_hidden()
            .rounded(px(if group { 4. } else { 7. }))
            .border_1()
            .border_color(if active && !other {
                theme.accent
            } else {
                background
            })
            .bg(background)
            .hover(move |d| d.border_color(theme.accent))
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
            .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                if other {
                    view.traffic_other((!broker).then(|| path.clone()), cx);
                } else if event.click_count() > 1 {
                    view.traffic_focus(Some(path.clone()), cx);
                } else {
                    view.traffic_select(path.clone(), cx);
                }
            }));
        if b.w >= 47. && b.h >= 20. {
            cell =
                cell.px(px(if big { 12. } else { 6. }))
                    .text_color(theme.primary)
                    .text_size(px(if big { 14. } else { 11. }))
                    .line_height(px(if big { 20. } else { 15. }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(label),
                            )
                            .when(group && b.w > 145., |d| d.child(format!("{share:.1}%"))),
                    )
                    .when(expanded, |d| {
                        d.child(
                            div()
                                .truncate()
                                .mt_1()
                                .text_size(px(if big { 17. } else { 12. }))
                                .child(value),
                        )
                    })
                    .when(big, |d| {
                        d.child(div().truncate().text_size(px(11.)).child(
                            if metric == Metric::Rate {
                                format!("{share:.1}%")
                            } else {
                                format!("{share:.1}%   ·   {}", rate(item.activity))
                            },
                        ))
                    });
        }
        let cell = if other || broker {
            cell.into_any_element()
        } else {
            cell.context_menu(self.traffic_menu(branch.path.clone(), cx))
                .into_any_element()
        };
        div()
            .absolute()
            .left(px(b.x + 1.))
            .top(px(b.y + 1.))
            .w(px(b.w - 2.))
            .h(px(b.h - 2.))
            .child(cell)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct_and_small_siblings_keep_their_traffic() {
        let branch = |messages, topics, children| Branch {
            stats: TrafficStats {
                messages,
                topics,
                ..Default::default()
            },
            children,
            ..Default::default()
        };
        let tree = vec![
            branch(10_000, 4, vec![1, 2, 3]),
            branch(4998, 1, vec![]),
            branch(1, 1, vec![]),
            branch(1, 1, vec![]),
        ];
        let mut tiles = vec![];
        layout(
            &tree,
            0,
            Metric::Messages,
            Rect {
                w: 600.,
                h: 200.,
                ..Default::default()
            },
            0,
            &mut tiles,
        );
        assert_eq!(tiles.len(), 3);
        assert_eq!(tiles.iter().map(|t| t.weight).sum::<f64>(), 10000.);
        assert!(
            tiles
                .iter()
                .any(|t| matches!(t.kind, Kind::Direct) && t.weight == 5000.)
        );
        assert!(
            tiles
                .iter()
                .any(|t| matches!(t.kind, Kind::Other) && t.topics == 2 && t.weight == 2.)
        );
    }

    #[test]
    fn partition_preserves_proportions_and_stays_inside_bounds() {
        let bounds = Rect {
            x: 5.,
            y: 10.,
            w: 528.,
            h: 303.,
        };
        let mut items = [63., 17., 10., 8., 1., 1.].map(|weight| Item {
            index: 0,
            kind: Kind::Tile,
            weight,
            activity: 0.,
            topics: 1,
            bounds,
        });
        partition(&mut items, bounds);
        for (i, item) in items.iter().enumerate() {
            let b = item.bounds;
            assert!(b.x >= 5. && b.y >= 10. && b.x + b.w <= 533.001 && b.y + b.h <= 313.001);
            assert!((b.w * b.h / (bounds.w * bounds.h) - item.weight as f32 / 100.).abs() < 1e-5);
            for j in &items[..i] {
                let r = j.bounds;
                assert!(
                    (r.x + r.w).min(b.x + b.w) - r.x.max(b.x) < 0.001
                        || (r.y + r.h).min(b.y + b.h) - r.y.max(b.y) < 0.001
                );
            }
        }
    }
}
