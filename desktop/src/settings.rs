use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyElement, App, Context, Entity, FontWeight, Hsla, IntoElement, SharedString, Window, div,
    prelude::*, px, rgb,
};
use gpui_component::{
    Disableable, IconName, PixelsExt, Selectable, Sizable,
    button::{Button, ButtonCustomVariant, ButtonVariants},
    input::{Input, InputState},
    slider::Slider,
    switch::Switch,
};

use crate::panel_motion::Panel;
use crate::preferences::{
    Appearance, Broker, ChartSource, ChartStyle, Preferences, Scope, WordMatch,
};
use crate::theme::{Palette, contrast_foreground};
use crate::workspace::{Page, Workspace};
use crate::workspace_view::{window_drag_area, window_toolbar};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Brokers,
    Dashboard,
    Variables,
    Shortcuts,
    Monitoring,
    Interface,
    Advanced,
    About,
}

impl SettingsSection {
    const ALL: [Self; 8] = [
        Self::Brokers,
        Self::Dashboard,
        Self::Variables,
        Self::Shortcuts,
        Self::Monitoring,
        Self::Interface,
        Self::Advanced,
        Self::About,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Brokers => "Brokers",
            Self::Dashboard => "Dashboard",
            Self::Variables => "Variables",
            Self::Shortcuts => "Shortcuts",
            Self::Monitoring => "Monitoring",
            Self::Interface => "User Interface",
            Self::Advanced => "Advanced",
            Self::About => "About",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Brokers => "Configure MQTT brokers.",
            Self::Dashboard => "Manage charts for the selected broker.",
            Self::Variables => "Reuse values in publish topics and payloads.",
            Self::Shortcuts => "Manage your saved publish drafts.",
            Self::Monitoring => "Configure live message-rate sampling.",
            Self::Interface => "Appearance and layout preferences.",
            Self::Advanced => "Inspect the local runtime and storage.",
            Self::About => "MQTT Monitor for desktop.",
        }
    }

    pub fn matches(self, query: &str) -> bool {
        let keywords = match self {
            Self::Brokers => "connection host port subscription protocol mqtt qos add",
            Self::Dashboard => "charts graphs visualizations layout",
            Self::Variables => "variables interpolation placeholders templates",
            Self::Shortcuts => "publish drafts shortcuts",
            Self::Monitoring => "rate sample size search filtering qos",
            Self::Interface => {
                "theme dark light density compact animation speed panels layout appearance topic preview badges accent"
            }
            Self::Advanced => "memory storage history buffer advanced runtime diagnostics",
            Self::About => "version license about",
        };
        let index = format!("{} {keywords}", self.title().to_ascii_lowercase());
        query.split_whitespace().all(|word| index.contains(word))
    }

    fn icon(self) -> IconName {
        match self {
            Self::Brokers => IconName::Inbox,
            Self::Dashboard => IconName::LayoutDashboard,
            Self::Variables => IconName::CaseSensitive,
            Self::Shortcuts => IconName::Star,
            Self::Monitoring => IconName::ChartPie,
            Self::Interface => IconName::Palette,
            Self::Advanced => IconName::Settings2,
            Self::About => IconName::Info,
        }
    }
}

pub enum Editor {
    Broker(BrokerEditor),
    Variable(VariableEditor),
    Chart(ChartEditor),
}

pub struct BrokerEditor {
    index: Option<usize>,
    name: Entity<InputState>,
    host: Entity<InputState>,
    port: Entity<InputState>,
    filter: Entity<InputState>,
    mqtt5: bool,
    qos: u8,
}

pub struct VariableEditor {
    previous: Option<String>,
    key: Entity<InputState>,
    value: Entity<InputState>,
}

pub struct ChartEditor {
    index: Option<usize>,
    title: Entity<InputState>,
    topic: Entity<InputState>,
    pointer: Entity<InputState>,
    unit: Entity<InputState>,
    style: ChartStyle,
}

impl Workspace {
    pub fn settings_view(
        &self,
        theme: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let sidebar_width = if window.viewport_size().width.as_f32() < 740.0 {
            220.0
        } else {
            300.0
        };
        let query = self
            .settings_search
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        let visible_sections = SettingsSection::ALL
            .into_iter()
            .filter(|section| section.matches(&query))
            .collect::<Vec<_>>();
        let sidebar = div()
            .w(px(sidebar_width))
            .flex_shrink_0()
            .h_full()
            .bg(theme.surface)
            .border_r_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .p(px(10.0))
            .gap_1()
            .when(!cfg!(target_os = "macos"), |sidebar| {
                sidebar.child(
                    div()
                        .flex()
                        .justify_start()
                        .child(self.settings_back(theme, cx)),
                )
            })
            .child(
                div()
                    .px(px(6.0))
                    .pt_2()
                    .pb_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(22.0))
                            .font_weight(FontWeight::BOLD)
                            .child("Settings"),
                    )
                    .child(
                        Button::new("settings-find")
                            .small()
                            .ghost()
                            .icon(IconName::Search)
                            .text_color(theme.muted)
                            .tooltip("Find settings")
                            .on_click(cx.listener(|view, _, window, cx| view.find(window, cx))),
                    ),
            )
            .when(self.settings_search_open, |pane| {
                pane.child(
                    Input::new(&self.settings_search)
                        .small()
                        .cleanable(true)
                        .prefix(theme.icon(IconName::Search, theme.muted)),
                )
            })
            .child(
                div()
                    .id("settings-navigation")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when(visible_sections.is_empty(), |pane| {
                        pane.child(
                            div()
                                .px_2()
                                .py_3()
                                .text_color(theme.secondary)
                                .child("No matching settings"),
                        )
                    })
                    .children(visible_sections.into_iter().map(|section| {
                        let active = section == self.section;
                        div()
                            .id(("settings-section", section as usize))
                            .h(px(38.0))
                            .px_3()
                            .flex()
                            .items_center()
                            .gap_3()
                            .rounded(px(10.0))
                            .cursor_pointer()
                            .bg(if active {
                                Hsla::from(theme.accent).opacity(0.13)
                            } else {
                                theme.surface.into()
                            })
                            .hover(|style| style.bg(theme.control))
                            .child(theme.icon(
                                section.icon(),
                                if active { theme.accent } else { theme.muted },
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .font_weight(if active {
                                        gpui::FontWeight::SEMIBOLD
                                    } else {
                                        gpui::FontWeight::NORMAL
                                    })
                                    .child(section.title()),
                            )
                            .child(
                                theme
                                    .icon(IconName::ChevronRight, theme.muted)
                                    .size(px(13.0)),
                            )
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.select_settings_section(section, window, cx);
                            }))
                    })),
            );
        let panel = if self.editor.is_some() {
            self.editor_view(theme, cx)
        } else {
            match self.section {
                SettingsSection::Brokers => self.brokers_view(theme, cx),
                SettingsSection::Dashboard => self.chart_settings(theme, cx),
                SettingsSection::Variables => self.variables_view(theme, cx),
                SettingsSection::Shortcuts => self.shortcuts_view(theme, cx),
                SettingsSection::Monitoring => self.monitoring_view(theme, cx),
                SettingsSection::Interface => self.interface_view(theme, cx),
                SettingsSection::Advanced => self.advanced_view(theme),
                SettingsSection::About => self.about_view(theme),
            }
        };
        let content = div().flex().flex_1().min_h_0().child(sidebar).child(
            div()
                .id("settings-scroll")
                .size_full()
                .min_w_0()
                .flex_1()
                .overflow_y_scroll()
                .child(
                    div()
                        .max_w(px(760.0))
                        .p_6()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(25.0))
                                        .line_height(px(30.0))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .child(self.section.title()),
                                )
                                .child(
                                    div()
                                        .text_color(theme.secondary)
                                        .child(self.section.description()),
                                ),
                        )
                        .child(panel),
                ),
        );
        div()
            .size_full()
            .flex()
            .flex_col()
            .when(cfg!(target_os = "macos"), |page| {
                page.child(
                    window_toolbar(theme, window)
                        .child(self.settings_back(theme, cx))
                        .child(window_drag_area("settings-window-drag").flex_1()),
                )
            })
            .child(content)
            .into_any_element()
    }

    fn settings_back(&self, theme: Palette, cx: &mut Context<Self>) -> Button {
        Button::new("settings-back")
            .ghost()
            .icon(IconName::ChevronLeft)
            .label("Back")
            .text_color(theme.accent)
            .on_click(cx.listener(|view, _, window, cx| view.go_back(window, cx)))
    }

    fn brokers_view(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let brokers = self
            .preferences
            .brokers
            .iter()
            .enumerate()
            .map(|(index, broker)| {
                let active = index == self.preferences.active;
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px(px(14.0))
                    .h(px(58.0))
                    .child(div().w(px(3.0)).h(px(28.0)).rounded_full().bg(if active {
                        theme.success
                    } else {
                        theme.accent
                    }))
                    .child(
                        div()
                            .id(("broker-edit", index))
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.edit_broker(Some(index), None, window, cx)
                            }))
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(broker.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(theme.secondary)
                                    .truncate()
                                    .child(broker.endpoint()),
                            ),
                    )
                    .child(if active {
                        theme.badge("Active", theme.success).into_any_element()
                    } else {
                        Button::new(("use-broker", index))
                            .small()
                            .outline()
                            .label("Use")
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.choose_broker(index, cx)),
                            )
                            .into_any_element()
                    })
                    .child(
                        Button::new(("duplicate-broker", index))
                            .small()
                            .ghost()
                            .icon(IconName::Copy)
                            .tooltip("Duplicate broker")
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.edit_broker(None, Some(index), window, cx)
                            })),
                    )
                    .child(
                        Button::new(("delete-broker", index))
                            .small()
                            .ghost()
                            .icon(IconName::Delete)
                            .tooltip("Delete broker")
                            .disabled(self.preferences.brokers.len() == 1)
                            .text_color(theme.error)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.confirm_delete_broker = Some(index);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(("open-broker", index))
                            .small()
                            .ghost()
                            .icon(IconName::ChevronRight)
                            .tooltip("Edit broker")
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.edit_broker(Some(index), None, window, cx)
                            })),
                    )
            });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_title(theme, "CONNECTIONS"))
            .child(theme.surface().children(brokers))
            .when_some(self.confirm_delete_broker, |pane, index| {
                pane.child(self.delete_broker_confirmation(index, theme, cx))
            })
            .child(
                div().px_6().child(
                    Button::new("add-broker")
                        .primary()
                        .icon(IconName::Plus)
                        .label("Add Broker")
                        .w_full()
                        .h(px(44.0))
                        .rounded_full()
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.edit_broker(None, None, window, cx)
                        })),
                ),
            )
            .into_any_element()
    }

    fn delete_broker_confirmation(
        &self,
        index: usize,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        theme
            .surface()
            .p_3()
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().child("Delete this broker profile?"))
            .child(
                Button::new("cancel-broker-delete")
                    .ghost()
                    .label("Cancel")
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.confirm_delete_broker = None;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("confirm-broker-delete")
                    .danger()
                    .label("Delete")
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if view.preferences.brokers.len() > 1 {
                            if index == view.preferences.active {
                                view.choose_broker(usize::from(index == 0), cx);
                            }
                            let broker = view.preferences.brokers.remove(index);
                            if view.preferences.active > index {
                                view.preferences.active -= 1;
                            }
                            view.preferences.charts.remove(&broker.name);
                        }
                        view.confirm_delete_broker = None;
                        view.save(cx);
                    })),
            )
            .into_any_element()
    }

    fn interface_view(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let appearance = self.preferences.appearance;
        let theme_choices = [
            (Appearance::System, "System", IconName::Frame),
            (Appearance::Light, "Light", IconName::Sun),
            (Appearance::Dark, "Dark", IconName::Moon),
        ];
        let palette = [
            ("Indigo", 0x6366F1),
            ("Violet", 0x8B5CF6),
            ("Pink", 0xEC4899),
            ("Red", 0xEF4444),
            ("Orange", 0xF97316),
            ("Amber", 0xF59E0B),
            ("Green", 0x22C55E),
            ("Emerald", 0x10B981),
            ("Teal", 0x14B8A6),
            ("Cyan", 0x06B6D4),
            ("Sky", 0x0EA5E9),
            ("Blue", 0x3B82F6),
        ];
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_title(theme, "APPEARANCE"))
            .child(
                theme
                    .surface()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        appearance_row(theme, "Theme Mode").child(div().flex().gap_1().children(
                            theme_choices.into_iter().enumerate().map(
                                |(index, (choice, name, icon))| {
                                    let active = appearance == choice;
                                    appearance_choice(
                                        ("appearance-choice", index),
                                        name,
                                        active,
                                        theme,
                                        cx,
                                    )
                                    .h(px(59.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .gap_1()
                                            .child(theme.icon(
                                                icon,
                                                if active {
                                                    theme.on_accent
                                                } else {
                                                    theme.primary
                                                },
                                            ))
                                            .child(div().text_size(px(11.0)).child(name)),
                                    )
                                    .on_click(cx.listener(
                                        move |view, _, window, cx| {
                                            view.preferences.appearance = choice;
                                            view.update_theme(window, cx);
                                            view.save(cx);
                                        },
                                    ))
                                },
                            ),
                        )),
                    )
                    .child(
                        appearance_row(theme, "Accent color").child(
                            div().flex().flex_wrap().gap(px(7.0)).children(
                                palette
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, (name, value))| {
                                        let color = rgb(value);
                                        let active = self.preferences.accent_color == value;
                                        Button::new(("accent-choice", index))
                                            .small()
                                            .size(px(28.0))
                                            .flex_shrink_0()
                                            .rounded(px(6.0))
                                            .tooltip(name)
                                            .custom(
                                                ButtonCustomVariant::new(cx)
                                                    .color(color.into())
                                                    .hover(Hsla::from(color).opacity(0.75))
                                                    .active(color.into())
                                                    .foreground(contrast_foreground(color).into())
                                                    .border(if active {
                                                        theme.primary.into()
                                                    } else {
                                                        gpui::transparent_black()
                                                    }),
                                            )
                                            .when(active, |button| button.icon(IconName::Check))
                                            .on_click(cx.listener(move |view, _, window, cx| {
                                                view.preferences.accent_color = value;
                                                view.update_theme(window, cx);
                                                view.save(cx);
                                            }))
                                    }),
                            ),
                        ),
                    )
                    .child(
                        appearance_row(theme, "Display density").child(
                            div().flex().gap_1().children(
                                [(false, "Comfortable"), (true, "Compact")]
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, (compact, label))| {
                                        appearance_choice(
                                            ("density", index),
                                            label,
                                            self.preferences.compact_rows == compact,
                                            theme,
                                            cx,
                                        )
                                        .h(px(34.0))
                                        .label(label)
                                        .text_size(px(11.0))
                                        .on_click(
                                            cx.listener(move |view, _, _, cx| {
                                                view.preferences.compact_rows = compact;
                                                view.reset_topic_scroll();
                                                view.save(cx);
                                            }),
                                        )
                                    }),
                            ),
                        ),
                    )
                    .child(Self::toggle(
                        theme,
                        "status",
                        "Status bar",
                        "Show the broker, protocol, and message rate.",
                        self.preferences.show_status,
                        |prefs, checked| prefs.show_status = checked,
                        cx,
                    )),
            )
            .child(section_title(theme, "TOPIC TREE"))
            .child(
                theme
                    .surface()
                    .child(Self::toggle(
                        theme,
                        "previews",
                        "Payload previews",
                        "Show the latest value next to each topic.",
                        self.preferences.show_previews,
                        |prefs, checked| prefs.show_previews = checked,
                        cx,
                    ))
                    .child(Self::toggle(
                        theme,
                        "counts",
                        "Topic and message counts",
                        "Show count badges on the tree.",
                        self.preferences.show_counts,
                        |prefs, checked| prefs.show_counts = checked,
                        cx,
                    ))
                    .child(Self::toggle(
                        theme,
                        "topic-activity",
                        "Highlight topic activity",
                        "Briefly highlight topics and branches when messages arrive.",
                        self.preferences.topic_activity,
                        |prefs, checked| prefs.topic_activity = checked,
                        cx,
                    )),
            )
            .child(section_title(theme, "ANIMATIONS"))
            .child(
                theme
                    .surface()
                    .child(Self::toggle(
                        theme,
                        "motion",
                        "Inspector animations",
                        "Ease panel height as sections open and close.",
                        self.preferences.animations,
                        |prefs, checked| prefs.animations = checked,
                        cx,
                    ))
                    .when(self.preferences.animations, |card| {
                        card.child(setting_row(
                            theme,
                            "Animation speed",
                            "Adjust the speed of inspector transitions.",
                            div()
                                .w(px(158.0))
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(Slider::new(&self.animation_speed).w(px(106.0)))
                                .child(format!("{}%", self.preferences.animation_speed)),
                        ))
                    }),
            )
            .child(section_title(theme, "INSPECTOR AT STARTUP"))
            .child(
                theme
                    .surface()
                    .children(Panel::ALL.into_iter().map(|panel| {
                        Self::toggle(
                            theme,
                            ("default-panel", panel.index()),
                            panel.name(),
                            "Start with this section expanded.",
                            self.preferences.default_panels[panel.index()],
                            move |prefs, checked| prefs.default_panels[panel.index()] = checked,
                            cx,
                        )
                    })),
            )
            .into_any_element()
    }

    fn monitoring_view(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_title(theme, "RATE SAMPLING"))
            .child(
                theme
                    .surface()
                    .w_full()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child("Rate sample size"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(theme.secondary)
                                            .child("Messages used to calculate the rate"),
                                    ),
                            )
                            .child(
                                theme
                                    .badge(self.preferences.rate_samples.to_string(), theme.accent),
                            ),
                    )
                    .child(Slider::new(&self.rate_samples).w_full())
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .text_color(theme.muted)
                            .text_size(px(11.0))
                            .child("2")
                            .child("50"),
                    ),
            )
            .child(section_title(theme, "SEARCH DEFAULTS"))
            .child(
                theme
                    .surface()
                    .child(setting_row(
                        theme,
                        "Scope",
                        "Where a search looks for matches.",
                        div()
                            .flex()
                            .gap_1()
                            .children(Scope::ALL.into_iter().enumerate().map(|(index, scope)| {
                                Button::new(("default-scope", index))
                                    .small()
                                    .outline()
                                    .label(scope.name())
                                    .selected(self.preferences.default_scope == scope)
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.preferences.default_scope = scope;
                                        view.monitor.scope = scope;
                                        view.reset_topic_search();
                                        view.save(cx);
                                    }))
                            })),
                    ))
                    .child(setting_row(
                        theme,
                        "Match",
                        "How multiple search words are combined.",
                        div().flex().gap_1().children(
                            [WordMatch::All, WordMatch::Any]
                                .into_iter()
                                .enumerate()
                                .map(|(index, words)| {
                                    Button::new(("default-match", index))
                                        .small()
                                        .outline()
                                        .label(words.name())
                                        .selected(self.preferences.default_match == words)
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            view.preferences.default_match = words;
                                            view.monitor.words = words;
                                            view.reset_topic_search();
                                            view.save(cx);
                                        }))
                                }),
                        ),
                    )),
            )
            .child(section_title(theme, "PUBLISHING"))
            .child(theme.surface().child(setting_row(
                theme,
                "Default publish QoS",
                "Set the initial quality of service for new drafts.",
                div().flex().gap_1().children((0_u8..=2).map(|qos| {
                    Button::new(("default-qos", usize::from(qos)))
                        .small()
                        .outline()
                        .label(qos.to_string())
                        .selected(self.preferences.default_publish_qos == qos)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.preferences.default_publish_qos = qos;
                            view.publish_qos = qos;
                            view.save(cx);
                        }))
                })),
            )))
            .into_any_element()
    }

    fn advanced_view(&self, theme: Palette) -> AnyElement {
        let buffered = self
            .monitor
            .snapshot
            .as_ref()
            .map_or(0, |view| view.buffered_bytes);
        let untracked = self
            .monitor
            .snapshot
            .as_ref()
            .map_or(0, |view| view.untracked_messages);
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_title(theme, "RUNNING SESSION"))
            .child(
                theme
                    .surface()
                    .child(setting_row(
                        theme,
                        "Latest payloads",
                        "Current usage of the 64 MiB payload buffer.",
                        format!("{:.1} MiB", buffered as f64 / (1024.0 * 1024.0)),
                    ))
                    .child(setting_row(
                        theme,
                        "History buffer",
                        "Up to 2,048 previous messages share an 8 MiB payload budget.",
                        "8 MiB",
                    ))
                    .child(setting_row(
                        theme,
                        "Untracked messages",
                        "Messages above the topic index limit.",
                        untracked.to_string(),
                    )),
            )
            .child(section_title(theme, "STORAGE"))
            .child(
                theme
                    .surface()
                    .child(div().p_4().text_color(theme.secondary).child(
                        self.store.as_ref().map_or_else(
                            || "Settings are available for this session.".into(),
                            |store| store.path().display().to_string(),
                        ),
                    )),
            )
            .into_any_element()
    }

    fn about_view(&self, theme: Palette) -> AnyElement {
        theme
            .surface()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_size(px(18.0))
                    .child("MQTT Monitor"),
            )
            .child(format!(
                "Version {} · GPUI desktop",
                env!("CARGO_PKG_VERSION")
            ))
            .child(
                div()
                    .text_color(theme.secondary)
                    .child("MQTT 5 and MQTT 3.1.1"),
            )
            .child(
                div()
                    .text_color(theme.secondary)
                    .child("GNU Affero General Public License, version 3"),
            )
            .into_any_element()
    }

    fn toggle(
        theme: Palette,
        id: impl Into<gpui::ElementId>,
        label: &'static str,
        subtitle: &'static str,
        checked: bool,
        update: impl Fn(&mut Preferences, bool) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        setting_row(
            theme,
            label,
            subtitle,
            Switch::new(id).checked(checked).on_click(cx.listener(
                move |view, checked: &bool, _, cx| {
                    update(&mut view.preferences, *checked);
                    view.save(cx);
                },
            )),
        )
    }

    fn variables_view(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let rows = self
            .preferences
            .variables
            .iter()
            .enumerate()
            .map(|(index, (key, value))| {
                let edit_key = key.clone();
                let delete_key = key.clone();
                item_row(
                    theme,
                    key.clone(),
                    value.clone(),
                    Button::new(("edit-variable", index))
                        .small()
                        .outline()
                        .label("Edit")
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.edit_variable(Some(edit_key.clone()), window, cx)
                        })),
                    Button::new(("delete-variable", index))
                        .small()
                        .ghost()
                        .icon(IconName::Delete)
                        .tooltip("Delete variable")
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.preferences.variables.remove(&delete_key);
                            view.save(cx);
                        })),
                )
            });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_color(theme.secondary)
                    .child("Insert ${name} into a publish topic or payload to use its value."),
            )
            .when(!self.preferences.variables.is_empty(), |pane| {
                pane.child(theme.surface().children(rows))
            })
            .child(
                Button::new("add-variable")
                    .primary()
                    .icon(IconName::Plus)
                    .label("Add Variable")
                    .on_click(
                        cx.listener(|view, _, window, cx| view.edit_variable(None, window, cx)),
                    ),
            )
            .into_any_element()
    }

    fn shortcuts_view(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        if self.preferences.shortcuts.is_empty() {
            return theme
                .surface()
                .p_4()
                .text_color(theme.secondary)
                .child("Save a publish draft from the inspector to add a shortcut.")
                .into_any_element();
        }
        theme
            .surface()
            .children(
                self.preferences
                    .shortcuts
                    .iter()
                    .enumerate()
                    .map(|(index, draft)| {
                        let draft_to_load = draft.clone();
                        item_row(
                            theme,
                            draft.topic.clone(),
                            format!("QoS {} · {} bytes", draft.qos, draft.payload.len()),
                            Button::new(("open-shortcut", index))
                                .small()
                                .outline()
                                .label("Open")
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.navigate(Page::Monitor, window, cx);
                                    view.load_draft(draft_to_load.clone(), window, cx);
                                })),
                            Button::new(("delete-shortcut", index))
                                .small()
                                .ghost()
                                .icon(IconName::Delete)
                                .tooltip("Delete shortcut")
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.preferences.shortcuts.remove(index);
                                    view.save(cx);
                                })),
                        )
                    }),
            )
            .into_any_element()
    }

    fn chart_settings(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let charts = self.charts();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_title(theme, "CHARTS"))
            .when(!charts.is_empty(), |pane| {
                pane.child(theme.surface().children(charts.iter().enumerate().map(
                    |(index, chart)| {
                        let source = chart.clone();
                        item_row(
                            theme,
                            chart.title.clone(),
                            chart.topic.clone(),
                            Button::new(("edit-chart", index))
                                .small()
                                .outline()
                                .label("Edit")
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.edit_chart(Some(index), Some(source.clone()), window, cx)
                                })),
                            Button::new(("delete-chart", index))
                                .small()
                                .ghost()
                                .icon(IconName::Delete)
                                .tooltip("Delete chart")
                                .on_click(
                                    cx.listener(move |view, _, _, cx| view.remove_chart(index, cx)),
                                ),
                        )
                    },
                )))
            })
            .child(
                Button::new("settings-add-chart")
                    .primary()
                    .icon(IconName::Plus)
                    .label("Add Chart")
                    .on_click(
                        cx.listener(|view, _, window, cx| view.edit_chart(None, None, window, cx)),
                    ),
            )
            .into_any_element()
    }

    pub fn editor_view(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(editor) = &self.editor else {
            return div().into_any_element();
        };
        let (heading, fields) = match editor {
            Editor::Broker(editor) => (
                if editor.index.is_some() {
                    "Edit Broker"
                } else {
                    "Add Broker"
                },
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(field(theme, "Name", &editor.name))
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(field(theme, "Host", &editor.host))
                            .child(div().w(px(100.0)).child(field(theme, "Port", &editor.port))),
                    )
                    .child(setting_row(
                        theme,
                        "Protocol",
                        "Choose the MQTT protocol version.",
                        div().flex().gap_2().children(
                            [(true, "MQTT 5"), (false, "MQTT 3.1.1")]
                                .into_iter()
                                .enumerate()
                                .map(|(index, (value, label))| {
                                    Button::new(("edit-protocol", index))
                                        .small()
                                        .outline()
                                        .label(label)
                                        .selected(editor.mqtt5 == value)
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            if let Some(Editor::Broker(editor)) = &mut view.editor {
                                                editor.mqtt5 = value;
                                            }
                                            cx.notify();
                                        }))
                                }),
                        ),
                    ))
                    .child(field(theme, "Topic filter", &editor.filter))
                    .child(setting_row(
                        theme,
                        "Subscription QoS",
                        "Quality of service requested by the monitor.",
                        div().flex().gap_1().children((0_u8..=2).map(|qos| {
                            Button::new(("edit-subscription-qos", usize::from(qos)))
                                .small()
                                .outline()
                                .label(qos.to_string())
                                .selected(editor.qos == qos)
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    if let Some(Editor::Broker(editor)) = &mut view.editor {
                                        editor.qos = qos;
                                    }
                                    cx.notify();
                                }))
                        })),
                    )),
            ),
            Editor::Variable(editor) => (
                "Variable",
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(field(theme, "Name", &editor.key))
                    .child(field(theme, "Value", &editor.value)),
            ),
            Editor::Chart(editor) => (
                if editor.index.is_some() {
                    "Edit Chart"
                } else {
                    "Add Chart"
                },
                self.chart_fields(editor, theme, cx),
            ),
        };
        theme
            .surface()
            .p_4()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .text_size(px(17.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(heading),
            )
            .child(fields)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("editor-cancel")
                            .ghost()
                            .label("Cancel")
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.editor = None;
                                view.chart_form_subscriptions.clear();
                                view.notice = None;
                                cx.notify();
                            })),
                    )
                    .child(Button::new("editor-save").primary().label("Save").on_click(
                        cx.listener(|view, _, _, cx| {
                            if let Err(error) = view.commit_editor(cx) {
                                view.report(error.to_string(), true, cx);
                            }
                        }),
                    )),
            )
            .into_any_element()
    }

    pub fn edit_broker(
        &mut self,
        editing: Option<usize>,
        copying: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut broker = editing
            .or(copying)
            .and_then(|index| self.preferences.brokers.get(index))
            .cloned()
            .unwrap_or_default();
        if copying.is_some() {
            broker.name.push_str(" copy");
        } else if editing.is_none() {
            broker.name.clear();
        }
        self.editor = Some(Editor::Broker(BrokerEditor {
            index: editing,
            name: Self::new_input(window, cx, broker.name),
            host: Self::new_input(window, cx, broker.host),
            port: Self::new_input(window, cx, broker.port.to_string()),
            filter: Self::new_input(window, cx, broker.filter),
            mqtt5: broker.mqtt5,
            qos: broker.qos,
        }));
        self.notice = None;
        cx.notify();
    }

    fn edit_variable(&mut self, key: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let value = key
            .as_ref()
            .and_then(|key| self.preferences.variables.get(key))
            .cloned()
            .unwrap_or_default();
        self.editor = Some(Editor::Variable(VariableEditor {
            previous: key.clone(),
            key: Self::new_input(window, cx, key.unwrap_or_default()),
            value: Self::new_input(window, cx, value),
        }));
        self.notice = None;
        cx.notify();
    }

    fn chart_fields(
        &self,
        editor: &ChartEditor,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let source_topic = input_value(&editor.topic, cx);
        let selected_pointer = input_value(&editor.pointer, cx);
        let source = self
            .monitor
            .historical
            .as_ref()
            .or(self.monitor.detail.as_ref())
            .filter(|inspection| inspection.message.topic == source_topic);
        let options = source.map_or(&[][..], |inspection| &inspection.numeric_fields);
        let latest = options
            .iter()
            .find(|field| field.pointer == selected_pointer);
        let pointer_input = editor.pointer.clone();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(field(theme, "Topic", &editor.topic))
            .when(!options.is_empty(), |form| {
                form.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme.secondary)
                        .child("Numeric fields in the latest payload"),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .children(options.iter().enumerate().map(|(index, option)| {
                            let pointer = option.pointer.clone();
                            let input = pointer_input.clone();
                            Button::new(("chart-field", index))
                                .small()
                                .outline()
                                .label(if pointer.is_empty() {
                                    "Payload".to_owned()
                                } else {
                                    pointer.clone()
                                })
                                .selected(pointer == selected_pointer)
                                .on_click(cx.listener(move |_, _, window, cx| {
                                    input.update(cx, |input, cx| {
                                        input.set_value(pointer.clone(), window, cx)
                                    });
                                    cx.notify();
                                }))
                        })),
                )
            })
            .child(field(
                theme,
                "JSON field path (optional for plain numbers)",
                &editor.pointer,
            ))
            .when_some(latest, |form, field| {
                form.child(theme.badge(format!("Latest value  {}", field.value), theme.success))
            })
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(field(theme, "Chart title (optional)", &editor.title))
                    .child(div().w(px(100.0)).child(field(theme, "Unit", &editor.unit))),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .text_color(theme.secondary)
                            .child("Chart type"),
                    )
                    .children(
                        [(ChartStyle::Line, "Line"), (ChartStyle::Bars, "Bars")]
                            .into_iter()
                            .enumerate()
                            .map(|(index, (style, name))| {
                                Button::new(("chart-style", index))
                                    .small()
                                    .outline()
                                    .label(name)
                                    .selected(editor.style == style)
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        if let Some(Editor::Chart(editor)) = &mut view.editor {
                                            editor.style = style;
                                        }
                                        cx.notify();
                                    }))
                            }),
                    ),
            )
    }

    pub fn edit_chart(
        &mut self,
        index: Option<usize>,
        draft: Option<ChartSource>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chart = draft
            .or_else(|| {
                self.monitor
                    .historical
                    .as_ref()
                    .or(self.monitor.detail.as_ref())
                    .map(|inspection| ChartSource {
                        topic: inspection.message.topic.clone(),
                        pointer: inspection
                            .numeric_fields
                            .first()
                            .map_or_else(String::new, |field| field.pointer.clone()),
                        ..ChartSource::default()
                    })
            })
            .unwrap_or_default();
        let topic = Self::new_input(window, cx, chart.topic);
        let pointer = Self::new_input(window, cx, chart.pointer);
        let form_updates = [topic.clone(), pointer.clone()]
            .into_iter()
            .map(|input| {
                cx.subscribe(
                    &input,
                    |_, _, event: &gpui_component::input::InputEvent, cx| {
                        if matches!(event, gpui_component::input::InputEvent::Change) {
                            cx.notify();
                        }
                    },
                )
            })
            .collect();
        self.chart_form_subscriptions = form_updates;
        self.editor = Some(Editor::Chart(ChartEditor {
            index,
            title: Self::new_input(window, cx, chart.title),
            topic,
            pointer,
            unit: Self::new_input(window, cx, chart.unit),
            style: chart.style,
        }));
        self.notice = None;
        cx.notify();
    }

    fn commit_editor(&mut self, cx: &mut Context<Self>) -> Result<()> {
        match self.editor.as_ref() {
            Some(Editor::Broker(editor)) => {
                let broker = Broker {
                    name: input_value(&editor.name, cx).trim().to_owned(),
                    host: input_value(&editor.host, cx).trim().to_owned(),
                    port: input_value(&editor.port, cx)
                        .trim()
                        .parse()
                        .context("Enter a port between 1 and 65535.")?,
                    filter: input_value(&editor.filter, cx),
                    mqtt5: editor.mqtt5,
                    qos: editor.qos,
                };
                self.preferences.validate_broker(&broker, editor.index)?;
                if let Some(index) = editor.index {
                    let old =
                        std::mem::replace(&mut self.preferences.brokers[index], broker.clone());
                    if old.name != broker.name
                        && let Some(charts) = self.preferences.charts.remove(&old.name)
                    {
                        self.preferences.charts.insert(broker.name, charts);
                    }
                    if index == self.preferences.active && self.monitor.active() {
                        self.connect(cx);
                    }
                } else {
                    self.preferences.brokers.push(broker);
                }
            }
            Some(Editor::Variable(editor)) => {
                let key = input_value(&editor.key, cx).trim().to_owned();
                ensure!(
                    !key.is_empty() && key.chars().all(|c| c.is_alphanumeric() || c == '_'),
                    "Use letters, numbers, or underscores in the variable name."
                );
                ensure!(
                    editor.previous.as_ref() == Some(&key)
                        || !self.preferences.variables.contains_key(&key),
                    "That variable name is already in use."
                );
                let value = input_value(&editor.value, cx);
                if let Some(previous) = &editor.previous {
                    self.preferences.variables.remove(previous);
                }
                self.preferences.variables.insert(key, value);
            }
            Some(Editor::Chart(editor)) => {
                let topic = input_value(&editor.topic, cx).trim().to_owned();
                let pointer = input_value(&editor.pointer, cx).trim().to_owned();
                let mut title = input_value(&editor.title, cx).trim().to_owned();
                ensure!(
                    !topic.is_empty() && !topic.contains(['+', '#', '\0']),
                    "Enter a full MQTT topic."
                );
                ensure!(
                    pointer.is_empty() || pointer.starts_with('/'),
                    "Start a JSON pointer with /."
                );
                ensure!(
                    editor.index.is_some() || self.charts().len() < 24,
                    "This dashboard supports up to 24 charts."
                );
                if title.is_empty() {
                    title = pointer
                        .rsplit('/')
                        .find(|field| !field.is_empty())
                        .or_else(|| topic.rsplit('/').find(|level| !level.is_empty()))
                        .unwrap_or(&topic)
                        .to_owned();
                }
                self.store_chart(
                    ChartSource {
                        title,
                        topic,
                        pointer,
                        unit: input_value(&editor.unit, cx).trim().to_owned(),
                        style: editor.style,
                    },
                    editor.index,
                );
            }
            None => return Ok(()),
        }
        self.editor = None;
        self.chart_form_subscriptions.clear();
        self.notice = None;
        self.save(cx);
        Ok(())
    }
}

fn input_value(state: &Entity<InputState>, cx: &App) -> String {
    state.read(cx).value().to_string()
}

fn appearance_row(theme: Palette, title: &'static str) -> gpui::Div {
    div()
        .w_full()
        .p_3()
        .flex()
        .flex_col()
        .gap_2()
        .border_b_1()
        .border_color(theme.border)
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
}

fn appearance_choice(
    id: impl Into<gpui::ElementId>,
    tooltip: &'static str,
    active: bool,
    theme: Palette,
    cx: &App,
) -> Button {
    let color = if active {
        theme.accent_fill
    } else {
        theme.input
    };
    Button::new(id)
        .flex_1()
        .min_w_0()
        .rounded(px(9.0))
        .tooltip(tooltip)
        .custom(
            ButtonCustomVariant::new(cx)
                .color(color.into())
                .hover(Hsla::from(color).opacity(0.82))
                .active(color.into())
                .foreground(
                    if active {
                        theme.on_accent
                    } else {
                        theme.primary
                    }
                    .into(),
                )
                .border(Hsla::from(theme.border).opacity(0.65)),
        )
}

fn field(theme: Palette, label: &'static str, state: &Entity<InputState>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .gap_1()
        .child(
            div()
                .text_color(theme.secondary)
                .text_size(px(12.0))
                .child(label),
        )
        .child(Input::new(state))
}

fn section_title(theme: Palette, text: &'static str) -> gpui::Div {
    div()
        .px_1()
        .text_size(px(11.0))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.secondary)
        .child(text)
}

fn setting_row(
    theme: Palette,
    label: &'static str,
    subtitle: &'static str,
    control: impl IntoElement,
) -> AnyElement {
    div()
        .p_3()
        .border_b_1()
        .border_color(theme.border)
        .flex()
        .items_center()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(div().font_weight(gpui::FontWeight::MEDIUM).child(label))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme.secondary)
                        .child(subtitle),
                ),
        )
        .child(control)
        .into_any_element()
}

fn item_row(
    theme: Palette,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    open: Button,
    delete: Button,
) -> AnyElement {
    div()
        .p_3()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(title.into()))
                .child(
                    div()
                        .truncate()
                        .text_size(px(12.0))
                        .text_color(theme.secondary)
                        .child(subtitle.into()),
                ),
        )
        .child(open)
        .child(delete)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_search_finds_controls_by_words_from_their_panel() {
        assert!(SettingsSection::Interface.matches("animation speed"));
        assert!(SettingsSection::Interface.matches("topic preview"));
        assert!(SettingsSection::Brokers.matches("mqtt port"));
        assert!(!SettingsSection::Interface.matches("mqtt port"));
    }
}
