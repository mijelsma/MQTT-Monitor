use super::*;
use gpui_kit::{
    Div,
    component::{input::Input, menu::DropdownMenu},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    Search,
    Subscription,
    Qos,
    Retained,
    Active,
    Exclude,
    Min,
    Max,
    Size,
    Top,
    Depth,
}
use Filter::*;

impl Filter {
    fn label(self) -> &'static str {
        match self {
            Search => tr("Search…"),
            Subscription => t("Subscription", "Abonnement"),
            Qos => "QoS",
            Retained => "Retained",
            Active => t("Activity", "Activiteit"),
            Exclude => t("Exclude", "Uitsluiten"),
            Min => t("Min msg/s", "Min ber/s"),
            Max => t("Max msg/s", "Max ber/s"),
            Size => t("Min bytes", "Min bytes"),
            Top => "Top",
            Depth => t("Depth", "Diepte"),
        }
    }
}

impl Workspace {
    fn apply_filter(
        &mut self,
        field: Filter,
        v: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let s = &mut self.traffic;
        let f = &mut s.filter;
        match field {
            Subscription => f.subscription = v.to_string(),
            Qos => f.qos = v.parse().ok(),
            Retained => f.retained = v.parse().ok(),
            Active => f.active = v.parse().ok(),
            Top => f.top = v.parse().unwrap_or_default(),
            Depth => s.depth = v.parse().unwrap_or(4),
            _ => {
                let input = match field {
                    Search => &s.search,
                    Exclude => &s.inputs[0],
                    Min => &s.inputs[1],
                    Max => &s.inputs[2],
                    _ => &s.inputs[3],
                };
                input.update(cx, |field, cx| field.set_value(v.to_owned(), window, cx));
            }
        }
        self.refresh_monitor();
        cx.notify();
    }

    fn filter_choices(&self, field: Filter) -> (String, Vec<(String, String)>) {
        let f = &self.traffic.filter;
        let yes = t("Yes", "Ja");
        let no = t("No", "Nee");
        let choices = |options: &[u32]| {
            options
                .iter()
                .map(|n| (n.to_string(), n.to_string()))
                .collect()
        };
        let option = |v: Option<bool>| v.map(|b| b.to_string()).unwrap_or_default();
        match field {
            Subscription => (
                f.subscription.clone(),
                self.preferences
                    .broker()
                    .subscriptions()
                    .iter()
                    .map(|s| (s.filter.clone(), s.label().to_string()))
                    .collect(),
            ),
            Qos => (
                f.qos.map(|v| v.to_string()).unwrap_or_default(),
                choices(&[0, 1, 2]),
            ),
            Retained => (
                option(f.retained),
                vec![("true".into(), yes.into()), ("false".into(), no.into())],
            ),
            Active => (
                option(f.active),
                vec![
                    ("true".into(), t("Active", "Actief").into()),
                    ("false".into(), t("Inactive", "Inactief").into()),
                ],
            ),
            Top => (f.top.to_string(), choices(&[10, 25, 50, 100])),
            Depth => (
                self.traffic.depth.to_string(),
                choices(&[1, 2, 3, 4, 5, 6, 8, 12]),
            ),
            _ => unreachable!(),
        }
    }

    fn filter_menu(&self, field: Filter, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let owner = cx.weak_entity();
        let (current, mut choices) = self.filter_choices(field);
        if field != Depth {
            choices.insert(
                0,
                (
                    String::new(),
                    if field == Top {
                        "Auto"
                    } else {
                        t("All", "Alle")
                    }
                    .into(),
                ),
            );
        }
        let label = choices
            .iter()
            .find(|c| c.0 == current)
            .unwrap_or(&choices[0])
            .1
            .clone();
        let current = if field == Top && current == "0" {
            String::new()
        } else {
            current
        };
        let active = if field == Depth {
            current != "4"
        } else {
            !current.is_empty()
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .min_w_0()
            .flex_1()
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(theme.secondary)
                    .truncate()
                    .child(field.label()),
            )
            .child(
                Button::new(("traffic-filter", field as usize))
                    .small()
                    .outline()
                    .w_full()
                    .h(px(30.))
                    .rounded(px(8.))
                    .bg(theme.input)
                    .when(active, |b| b.bg(theme.selected).text_color(theme.accent))
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .child(
                        theme
                            .icon(IconName::ChevronDown, theme.secondary)
                            .size(px(12.)),
                    )
                    .dropdown_menu(move |mut menu, _, _| {
                        for (value, label) in &choices {
                            let owner = owner.clone();
                            let value = value.clone();
                            menu = menu.item(
                                PopupMenuItem::new(label.clone())
                                    .checked(value == current)
                                    .on_click(move |_, window, cx| {
                                        let _ = owner.update(cx, |view, cx| {
                                            view.apply_filter(field, &value, window, cx)
                                        });
                                    }),
                            );
                        }
                        menu
                    }),
            )
            .into_any_element()
    }

    pub(super) fn filter_panel(
        &self,
        theme: Palette,
        narrow: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        use gpui_kit::Focusable;
        let s = &self.traffic;
        let n = |i: usize| {
            s.inputs[i]
                .read(cx)
                .value()
                .replace(',', ".")
                .parse::<f64>()
                .ok()
        };
        let invalid = matches!((n(1),n(2)),(Some(min),Some(max)) if min>max);
        let menus = [Subscription, Qos, Retained, Active, Top, Depth];
        let inputs = [Exclude, Min, Max, Size];
        let input_cols = if narrow { 2 } else { 4 };
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .bg(theme.pane)
            .px_3()
            .pb_3()
            .gap_2()
            .children(menus.chunks(if narrow { 3 } else { 6 }).map(|row| {
                div()
                    .flex()
                    .gap_2()
                    .children(row.iter().map(|&field| self.filter_menu(field, theme, cx)))
            }))
            .children(inputs.chunks(input_cols).enumerate().map(|(row, fields)| {
                div()
                    .flex()
                    .gap_2()
                    .children(fields.iter().enumerate().map(|(column, &field)| {
                        let i = row * input_cols + column;
                        let label = if field == Exclude {
                            t("Exclude · e.g. $SYS/#", "Uitsluiten · bijv. $SYS/#")
                        } else {
                            field.label()
                        };
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(theme.secondary)
                                    .truncate()
                                    .child(label),
                            )
                            .child(
                                theme
                                    .surface()
                                    .h(px(30.))
                                    .rounded(px(8.))
                                    .flex()
                                    .items_center()
                                    .bg(theme.input)
                                    .when(!s.inputs[i].read(cx).value().is_empty(), |b| {
                                        b.bg(theme.selected)
                                    })
                                    .when(
                                        s.inputs[i].read(cx).focus_handle(cx).is_focused(window),
                                        |b| b.border_color(Hsla::from(theme.accent).opacity(0.7)),
                                    )
                                    .child(
                                        Input::new(&s.inputs[i])
                                            .aria_label(field.label())
                                            .small()
                                            .appearance(false)
                                            .focus_bordered(false)
                                            .flex_1()
                                            .min_w_0()
                                            .cleanable(true),
                                    ),
                            )
                    }))
            }))
            .when(invalid, |row| {
                row.child(div().text_color(theme.error).child(t(
                    "Minimum rate exceeds maximum.",
                    "De minimumsnelheid ligt boven het maximum.",
                )))
            })
    }

    pub(super) fn filter_chips(
        &self,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> (usize, Option<Div>) {
        let s = &self.traffic;
        let f = &s.filter;
        let mut chips = Vec::new();
        if let Some(path) = s.focus.as_deref() {
            let mut path_so_far = String::new();
            let depth = path.matches('/').count();
            for (i, part) in path.split('/').enumerate() {
                if i > 0 {
                    path_so_far.push('/');
                }
                path_so_far.push_str(part);
                if i + 3 < depth {
                    continue;
                }
                let target = path_so_far.clone();
                chips.push(
                    Button::new(("traffic-crumb", i))
                        .small()
                        .ghost()
                        .icon(IconName::ChevronRight)
                        .child(
                            div()
                                .max_w(px(112.))
                                .truncate()
                                .child(if part.is_empty() { "∅" } else { part }.to_owned()),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.traffic_focus(Some(target.clone()), cx)
                        })),
                );
            }
            chips.insert(
                0,
                Button::new("traffic-root")
                    .small()
                    .ghost()
                    .label(t("All topics", "Alle topics"))
                    .text_color(theme.accent)
                    .on_click(cx.listener(|v, _, _, cx| v.traffic_focus(None, cx))),
            );
        }
        let mut filters = Vec::new();
        if !s.search.read(cx).value().is_empty() {
            filters.push((Search, s.search.read(cx).value().to_string()));
        }
        for (i, field) in [Exclude, Min, Max, Size].into_iter().enumerate() {
            let value = s.inputs[i].read(cx).value();
            if !value.is_empty() {
                filters.push((field, value.to_string()));
            }
        }
        for (field, active) in [
            (Subscription, !f.subscription.is_empty()),
            (Qos, f.qos.is_some()),
            (Active, f.active.is_some()),
            (Retained, f.retained.is_some()),
            (Top, f.top > 0),
            (Depth, s.depth != 4),
        ] {
            if active {
                let (v, choices) = self.filter_choices(field);
                filters.push((
                    field,
                    choices.into_iter().find(|c| c.0 == v).map_or(v, |c| c.1),
                ));
            }
        }
        if chips.is_empty() && filters.is_empty() {
            return (0, None);
        }
        let count = filters.iter().filter(|(field, _)| *field != Search).count();
        let clear = !filters.is_empty() || s.focus.is_some();
        for (field, value) in filters {
            let label = if field == Search {
                value
            } else {
                format!("{}  {value}", field.label())
            };
            chips.push(
                Button::new(("traffic-chip", field as usize))
                    .small()
                    .ghost()
                    .rounded(px(7.))
                    .bg(theme.selected)
                    .child(
                        div()
                            .max_w(px(135.))
                            .truncate()
                            .text_color(theme.accent)
                            .text_size(px(11.))
                            .child(label),
                    )
                    .child(theme.icon(IconName::Close, theme.accent).size(px(11.)))
                    .on_click(cx.listener(move |v, _, w, cx| v.apply_filter(field, "", w, cx))),
            );
        }
        (
            count,
            Some(
                div()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .gap_1()
                    .px_3()
                    .pb_2()
                    .bg(theme.pane)
                    .child(
                        div()
                            .id("traffic-chips")
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .gap_1()
                            .overflow_x_scroll()
                            .children(chips),
                    )
                    .when(clear, |d| {
                        d.child(
                            Button::new("clear-traffic")
                                .small()
                                .ghost()
                                .debug_selector(|| "traffic-clear-all".into())
                                .text_size(px(12.))
                                .text_color(theme.secondary)
                                .label(t("Clear all", "Alles wissen"))
                                .on_click(cx.listener(|v, _, w, cx| {
                                    v.traffic.filter = Default::default();
                                    v.traffic.depth = 4;
                                    for input in
                                        std::iter::once(&v.traffic.search).chain(&v.traffic.inputs)
                                    {
                                        input.update(cx, |f, cx| f.set_value("", w, cx));
                                    }
                                    v.traffic_focus(None, cx);
                                })),
                        )
                    }),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{Preferences, StartupConnection};
    use gpui_kit::{TestAppContext, base::Root, size};

    #[gpui_kit::test]
    fn search_and_filters_share_the_toolbar_and_clear_together(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut workspace = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut v = Workspace::from_preferences(
                    window,
                    cx,
                    None,
                    Preferences {
                        animations: false,
                        check_updates: false,
                        startup_connection: StartupConnection::Disconnected,
                        ..Default::default()
                    },
                    None,
                );
                v.page = Page::Traffic;
                v
            });
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.unwrap();
        for width in [375., 600., 620., 780., 920., 1200.] {
            cx.simulate_resize(size(px(width), px(810.)));
            cx.update(|w, cx| w.draw(cx).clear(cx));
            let views = cx.debug_bounds("traffic-views").unwrap();
            let search = cx.debug_bounds("traffic-search-group").unwrap();
            let filters = cx.debug_bounds("traffic-filters").unwrap();
            assert_eq!(search.size.height, views.size.height);
            assert!(search.right() <= px(width) && search.contains(&filters.center()));
            let header = cx.debug_bounds("traffic-header").unwrap();
            let row = cx.debug_bounds("traffic-main-row").unwrap();
            assert!(header.contains(&search.center()));
            assert!(search.bottom() <= views.top());
            if width >= 600. {
                assert_eq!(search.center().y, row.center().y);
            } else {
                assert!(search.top() >= row.bottom());
            }
        }
        let filters = cx.debug_bounds("traffic-filters").unwrap();
        cx.simulate_click(filters.center(), Default::default());
        cx.update(|w, cx| {
            workspace.update(cx, |v, cx| {
                assert!(v.traffic.filters_open);
                v.find(w, cx);
            })
        });
        cx.simulate_input("site/+/status");
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.debug_bounds("traffic-filter-count").is_none());
        cx.update(|w, cx| {
            workspace.update(cx, |v, cx| {
                assert_eq!(v.traffic.search.read(cx).value().as_ref(), "site/+/status");
                v.apply_filter(Qos, "1", w, cx);
            })
        });
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.debug_bounds("traffic-filter-count").is_some());
        let clear = cx.debug_bounds("traffic-clear-all").unwrap();
        cx.simulate_click(clear.center(), Default::default());
        workspace.read_with(cx, |v, cx| {
            assert!(v.traffic.search.read(cx).value().is_empty());
            assert!(v.traffic.filter.qos.is_none());
        });
    }
}
