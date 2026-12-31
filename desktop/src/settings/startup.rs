use super::*;
use crate::i18n::localized;

impl Workspace {
    pub(super) fn startup_settings(
        &self,
        theme: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use StartupConnection::*;
        let prefs = &self.preferences;
        let choices = [
            (Connect, MonitorIcon::Connect, tr("Connect all")),
            (Last, MonitorIcon::History, Last.label()),
            (Selected, MonitorIcon::Publish, Selected.label()),
            (Disconnected, MonitorIcon::Disconnect, Disconnected.label()),
        ];
        let count = prefs.startup_targets().len();
        let total = prefs.brokers.len();
        let custom = prefs.brokers.iter().any(|b| b.startup_override.is_some());
        let narrow = window.viewport_size().width < px(410.);
        let defaults = div()
            .grid()
            .grid_cols(if narrow { 1 } else { 2 })
            .gap_2()
            .children(choices.map(|(mode, icon, label)| {
                let active = prefs.startup_connection == mode;
                theme
                    .edit_target(("startup-connection", mode as usize), label)
                    .debug_selector(move || format!("startup-{mode:?}"))
                    .selected(active)
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .h(px(40.))
                    .border_1()
                    .border_color(if active { theme.accent } else { theme.border })
                    .bg(if active {
                        theme.selected
                    } else {
                        theme.surface
                    })
                    .child(
                        theme
                            .icon(
                                icon,
                                if active {
                                    theme.accent
                                } else {
                                    theme.secondary
                                },
                            )
                            .size(px(16.)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(label),
                    )
                    .when(active, |v| {
                        v.child(theme.icon(IconName::Check, theme.accent).size(px(15.)))
                    })
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.preferences.startup_connection = mode;
                        view.save(cx);
                    }))
            }));
        let rows = prefs.brokers.iter().enumerate().map(|(index, broker)| {
            let custom = broker.startup_override;
            let connects = prefs.connects_at_startup(index);
            let owner = cx.weak_entity();
            let label = |choice: Option<StartupConnection>| {
                choice.map_or(tr("Use default"), StartupConnection::label)
            };
            let menu = Button::new(("startup-broker", index))
                .debug_selector(move || format!("startup-broker-{index}"))
                .small()
                .outline()
                .w(px(144.))
                .text_color(if custom.is_some() {
                    theme.accent
                } else {
                    theme.secondary
                })
                .icon(IconName::ChevronDown)
                .label(label(custom))
                .dropdown_menu(move |mut menu, _, _| {
                    for mode in [None, Some(Connect), Some(Last), Some(Disconnected)] {
                        let owner = owner.clone();
                        menu = menu.item(
                            PopupMenuItem::new(label(mode))
                                .checked(custom == mode)
                                .on_click(move |_, _, cx| {
                                    let _ = owner.update(cx, |view, cx| {
                                        if let Some(broker) =
                                            view.preferences.brokers.get_mut(index)
                                        {
                                            broker.startup_override = mode;
                                            view.save(cx);
                                        }
                                    });
                                }),
                        );
                    }
                    menu
                });
            div()
                .flex()
                .items_center()
                .px_3()
                .py_2()
                .gap_2()
                .when(index > 0, |row| row.border_t_1().border_color(theme.border))
                .when(!narrow, |row| {
                    row.child(
                        theme
                            .icon(
                                if connects {
                                    MonitorIcon::Connect
                                } else {
                                    MonitorIcon::Disconnect
                                },
                                if connects { theme.accent } else { theme.muted },
                            )
                            .size(px(16.)),
                    )
                })
                .child(item_details(
                    theme,
                    broker.name.clone(),
                    if connects {
                        tr("Connect on startup")
                    } else {
                        tr("Stay offline")
                    },
                ))
                .child(menu)
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_title(theme, tr("Default for all brokers")))
            .child(defaults)
            .child(
                div()
                    .pt_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(section_title(theme, tr("Per broker")))
                    .child(theme.badge(
                        localized!(
                            "{count} of {total} set to connect",
                            "{count} van {total} verbinden"
                        ),
                        theme.secondary,
                    )),
            )
            .child(theme.surface().children(rows))
            .when(custom, |v| {
                v.child(
                    div().flex().justify_end().child(
                        Button::new("reset-startup-overrides")
                            .ghost()
                            .small()
                            .debug_selector(|| "reset-startup-overrides".into())
                            .icon(IconName::Undo2)
                            .label(tr("Reset overrides"))
                            .on_click(cx.listener(|view, _, _, cx| {
                                for broker in &mut view.preferences.brokers {
                                    broker.startup_override = None;
                                }
                                view.save(cx);
                            })),
                    ),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Broker;
    use gpui_kit::{AppContext, TestAppContext, base::Root, size};

    #[gpui_kit::test]
    fn startup_controls_preview_the_next_launch_without_connecting(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut workspace = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let preferences = Preferences {
                    brokers: vec![
                        Broker::default(),
                        Broker {
                            name: "Remote".into(),
                            startup_override: Some(StartupConnection::Disconnected),
                            ..Default::default()
                        },
                    ],
                    startup_connection: StartupConnection::Disconnected,
                    ..Default::default()
                };
                let mut view = Workspace::from_preferences(window, cx, None, preferences, None);
                view.page = Page::Settings;
                view.section = SettingsSection::Startup;
                view
            });
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.unwrap();
        cx.simulate_resize(size(px(620.), px(800.)));
        let click = |cx: &mut gpui_kit::VisualTestContext, id: &'static str| {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let bounds = cx.debug_bounds(id).expect(id);
            cx.simulate_click(bounds.center(), Default::default());
        };
        click(cx, "startup-Connect");
        assert_eq!(
            workspace.read_with(cx, |v, _| v.preferences.startup_targets()),
            [0]
        );
        click(cx, "reset-startup-overrides");
        assert_eq!(
            workspace.read_with(cx, |v, _| v.preferences.startup_targets()),
            [0, 1]
        );
        click(cx, "startup-broker-1");
        cx.simulate_keystrokes("up enter");
        workspace.read_with(cx, |v, _| {
            assert_eq!(
                v.preferences.brokers[1].startup_override,
                Some(StartupConnection::Disconnected)
            );
            assert_eq!(v.preferences.startup_targets(), [0]);
            assert_eq!(v.connected_broker_count(), 0);
        });
    }

    #[gpui_kit::test]
    #[ignore = "requires Mosquitto on 127.0.0.1:1884"]
    fn startup_isolates_unreachable_brokers(cx: &mut TestAppContext) {
        use mqtt_monitor::ConnectionState;
        use std::time::{Duration, Instant};
        cx.update(gpui_kit::init);
        let mut workspace = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut prefs = Preferences {
                    brokers: vec![Broker::default(); 5],
                    startup_connection: StartupConnection::Connect,
                    connected_brokers: vec![1, 3],
                    ..Default::default()
                };
                prefs.brokers[0].port = 1;
                prefs.brokers[1].startup_override = Some(StartupConnection::Disconnected);
                prefs.brokers[3].startup_override = Some(StartupConnection::Last);
                prefs.brokers[4].startup_override = Some(StartupConnection::Last);
                Workspace::from_preferences(window, cx, None, prefs, None)
            });
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.unwrap();
        cx.run_until_parked();
        cx.background_executor
            .advance_clock(Duration::from_millis(150));
        let start = Instant::now();
        loop {
            cx.run_until_parked();
            let states = workspace.read_with(cx, |v, _| {
                (0..5)
                    .map(|i| v.broker_monitor(i).unwrap().connection())
                    .collect::<Vec<_>>()
            });
            use ConnectionState::*;
            if states == [Retrying, Disconnected, Connected, Connected, Disconnected] {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{:?}",
                states.into_iter().map(state_name).collect::<Vec<_>>()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        workspace.update(cx, |view, cx| {
            assert_eq!(view.preferences.connected_brokers, [0, 2, 3]);
            view.disconnect_broker(0, cx);
            view.preferences.startup_connection = StartupConnection::Last;
            assert_eq!(view.preferences.startup_targets(), [2, 3]);
            for i in [2, 3] {
                view.disconnect_broker(i, cx);
            }
        });
    }
}
