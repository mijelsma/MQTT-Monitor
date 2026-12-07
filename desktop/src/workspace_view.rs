use gpui::{
    AnyElement, Context, Div, FontWeight, Hsla, MouseButton, Render, SharedString, Stateful,
    WeakEntity, Window, WindowControlArea, div, prelude::*, px,
};
use gpui_component::{
    IconName, PixelsExt, Sizable,
    button::{Button, ButtonCustomVariant, ButtonVariants},
    input::Input,
    menu::{DropdownMenu, PopupMenu, PopupMenuItem},
    tooltip::Tooltip,
};
use mqtt_monitor::ConnectionState;

use crate::monitor::state_name;
use crate::preferences::{Scope, WordMatch};
use crate::settings::SettingsSection;
use crate::theme::Palette;
use crate::workspace::{Page, Workspace};
use crate::{FindTopics, GoBack, OpenSettings};

const TOOLBAR_HEIGHT: f32 = if cfg!(target_os = "macos") {
    46.0
} else {
    62.5
};
const STATUS_HEIGHT: f32 = 28.0;

pub(crate) fn window_toolbar(theme: Palette, window: &Window) -> Div {
    div()
        .h(px(TOOLBAR_HEIGHT))
        .w_full()
        .flex_shrink_0()
        .px(px(11.0))
        .gap(px(5.0))
        .flex()
        .items_center()
        .bg(theme.background)
        .border_b_1()
        .border_color(theme.border)
        .when(
            cfg!(target_os = "macos") && !window.is_fullscreen(),
            |bar| {
                bar.child(
                    window_drag_area("window-controls-inset")
                        .w(px(72.0))
                        .flex_shrink_0(),
                )
            },
        )
}

pub(crate) fn window_drag_area(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .h_full()
        .window_control_area(WindowControlArea::Drag)
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "capacity-probe")]
        crate::capacity_probe::InteractionProbe::observe(self);
        let theme = Palette::new(
            Palette::dark(self.preferences.appearance, window.appearance()),
            self.preferences.accent_color,
        );
        let mut opacity = 1.0;
        if let Some(started) = self.route_started {
            let time = started.elapsed().as_secs_f32() / 0.14;
            if time < 1.0 && self.preferences.animations {
                opacity = 0.82 + 0.18 * (1.0 - (1.0 - time).powi(3));
                window.request_animation_frame();
            } else {
                self.route_started = None;
            }
        }
        let page = match self.page {
            Page::Monitor => self.monitor_view(theme, window, cx),
            Page::Settings => self.settings_view(theme, window, cx),
            Page::Dashboard => self.dashboard_view(theme, window, cx),
        };
        div()
            .id("workspace")
            .key_context("MonitorWorkspace")
            .track_focus(&self.focus)
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.primary)
            .text_size(px(13.0))
            .line_height(px(19.0))
            .on_action(cx.listener(|view, _: &OpenSettings, window, cx| {
                view.navigate(Page::Settings, window, cx)
            }))
            .on_action(cx.listener(|view, _: &FindTopics, window, cx| view.find(window, cx)))
            .on_action(cx.listener(|view, _: &GoBack, window, cx| {
                if view.editor.is_some() {
                    view.editor = None;
                    view.chart_form_subscriptions.clear();
                    cx.notify();
                } else {
                    view.go_back(window, cx);
                }
            }))
            .on_mouse_move(
                cx.listener(|view, event: &gpui::MouseMoveEvent, window, cx| {
                    if view.dragging_split {
                        let width = window.viewport_size().width.as_f32();
                        let minimum = (230.0 / width).min(0.45);
                        view.preferences.split_fraction =
                            (event.position.x.as_f32() / width).clamp(minimum, 1.0 - minimum);
                        cx.notify();
                    } else if let Some(resize) = view.panel_resize {
                        view.panels.resize(resize, event.position.y.as_f32());
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    view.panel_resize = None;
                    if view.dragging_split {
                        view.dragging_split = false;
                        view.save(cx);
                    }
                }),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .opacity(opacity)
                    .child(page),
            )
            .when_some(self.notice.as_ref(), |root, (text, error)| {
                root.child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .h(px(38.0))
                        .bg(theme.surface)
                        .border_t_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_color(if *error { theme.error } else { theme.success })
                                .child(text.clone()),
                        )
                        .child(
                            Button::new("notice-close")
                                .small()
                                .ghost()
                                .icon(IconName::Close)
                                .tooltip("Dismiss")
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.notice = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when(
                self.preferences.show_status && self.page == Page::Monitor,
                |root| root.child(self.status(theme)),
            )
    }
}

impl Workspace {
    fn monitor_view(&self, theme: Palette, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let width = window.viewport_size().width.as_f32();
        let initial = self.preferences.split_fraction * width;
        let left = initial.clamp(210.0, width - 210.0);
        let footer = if self.preferences.show_status {
            STATUS_HEIGHT
        } else {
            0.0
        };
        let alert = if self.notice.is_some() { 38.0 } else { 0.0 };
        let content_height =
            (window.viewport_size().height.as_f32() - TOOLBAR_HEIGHT - footer - alert).max(0.0);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.toolbar(theme, window, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .w(px(left))
                            .h_full()
                            .flex_shrink_0()
                            .child(self.topic_tree(theme, left, cx)),
                    )
                    .child(
                        div()
                            .id("workspace-split")
                            .w(px(9.0))
                            .h_full()
                            .flex_shrink_0()
                            .relative()
                            .cursor(gpui::CursorStyle::ResizeLeftRight)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|view, _, _, cx| {
                                    view.dragging_split = true;
                                    cx.notify();
                                }),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(4.0))
                                    .h_full()
                                    .w(px(1.0))
                                    .bg(theme.border),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(2.0))
                                    .top(gpui::relative(0.48))
                                    .w(px(5.0))
                                    .h(px(36.0))
                                    .rounded_full()
                                    .bg(theme.border),
                            ),
                    )
                    .child(self.inspector(theme, content_height, window, cx)),
            )
            .when(self.confirm_clear, |pane| {
                pane.child(self.clear_confirmation(theme, cx))
            })
            .into_any_element()
    }

    fn toolbar(&self, theme: Palette, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let width = window.viewport_size().width.as_f32();
        let compact = width < 740.0;
        let scope = self.monitor.scope;
        let scope_view = cx.entity().downgrade();
        let word_view = scope_view.clone();
        let compact_view = scope_view.clone();
        let words = self.monitor.words;
        let active = self.monitor.active();
        let brokers: Vec<_> = self
            .preferences
            .brokers
            .iter()
            .map(|broker| broker.name.clone())
            .collect();
        let broker_view = cx.entity().downgrade();
        let active_broker = self.preferences.active;
        let connected_color = if self.monitor.connection() == ConnectionState::Connected {
            theme.success
        } else {
            theme.muted
        };
        let any_expanded = self.monitor.outline.iter().any(|row| row.expanded);
        window_toolbar(theme, window)
            .child(
                theme
                    .surface()
                    .h(px(if cfg!(target_os = "macos") {
                        34.0
                    } else {
                        40.0
                    }))
                    .rounded(px(9.0))
                    .bg(theme.control)
                    .min_w_0()
                    .w(px((width * 0.49).min(500.0)))
                    .flex()
                    .items_center()
                    .px_1()
                    .child(
                        Input::new(&self.search)
                            .small()
                            .appearance(false)
                            .focus_bordered(false)
                            .cleanable(true)
                            .prefix(theme.icon(IconName::Search, theme.muted))
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(div().w(px(0.5)).h(px(18.0)).bg(theme.border))
                    .when_else(
                        compact,
                        |search| {
                            search.child(
                                Button::new("search-options")
                                    .small()
                                    .ghost()
                                    .flex_shrink_0()
                                    .icon(IconName::Settings2)
                                    .text_color(theme.secondary)
                                    .dropdown_menu(move |menu, _, _| {
                                        search_scope_menu(
                                            word_match_menu(menu, words, &compact_view).separator(),
                                            scope,
                                            &compact_view,
                                        )
                                    }),
                            )
                        },
                        |search| {
                            search
                                .child(
                                    Button::new("word-match")
                                        .small()
                                        .ghost()
                                        .flex_shrink_0()
                                        .text_color(theme.secondary)
                                        .tooltip("Change search match mode")
                                        .child(search_choice(theme, words.name()))
                                        .dropdown_menu(move |menu, _, _| {
                                            word_match_menu(menu, words, &word_view)
                                        }),
                                )
                                .child(div().w(px(0.5)).h(px(18.0)).bg(theme.border))
                                .child(
                                    Button::new("search-scope")
                                        .small()
                                        .ghost()
                                        .flex_shrink_0()
                                        .text_color(theme.secondary)
                                        .tooltip("Change search scope")
                                        .child(search_choice(theme, scope.name()))
                                        .dropdown_menu(move |menu, _, _| {
                                            search_scope_menu(menu, scope, &scope_view)
                                        }),
                                )
                        },
                    ),
            )
            .child(
                Button::new("expand-topics")
                    .small()
                    .ghost()
                    .flex_shrink_0()
                    .icon(IconName::ChevronsUpDown)
                    .tooltip(if any_expanded {
                        "Collapse all topics"
                    } else {
                        "Expand all topics"
                    })
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.monitor.set_expanded(!any_expanded);
                        view.reset_topic_scroll();
                        view.refresh_monitor();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("clear-topics")
                    .small()
                    .ghost()
                    .flex_shrink_0()
                    .icon(IconName::Delete)
                    .tooltip("Clear topics")
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.confirm_clear = true;
                        cx.notify();
                    })),
            )
            .child(
                window_drag_area("monitor-window-drag")
                    .min_w(px(10.0))
                    .flex_1(),
            )
            .child(
                theme
                    .surface()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .h(px(36.0))
                    .rounded(px(9.0))
                    .child(
                        Button::new("broker-selector")
                            .small()
                            .ghost()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(div().size(px(9.0)).rounded_full().bg(connected_color))
                                    .child(
                                        div()
                                            .max_w(px(if compact { 88.0 } else { 120.0 }))
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(self.preferences.broker().name.clone()),
                                    )
                                    .child(
                                        theme
                                            .icon(IconName::ChevronsUpDown, theme.muted)
                                            .size(px(12.0)),
                                    ),
                            )
                            .dropdown_menu(move |mut menu, _, _| {
                                for (index, label) in brokers.iter().enumerate() {
                                    let view = broker_view.clone();
                                    menu = menu.item(
                                        PopupMenuItem::new(label.clone())
                                            .checked(index == active_broker)
                                            .on_click(move |_, _, cx| {
                                                let _ = view.update(cx, |view, cx| {
                                                    view.choose_broker(index, cx)
                                                });
                                            }),
                                    );
                                }
                                let view = broker_view.clone();
                                menu.separator().item(
                                    PopupMenuItem::new("Manage Brokers…").on_click(
                                        move |_, window, cx| {
                                            let _ = view.update(cx, |view, cx| {
                                                view.section = SettingsSection::Brokers;
                                                view.navigate(Page::Settings, window, cx);
                                            });
                                        },
                                    ),
                                )
                            }),
                    ),
            )
            .child(
                toolbar_action(
                    theme,
                    "connection",
                    if active {
                        IconName::CircleX
                    } else {
                        IconName::CircleCheck
                    },
                    if active { "Disconnect" } else { "Connect" },
                    cx,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    if view.monitor.active() {
                        view.monitor.disconnect();
                    } else {
                        view.connect(cx);
                    }
                })),
            )
            .child(
                toolbar_action(
                    theme,
                    "dashboard",
                    IconName::LayoutDashboard,
                    "Dashboard",
                    cx,
                )
                .on_click(
                    cx.listener(|view, _, window, cx| view.navigate(Page::Dashboard, window, cx)),
                ),
            )
            .child(
                toolbar_action(theme, "settings", IconName::Settings2, "Settings", cx).on_click(
                    cx.listener(|view, _, window, cx| view.navigate(Page::Settings, window, cx)),
                ),
            )
            .into_any_element()
    }

    fn clear_confirmation(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        div()
            .absolute()
            .inset_0()
            .bg(gpui::black().opacity(0.5))
            .flex()
            .items_center()
            .justify_center()
            .child(
                theme
                    .surface()
                    .p_4()
                    .w(px(340.0))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child("Clear the topic tree and local history?"),
                    )
                    .child(
                        div()
                            .text_color(theme.secondary)
                            .child("Incoming messages will populate the tree again."),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("clear-cancel")
                                    .ghost()
                                    .label("Cancel")
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.confirm_clear = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("clear-confirm")
                                    .danger()
                                    .label("Clear Topics")
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.monitor.clear();
                                        view.reset_topic_scroll();
                                        view.tree_cursor = None;
                                        view.dashboard.reset();
                                        view.confirm_clear = false;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn status(&self, theme: Palette) -> AnyElement {
        let state = self.monitor.connection();
        let broker = self.preferences.broker();
        let state_color = if state == ConnectionState::Connected {
            theme.success
        } else {
            theme.secondary
        };
        let snapshot = self.monitor.snapshot.as_ref();
        let received = snapshot.map_or(0, |view| view.received);
        let untracked = snapshot.map_or(0, |view| view.untracked_messages);
        div()
            .h(px(STATUS_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .border_t_1()
            .border_color(theme.border)
            .text_size(px(11.0))
            .text_color(theme.secondary)
            .child(status_pill(state_name(state), state_color, true))
            .child(status_pill(
                if broker.mqtt5 { "MQTT 5" } else { "MQTT 3.1.1" },
                theme.accent,
                false,
            ))
            .child(div().w(px(208.0)).truncate().child(broker.endpoint()))
            .child(div().flex_1())
            .when_some(
                self.monitor
                    .snapshot
                    .as_ref()
                    .and_then(|view| view.notice.as_ref()),
                |bar, error| {
                    bar.child(
                        div()
                            .max_w(px(230.0))
                            .truncate()
                            .text_color(theme.error)
                            .child(error.clone()),
                    )
                },
            )
            .when(untracked > 0, |bar| {
                bar.child(
                    div()
                        .id("topic-limit-status")
                        .flex_shrink_0()
                        .text_color(theme.amber)
                        .child(format!("{untracked} outside tree"))
                        .tooltip(|window, cx| {
                            Tooltip::new("These messages arrived after the topic tree reached a storage limit.")
                                .build(window, cx)
                        }),
                )
            })
            .child(format!("{received} msgs · {}/s", self.monitor.rate))
            .into_any_element()
    }
}

fn search_choice(theme: Palette, label: &'static str) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .child(label)
        .child(
            theme
                .icon(IconName::ChevronDown, theme.muted)
                .size(px(11.0)),
        )
}

fn word_match_menu(
    mut menu: PopupMenu,
    selected: WordMatch,
    workspace: &WeakEntity<Workspace>,
) -> PopupMenu {
    for choice in [WordMatch::All, WordMatch::Any] {
        let workspace = workspace.clone();
        menu = menu.item(
            PopupMenuItem::new(choice.name())
                .checked(selected == choice)
                .on_click(move |_, _, cx| {
                    let _ = workspace.update(cx, |view, cx| {
                        view.monitor.words = choice;
                        view.reset_topic_search();
                        cx.notify();
                    });
                }),
        );
    }
    menu
}

fn search_scope_menu(
    mut menu: PopupMenu,
    selected: Scope,
    workspace: &WeakEntity<Workspace>,
) -> PopupMenu {
    for scope in Scope::ALL {
        let workspace = workspace.clone();
        menu = menu.item(
            PopupMenuItem::new(scope.name())
                .checked(selected == scope)
                .on_click(move |_, _, cx| {
                    let _ = workspace.update(cx, |view, cx| {
                        view.monitor.scope = scope;
                        view.reset_topic_search();
                        cx.notify();
                    });
                }),
        );
    }
    menu
}

fn status_pill(text: &'static str, color: gpui::Rgba, dot: bool) -> gpui::Div {
    div()
        .px_2()
        .h(px(19.0))
        .rounded_full()
        .flex()
        .items_center()
        .gap_1()
        .bg(Hsla::from(color).opacity(0.12))
        .text_color(color)
        .font_weight(FontWeight::SEMIBOLD)
        .when(dot, |pill| {
            pill.child(div().size(px(5.0)).rounded_full().bg(color))
        })
        .child(text)
}

pub fn toolbar_action(
    theme: Palette,
    id: impl Into<gpui::ElementId>,
    icon: IconName,
    label: &'static str,
    cx: &gpui::App,
) -> Button {
    Button::new(id)
        .size(px(34.0))
        .rounded(px(10.0))
        .flex_shrink_0()
        .icon(icon)
        .tooltip(label)
        .custom(
            ButtonCustomVariant::new(cx)
                .color(theme.control.into())
                .foreground(theme.secondary.into())
                .hover(theme.input.into())
                .active(theme.selected.into()),
        )
}

pub fn empty(
    theme: Palette,
    icon: IconName,
    title: &'static str,
    text: impl Into<SharedString>,
) -> gpui::Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .pt_6()
        .pb_4()
        .px_4()
        .text_center()
        .child(
            div()
                .rounded_full()
                .size(px(48.0))
                .bg(theme.surface)
                .flex()
                .items_center()
                .justify_center()
                .child(theme.icon(icon, theme.muted)),
        )
        .child(div().font_weight(FontWeight::MEDIUM).child(title))
        .child(
            div()
                .text_color(theme.muted)
                .max_w(px(230.0))
                .text_size(px(12.0))
                .child(text.into()),
        )
}
