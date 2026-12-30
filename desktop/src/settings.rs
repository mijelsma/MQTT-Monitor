use crate::i18n::tr;
mod broker;
mod item_limit;

pub(crate) use item_limit::ItemLimit;

use anyhow::{Result, ensure};
use broker::BrokerEditor;
use gpui_kit::component::{
    Disableable, IconName, Selectable, Sizable, WindowExt,
    button::{Button, ButtonCustomVariant, ButtonVariant, ButtonVariants},
    input::{Input, InputState},
    label::Label,
    menu::{DropdownMenu, PopupMenuItem},
    scroll::ScrollableElement,
    sidebar::{Sidebar, SidebarGroup, SidebarMenu, SidebarMenuItem},
    slider::Slider,
    switch::Switch,
};
use gpui_kit::{
    AnyElement, App, Context, Entity, FontWeight, Hsla, IntoElement, ScrollHandle, SharedString,
    Window, div, prelude::*, px, rgb,
};

use crate::icons::MonitorIcon;
use crate::monitor::state_name;
use crate::panel_motion::Panel;
use crate::preferences::{
    Appearance, ChartSource, ChartStyle, Preferences, Scope, StartupConnection, TerminalJson,
    ThemePreset, TopicPulse, WordMatch,
};
use crate::theme::{Palette, contrast_foreground, selection_button};
use crate::workspace::{Page, Workspace};
use crate::workspace_view::window_drag_area;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Brokers,
    Dashboard,
    Variables,
    Shortcuts,
    Monitoring,
    Interface,
    Topics,
    Inspector,
    Advanced,
    About,
}

impl SettingsSection {
    fn groups() -> [(&'static str, &'static [Self]); 3] {
        [
            (
                tr("Workspace"),
                &[
                    Self::Interface,
                    Self::Topics,
                    Self::Inspector,
                    Self::Monitoring,
                ],
            ),
            (
                "MQTT",
                &[
                    Self::Brokers,
                    Self::Dashboard,
                    Self::Variables,
                    Self::Shortcuts,
                ],
            ),
            (tr("Application"), &[Self::Advanced, Self::About]),
        ]
    }

    fn title(self) -> &'static str {
        match self {
            Self::Brokers => "Brokers",
            Self::Dashboard => "Dashboard",
            Self::Variables => tr("Variables"),
            Self::Shortcuts => tr("Publishing"),
            Self::Monitoring => "Monitoring",
            Self::Interface => tr("Appearance"),
            Self::Topics => tr("Topic Tree"),
            Self::Inspector => "Inspector",
            Self::Advanced => tr("Advanced"),
            Self::About => tr("About"),
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Brokers => tr("Manage groups, connections, protocols and topic filters."),
            Self::Dashboard => tr("Manage charts for the selected broker."),
            Self::Variables => tr("Reuse values in publish topics and payloads."),
            Self::Shortcuts => tr("Choose publish defaults and manage your saved shortcuts."),
            Self::Monitoring => {
                tr("Configure traffic indicators and how the monitor searches messages.")
            }
            Self::Interface => tr("Set the language, theme, accent and motion across the app."),
            Self::Topics => tr("Choose how topics look and respond to incoming messages."),
            Self::Inspector => tr("Choose defaults for payloads, the terminal and startup panels."),
            Self::Advanced => tr("Inspect the local runtime and storage."),
            Self::About => tr("MQTT Monitor for desktop."),
        }
    }

    fn matches(self, query: &str) -> bool {
        let keywords = match self {
            Self::Brokers => {
                "verbinding groepen abonnement wachtwoord beveiliging group groups connection host port subscription protocol mqtt qos add tls ssl security authentication username password certificate client id history"
            }
            Self::Dashboard => "charts graphs visualizations layout",
            Self::Variables => "variables interpolation placeholders templates",
            Self::Shortcuts => "publish drafts shortcuts default qos",
            Self::Monitoring => {
                "update interval abonnement historie standaard qos subscription retention history zoeken snelheid statusbalk metingen rate sample size search filtering status bar graph"
            }
            Self::Interface => {
                "language languages english nederlands dutch taal talen weergave thema donker licht systeem kleur opstarten verbinding animaties snelheid theme dark light system animation speed accent color colour graphite slate forest sand startup connect last disconnected default protocol"
            }
            Self::Topics => {
                "rijhoogte pulsduur activiteit selectie topicboom density compact comfortable layout payload previews badges counts activity pulse duration selection"
            }
            Self::Inspector => {
                "bericht historie opmaak regels afbreken standaard regelnummers panel startup layout restore detail history terminal logs scrollback publish shortcuts payload bytes text json inline arrays max items per array limit line numbers wrap lines default format original pretty prettify minify minified compact expand collapse"
            }
            Self::Advanced => {
                "opslag geheugen instellingenbestand importeren memory storage history buffer advanced runtime diagnostics flutter migration import"
            }
            Self::About => "version license about update updates beta releases bijwerken versie",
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
            Self::Topics => IconName::Folder,
            Self::Inspector => IconName::PanelRight,
            Self::Advanced => IconName::Settings2,
            Self::About => IconName::Info,
        }
    }
}

pub enum Editor {
    Broker(Box<BrokerEditor>),
    Variable(VariableEditor),
    Chart(ChartEditor),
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let single = Self::single_pane(window);
        let page_id = self.section as usize * 8 + self.broker_editor_section();
        let scroll = window
            .use_keyed_state(("settings-scroll", page_id), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        let compact = window.viewport_size().width.as_f32() < 780.0;
        let query = self
            .settings_search
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        let groups = SettingsSection::groups()
            .into_iter()
            .filter_map(|(label, sections)| {
                let items = sections
                    .iter()
                    .copied()
                    .filter(|section| section.matches(&query))
                    .map(|section| {
                        SidebarMenuItem::new(section.title())
                            .id(("settings-section", section as usize))
                            .icon(section.icon())
                            .active(section == self.section)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.select_settings_section(section, window, cx);
                            }))
                    })
                    .collect::<Vec<_>>();
                (!items.is_empty())
                    .then(|| SidebarGroup::new(label).child(SidebarMenu::new().children(items)))
            });
        let sidebar = Sidebar::new("settings-sidebar")
            .collapsible(false)
            .w(px(if compact { 168.0 } else { 216.0 }))
            .bg(theme.pane)
            .border_color(theme.border)
            .header(
                Input::new(&self.settings_search)
                    .small()
                    .cleanable(true)
                    .prefix(theme.icon(IconName::Search, theme.muted)),
            )
            .children(groups);
        let padding = if compact { 17.0 } else { 24.0 };
        let panel = if self.section.matches(&query) {
            div()
                .flex()
                .flex_col()
                .gap_4()
                .when(self.editor.is_none(), |panel| {
                    panel.child(Self::settings_heading(
                        self.section.title(),
                        self.section.description(),
                        theme,
                    ))
                })
                .child(self.settings_panel(theme, window, cx))
        } else {
            let results = SettingsSection::groups()
                .into_iter()
                .flat_map(|(_, sections)| sections)
                .copied()
                .filter(|section| section.matches(&query))
                .collect::<Vec<_>>();
            div()
                .flex()
                .flex_col()
                .gap_4()
                .child(Self::settings_heading(
                    if results.is_empty() {
                        tr("No matching settings")
                    } else {
                        tr("Search results")
                    },
                    if results.is_empty() {
                        tr("Try a different search term.")
                    } else {
                        tr("Choose a section to see its settings.")
                    },
                    theme,
                ))
                .when(!results.is_empty(), |pane| {
                    pane.child(
                        theme.surface().p_2().flex().flex_col().gap_1().children(
                            results
                                .into_iter()
                                .map(|section| self.settings_link(section, theme, cx)),
                        ),
                    )
                })
        };
        let back = Button::new("settings-back")
            .small()
            .ghost()
            .icon(IconName::ChevronLeft)
            .label(match self.settings_origin() {
                Page::Dashboard => "Dashboard",
                Page::Monitor | Page::Settings => "Monitor",
            })
            .text_color(theme.secondary)
            .tooltip(tr("Leave settings"))
            .on_click(cx.listener(|view, _, window, cx| view.go_back(window, cx)));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(47.0))
                    .px_3()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(back)
                    .child(div().w(px(1.0)).h(px(17.0)).bg(theme.border))
                    .when(!single, |bar| {
                        bar.child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(tr("Settings")),
                        )
                    })
                    .when(single, |bar| {
                        let view = cx.entity().downgrade();
                        let selected = self.section;
                        bar.child(
                            Button::new("settings-sections")
                                .outline()
                                .icon(IconName::ChevronDown)
                                .label(selected.title())
                                .dropdown_menu(move |mut menu, _, _| {
                                    for (label, sections) in SettingsSection::groups() {
                                        menu = menu.label(label);
                                        for &section in sections {
                                            let view = view.clone();
                                            menu = menu.item(
                                                PopupMenuItem::new(section.title())
                                                    .checked(selected == section)
                                                    .on_click(move |_, window, cx| {
                                                        let _ = view.update(cx, |view, cx| {
                                                            view.settings_search.update(
                                                                cx,
                                                                |input, cx| {
                                                                    input.set_value("", window, cx)
                                                                },
                                                            );
                                                            view.select_settings_section(
                                                                section, window, cx,
                                                            );
                                                        });
                                                    }),
                                            );
                                        }
                                    }
                                    menu
                                }),
                        )
                    })
                    .child(window_drag_area("settings-window-drag").flex_1()),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(!single, |row| row.child(sidebar))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .child(
                                div()
                                    .id(("settings-content", page_id))
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .min_w_0()
                                    .overflow_y_scroll()
                                    .track_scroll(&scroll)
                                    .child(
                                        div()
                                            .w_full()
                                            .max_w(px(848.0))
                                            .mx_auto()
                                            .px(px(padding))
                                            .pt(px(padding))
                                            .pb_6()
                                            .child(panel),
                                    )
                                    .vertical_scrollbar(&scroll),
                            )
                            .when(
                                self.editor.is_some() && self.section.matches(&query),
                                |content| content.child(self.editor_footer(theme, padding, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn settings_link(
        &self,
        section: SettingsSection,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> Button {
        let active = section == self.section;
        Button::new(("settings-section", section as usize))
            .ghost()
            .w_full()
            .h(px(34.0))
            .px_2p5()
            .justify_start()
            .cursor_pointer()
            .rounded(px(7.0))
            .border_1()
            .border_color(if active {
                Hsla::from(theme.accent).opacity(0.30)
            } else {
                gpui_kit::transparent_black()
            })
            .bg(if active {
                theme.selected
            } else {
                theme.background
            })
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(if active {
                        theme.selected.into()
                    } else {
                        gpui_kit::transparent_black()
                    })
                    .hover(if active {
                        theme.selected.into()
                    } else {
                        theme.control.into()
                    })
                    .active(theme.selected.into())
                    .foreground(theme.primary.into()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        theme
                            .icon(
                                section.icon(),
                                if active { theme.accent } else { theme.muted },
                            )
                            .size(px(15.0)),
                    )
                    .child(
                        div()
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if active {
                                theme.primary
                            } else {
                                theme.secondary
                            })
                            .child(section.title()),
                    ),
            )
            .on_click(cx.listener(move |view, _, window, cx| {
                view.select_settings_section(section, window, cx);
            }))
    }

    fn settings_heading(
        title: &'static str,
        description: &'static str,
        theme: Palette,
    ) -> gpui_kit::Div {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .pb_4()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .text_size(px(24.0))
                    .line_height(px(30.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.primary)
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .line_height(px(19.0))
                    .text_color(theme.secondary)
                    .child(description),
            )
    }

    fn settings_panel(
        &self,
        theme: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.editor.is_some() {
            return self.editor_view(theme, cx);
        }
        match self.section {
            SettingsSection::Brokers => self.brokers_view(theme, cx),
            SettingsSection::Dashboard => self.chart_settings(theme, cx),
            SettingsSection::Variables => self.variables_view(theme, cx),
            SettingsSection::Shortcuts => self.publishing_view(theme, cx),
            SettingsSection::Monitoring => self.monitoring_view(theme, cx),
            SettingsSection::Interface => self.interface_view(theme, window, cx),
            SettingsSection::Topics => self.topic_settings(theme, cx),
            SettingsSection::Inspector => self.inspector_settings(theme, window, cx),
            SettingsSection::Advanced => self.advanced_view(theme, cx),
            SettingsSection::About => self.about_view(theme, cx),
        }
    }

    fn brokers_view(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let grouped = self
            .preferences
            .brokers
            .iter()
            .any(|broker| broker.group.is_some());
        let brokers = self
            .preferences
            .broker_groups()
            .into_iter()
            .enumerate()
            .flat_map(|(group_index, (group, indices))| {
                let mut elements = Vec::new();
                if grouped {
                    elements.push(
                        div()
                            .px_3()
                            .py_2()
                            .when(group_index > 0, |header| {
                                header.border_t_1().border_color(theme.border)
                            })
                            .bg(theme.input)
                            .text_size(px(10.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.secondary)
                            .child(group.unwrap_or_else(|| tr("Ungrouped").into()))
                            .into_any_element(),
                    );
                }
                for (position, index) in indices.into_iter().enumerate() {
                    let broker = &self.preferences.brokers[index];
                    let active = index == self.preferences.active;
                    let connected = self
                        .broker_monitor(index)
                        .is_some_and(crate::monitor::Monitor::active);
                    let connection = self
                        .broker_monitor(index)
                        .map_or(tr("Disconnected"), |monitor| {
                            state_name(monitor.connection())
                        });
                    let status_color = if connected {
                        theme.success
                    } else {
                        theme.muted
                    };
                    let subscriptions = broker.subscriptions().len();
                    let row = div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .pr_3()
                        .when(position > 0, |row| {
                            row.border_t_1().border_color(theme.border)
                        })
                        .child(
                            theme
                                .edit_target(
                                    ("broker-profile", index),
                                    crate::i18n::localized!("Edit {}", "{} bewerken", broker.name),
                                )
                                .debug_selector(|| format!("mqtt-broker-profile-{index}"))
                                .flex_1()
                                .min_w_0()
                                .justify_start()
                                .gap_2()
                                .px_3()
                                .py_3()
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.edit_broker(Some(index), None, window, cx)
                                }))
                                .child(
                                    div()
                                        .size(px(31.0))
                                        .rounded(px(7.0))
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .bg(Hsla::from(theme.accent).opacity(0.14))
                                        .child(
                                            theme
                                                .icon(IconName::Inbox, theme.accent)
                                                .size(px(16.0)),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .truncate()
                                                .child(broker.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .text_size(px(11.0))
                                                .text_color(theme.secondary)
                                                .child(
                                                    div()
                                                        .size(px(6.0))
                                                        .flex_shrink_0()
                                                        .rounded_full()
                                                        .bg(status_color),
                                                )
                                                .child(div().flex_shrink_0().child(connection))
                                                .child(div().min_w_0().truncate().child(format!(
                                                    "· {} · {} · {subscriptions} {}",
                                                    broker.endpoint(),
                                                    if broker.mqtt5 {
                                                        "MQTT 5"
                                                    } else {
                                                        "MQTT 3.1.1"
                                                    },
                                                    if subscriptions == 1 {
                                                        "filter"
                                                    } else {
                                                        "filters"
                                                    },
                                                ))),
                                        ),
                                )
                                .when(active, |target| {
                                    target.child(theme.badge(tr("Viewing"), theme.accent))
                                }),
                        )
                        .when(!active, |row| {
                            row.child(
                                Button::new(("use-broker", index))
                                    .small()
                                    .ghost()
                                    .icon(IconName::ArrowRight)
                                    .tooltip(tr("View this broker's topics"))
                                    .text_color(theme.accent)
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.choose_broker(index, cx)
                                    })),
                            )
                        })
                        .child(
                            div()
                                .h(px(24.0))
                                .w(px(1.0))
                                .flex_shrink_0()
                                .bg(theme.border),
                        )
                        .child(
                            Button::new(("broker-connection", index))
                                .small()
                                .ghost()
                                .icon(if connected {
                                    MonitorIcon::Disconnect
                                } else {
                                    MonitorIcon::Connect
                                })
                                .tooltip(if connected {
                                    tr("Disconnect broker")
                                } else {
                                    tr("Connect broker")
                                })
                                .text_color(if connected {
                                    theme.secondary
                                } else {
                                    theme.success
                                })
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    if connected {
                                        view.disconnect_broker(index, cx);
                                    } else {
                                        view.connect_broker(index, cx);
                                    }
                                })),
                        )
                        .child(
                            Button::new(("duplicate-broker", index))
                                .small()
                                .ghost()
                                .icon(IconName::Copy)
                                .tooltip(tr("Duplicate broker"))
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.edit_broker(None, Some(index), window, cx)
                                })),
                        )
                        .child(
                            theme
                                .delete_button(("delete-broker", index), tr("Delete broker"))
                                .when(self.preferences.brokers.len() == 1, |button| {
                                    button.text_color(theme.muted)
                                })
                                .disabled(self.preferences.brokers.len() == 1)
                                .on_click(cx.listener(move |_, _, window, cx| {
                                    let workspace = cx.entity().downgrade();
                                    window.open_alert_dialog(cx, move |dialog, _, _| {
                                        let workspace = workspace.clone();
                                        dialog
                                            .confirm()
                                            .title(tr("Delete this broker profile?"))
                                            .ok_text(tr("Delete"))
                                            .ok_variant(ButtonVariant::Danger)
                                            .on_ok(move |_, _, cx| {
                                                let _ = workspace.update(cx, |view, cx| {
                                                    if let Err(error) =
                                                        view.remove_broker(index, cx)
                                                    {
                                                        view.report(error.to_string(), true, cx);
                                                    }
                                                });
                                                true
                                            })
                                    });
                                })),
                        );
                    elements.push(row.into_any_element());
                }
                elements
            });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_title(theme, tr("Saved profiles")))
                    .child(
                        Button::new("add-broker")
                            .primary()
                            .small()
                            .icon(IconName::Plus)
                            .label(tr("Add broker"))
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.edit_broker(None, None, window, cx)
                            })),
                    ),
            )
            .child(theme.surface().children(brokers))
            .into_any_element()
    }

    fn interface_view(
        &self,
        theme: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let compact = window.viewport_size().width.as_f32() < 780.0;
        let theme_choices = [
            (ThemePreset::Graphite, tr("Graphite")),
            (ThemePreset::Slate, tr("Slate")),
            (ThemePreset::Forest, tr("Forest")),
            (ThemePreset::Sand, tr("Sand")),
        ];
        let modes = [
            (Appearance::System, tr("System"), IconName::Frame),
            (Appearance::Light, tr("Light"), IconName::Sun),
            (Appearance::Dark, tr("Dark"), IconName::Moon),
        ];
        let colors = [
            (tr("Blue"), 0x3B82F6),
            (tr("Sky"), 0x0EA5E9),
            (tr("Cyan"), 0x06B6D4),
            (tr("Teal"), 0x14B8A6),
            (tr("Emerald"), 0x10B981),
            (tr("Green"), 0x22C55E),
            ("Amber", 0xF59E0B),
            (tr("Orange"), 0xF97316),
            (tr("Red"), 0xEF4444),
            (tr("Pink"), 0xEC4899),
            ("Violet", 0x8B5CF6),
            ("Indigo", 0x6366F1),
        ];
        let dark = Palette::dark(self.preferences.appearance, window.appearance());
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_title(theme, tr("Language")))
            .child(theme.surface().child(setting_row(
                theme, tr("Display language"), tr("Changes apply immediately."),
                choice_group([
                    (crate::i18n::Language::System, tr("System")),
                    (crate::i18n::Language::English, "English"),
                    (crate::i18n::Language::Dutch, "Nederlands"),
                ].map(|(language, label)| {
                    appearance_choice(("language",language as usize), label, self.preferences.language == language, theme, cx)
                    .debug_selector(move ||format!("mqtt-language-{language:?}"))
                    .on_click(cx.listener(move |view,_,window,cx| view.change_language(language,window,cx)))
                }))
            ).when(compact, |row| row.flex_col().items_start())))
            .child(section_title(theme, tr("Color theme")))
            .children(
                theme_choices
                    .chunks(if compact { 2 } else { 4 })
                    .map(|row| {
                        div()
                            .flex()
                            .gap_2()
                            .children(row.iter().copied().map(|(preset, name)| {
                                let preview =
                                    Palette::new(dark, self.preferences.accent_color, preset);
                                let active = self.preferences.theme_preset == preset;
                                Button::new(("theme-preset", preset as usize))
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(104.0))
                                    .px_2p5()
                                    .flex_col()
                                    .map(|mut button| {
                                        button.style().align_items =
                                            Some(gpui_kit::AlignItems::Stretch);
                                        button
                                    })
                                    .cursor_pointer()
                                    .rounded(px(9.0))
                                    .border_1()
                                    .border_color(if active { theme.accent } else { theme.border })
                                    .bg(theme.surface)
                                    .custom(
                                        ButtonCustomVariant::new(cx)
                                            .color(theme.surface.into())
                                            .hover(theme.control.into())
                                            .active(theme.selected.into())
                                            .foreground(theme.primary.into()),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap_2()
                                            .child(theme_thumbnail(preview))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap_1()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.primary)
                                                    .child(name)
                                                    .when(active, |row| {
                                                        row.child(
                                                            theme
                                                                .icon(
                                                                    IconName::CircleCheck,
                                                                    theme.accent,
                                                                )
                                                                .size(px(15.0)),
                                                        )
                                                    }),
                                            ),
                                    )
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.preferences.theme_preset = preset;
                                        view.update_theme(window, cx);
                                        view.save(cx);
                                    }))
                            }))
                    }),
            )
            .child(
                theme
                    .surface()
                    .child(setting_row(
                        theme,
                        tr("Theme mode"),
                        tr("Follow your system or choose light or dark."),
                        choice_group(modes.map(|(mode, label, icon)| {
                            appearance_choice(
                                ("appearance-choice", mode as usize),
                                label,
                                self.preferences.appearance == mode,
                                theme,
                                cx,
                            )
                            .icon(icon)
                            .on_click(cx.listener(
                                move |view, _, window, cx| {
                                    view.preferences.appearance = mode;
                                    view.update_theme(window, cx);
                                    view.save(cx);
                                },
                            ))
                        })),
                    ))
                    .child(setting_row(
                        theme,
                        tr("Accent color"),
                        tr("Applied to controls, selections and pulses."),
                        div()
                            .flex()
                            .flex_wrap()
                            .w(px(if compact { 175.0 } else { 348.0 }))
                            .justify_end()
                            .gap(px(5.0))
                            .children(colors.into_iter().map(|(name, value)| {
                                let color = rgb(value);
                                let active = self.preferences.accent_color == value;
                                Button::new(("accent-choice", value as usize))
                                    .small()
                                    .size(px(24.0))
                                    .flex_shrink_0()
                                    .rounded(px(6.0))
                                    .tooltip(name)
                                    .border_1()
                                    .border_color(if active {
                                        Hsla::from(theme.primary)
                                    } else {
                                        gpui_kit::transparent_black()
                                    })
                                    .bg(color)
                                    .custom(
                                        ButtonCustomVariant::new(cx)
                                            .color(color.into())
                                            .hover(Hsla::from(color).opacity(0.75))
                                            .active(color.into())
                                            .foreground(contrast_foreground(color).into()),
                                    )
                                    .when(active, |button| button.icon(IconName::Check))
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.preferences.accent_color = value;
                                        view.update_theme(window, cx);
                                        view.save(cx);
                                    }))
                            })),
                    )),
            )
            .child(section_title(theme, tr("Connection at startup")))
            .child(
                theme
                    .surface()
                    .child(
                        div()
                            .p_4()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(div().text_size(px(12.0)).text_color(theme.secondary).child(
                                tr("Choose which broker connections to open when the app starts."),
                            ))
                            .children(
                                StartupConnection::ALL
                                    .chunks(if compact { 1 } else { 3 })
                                    .map(|modes| {
                                        div().flex().gap_2().children(modes.iter().copied().map(
                                            |mode| {
                                                let active =
                                                    self.preferences.startup_connection == mode;
                                                let (icon, description) = match mode {
                                                    StartupConnection::Connect => {
                                                        (MonitorIcon::Connect, tr("Selected broker"))
                                                    }
                                                    StartupConnection::Last => (
                                                        MonitorIcon::History,
                                                        tr("Previous connections"),
                                                    ),
                                                    StartupConnection::Disconnected => {
                                                        (MonitorIcon::Disconnect, tr("Start offline"))
                                                    }
                                                };
                                                Button::new(("startup-connection", mode as usize))
                                                .flex_1()
                                                .min_w_0()
                                                .h(px(if compact { 62.0 } else { 78.0 }))
                                                .px_3()
                                                .rounded(px(9.0))
                                                .flex_col()
                                                .map(|mut button| {
                                                    button.style().align_items =
                                                        Some(gpui_kit::AlignItems::Stretch);
                                                    button
                                                })
                                                .border_1()
                                                .border_color(if active {
                                                    theme.accent
                                                } else {
                                                    theme.border
                                                })
                                                .bg(if active {
                                                    theme.selected
                                                } else {
                                                    theme.input
                                                })
                                                .custom(
                                                    ButtonCustomVariant::new(cx)
                                                        .color(if active {
                                                            theme.selected.into()
                                                        } else {
                                                            theme.input.into()
                                                        })
                                                        .hover(theme.control.into())
                                                        .active(theme.selected.into())
                                                        .foreground(theme.primary.into()),
                                                )
                                                .child(
                                                    div()
                                                        .w_full()
                                                        .min_w_0()
                                                        .flex()
                                                        .flex_col()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .gap_2()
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
                                                                        .size(px(17.0)),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .font_weight(
                                                                            FontWeight::SEMIBOLD,
                                                                        )
                                                                        .child(mode.label()),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(11.0))
                                                                .text_color(theme.secondary)
                                                                .child(description),
                                                        ),
                                                )
                                                .on_click(cx.listener(move |view, _, _, cx| {
                                                    view.preferences.startup_connection = mode;
                                                    view.save(cx);
                                                }))
                                            },
                                        ))
                                    }),
                            ),
                    )
                    .child(setting_row(
                        theme,
                        tr("Default broker protocol"),
                        tr("Used when you add a new broker profile."),
                        choice_group([(true, "MQTT 5.0"), (false, "MQTT 3.1.1")].map(
                            |(mqtt5, label)| {
                                appearance_choice(
                                    ("default-protocol", usize::from(mqtt5)),
                                    label,
                                    self.preferences.default_mqtt5 == mqtt5,
                                    theme,
                                    cx,
                                )
                                .on_click(cx.listener(
                                    move |view, _, _, cx| {
                                        view.preferences.default_mqtt5 = mqtt5;
                                        view.save(cx);
                                    },
                                ))
                            },
                        )),
                    )),
            )
            .child(section_title(theme, tr("Motion")))
            .child(
                theme
                    .surface()
                    .child(Self::toggle(
                        theme,
                        "motion",
                        tr("Interface animations"),
                        tr("Animate topic disclosure and inspector transitions."),
                        self.preferences.animations,
                        |prefs, checked| prefs.animations = checked,
                        cx,
                    ))
                    .when(self.preferences.animations, |card| {
                        card.child(setting_row(
                            theme,
                            tr("Animation speed"),
                            tr("Adjust the speed of inspector transitions."),
                            div()
                                .w(px(150.0))
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(Slider::new(&self.animation_speed).w(px(103.0)))
                                .child(format!("{}%", self.preferences.animation_speed)),
                        ))
                    }),
            )
            .into_any_element()
    }

    fn topic_settings(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_title(theme, tr("Rows")))
            .child(
                theme
                    .surface()
                    .child(setting_row(
                        theme,
                        tr("Display density"),
                        tr("Choose how much space each topic row uses."),
                        choice_group([(false, tr("Comfortable")), (true, "Compact")].map(
                            |(compact, label)| {
                                appearance_choice(
                                    ("density", usize::from(compact)),
                                    label,
                                    self.preferences.compact_rows == compact,
                                    theme,
                                    cx,
                                )
                                .on_click(cx.listener(
                                    move |view, _, _, cx| {
                                        view.preferences.compact_rows = compact;
                                        view.reset_topic_scroll();
                                        view.save(cx);
                                    },
                                ))
                            },
                        )),
                    ))
                    .child(Self::toggle(
                        theme,
                        "previews",
                        tr("Payload previews"),
                        tr("Show the latest value next to each topic."),
                        self.preferences.show_previews,
                        |prefs, checked| prefs.show_previews = checked,
                        cx,
                    ))
                    .child(Self::toggle(
                        theme,
                        "counts",
                        tr("Topic and message counts"),
                        tr("Show count badges on the tree."),
                        self.preferences.show_counts,
                        |prefs, checked| prefs.show_counts = checked,
                        cx,
                    ))
                    .child(Self::toggle(
                        theme,
                        "highlight-selection",
                        tr("Selection background"),
                        tr("Tint the whole row of the selected topic."),
                        self.preferences.highlight_selection,
                        |prefs, checked| prefs.highlight_selection = checked,
                        cx,
                    )),
            )
            .child(section_title(theme, tr("Live activity")))
            .child(
                theme
                    .surface()
                    .child(Self::toggle(
                        theme,
                        "topic-activity",
                        tr("Highlight topic activity"),
                        tr("Pulse topics and their parent branches as messages arrive."),
                        self.preferences.topic_activity,
                        |prefs, checked| prefs.topic_activity = checked,
                        cx,
                    ))
                    .when(self.preferences.topic_activity, |card| {
                        card.child(setting_row(
                            theme,
                            tr("Pulse duration"),
                            tr("How long the activity highlight takes to fade."),
                            choice_group(
                                [
                                    (TopicPulse::Brief, tr("0.25 s")),
                                    (TopicPulse::Standard, tr("0.5 s")),
                                    (TopicPulse::Extended, "1 s"),
                                ]
                                .map(|(pulse, label)| {
                                    appearance_choice(
                                        ("topic-pulse", pulse as usize),
                                        label,
                                        self.preferences.topic_pulse == pulse,
                                        theme,
                                        cx,
                                    )
                                    .on_click(cx.listener(
                                        move |view, _, _, cx| {
                                            view.preferences.topic_pulse = pulse;
                                            view.save(cx);
                                        },
                                    ))
                                }),
                            ),
                        ))
                    }),
            )
            .into_any_element()
    }

    fn inspector_settings(
        &self,
        theme: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let remember = self.preferences.last_panels.is_some();
        let narrow = window.fully_visible_bounds().size.width < px(500.);
        let formats = choice_group(
            [
                (TerminalJson::Original, tr("Original")),
                (TerminalJson::Pretty, tr("Pretty")),
                (TerminalJson::Minified, tr("Minified")),
            ]
            .map(|(format, label)| {
                appearance_choice(
                    ("default-terminal-json", format as usize),
                    label,
                    self.preferences.terminal_json == format,
                    theme,
                    cx,
                )
                .debug_selector(|| format!("mqtt-default-terminal-json-{format:?}"))
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.preferences.terminal_json = format;
                    if let Some(terminal) = &mut view.terminal {
                        terminal.set_json(format);
                    }
                    view.save(cx);
                }))
            }),
        );
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_title(theme, tr("Payload reader")))
            .child(
                theme
                    .surface()
                    .child(setting_row(
                        theme,
                        tr("Default payload view"),
                        tr("Choose the format the inspector starts in."),
                        choice_group([(false, tr("Text")), (true, "Bytes")].map(|(bytes, label)| {
                            appearance_choice(
                                ("default-payload", usize::from(bytes)),
                                label,
                                self.preferences.default_payload_bytes == bytes,
                                theme,
                                cx,
                            )
                            .on_click(cx.listener(
                                move |view, _, _, cx| {
                                    view.preferences.default_payload_bytes = bytes;
                                    view.payload_bytes = bytes;
                                    view.save(cx);
                                },
                            ))
                        })),
                    ))
                    .child(setting_row(
                        theme,
                        tr("Prettify JSON"),
                        tr("Indent JSON in Message and History. Turn off for compact JSON."),
                        div().debug_selector(|| "mqtt-default-pretty-json".into()).child(
                            Switch::new("default-pretty-json")
                                .checked(!self.preferences.json_minified)
                                .on_click(cx.listener(|view, checked: &bool, _, cx| {
                                    view.preferences.json_minified = !*checked;
                                    view.json_minified = !*checked;
                                    view.save(cx);
                                })),
                        ),
                    ))
                    .child(Self::toggle(
                        theme,
                        "line-numbers",
                        tr("JSON line numbers"),
                        tr("Show line numbers next to formatted JSON."),
                        self.preferences.json_line_numbers,
                        |prefs, checked| prefs.json_line_numbers = checked,
                        cx,
                    ))
                    .child(self.inline_arrays.render("inline-array", tr("Max items per inline array"), theme))
                    .child(
                        div().px_4().pb_3().text_size(px(12.)).text_color(theme.muted)
                            .child(tr("Pretty JSON keeps short arrays of simple values on one line in Message, History and Terminal. Longer arrays use one line per item."))
                    ),
            )
            .child(section_title(theme, "Terminal"))
            .child(
                theme.surface()
                    .child(setting_row(
                        theme,
                        tr("Wrap lines"),
                        tr("Turn off to scroll sideways through long lines."),
                        div().debug_selector(|| "mqtt-default-wrap".into()).child(
                            Switch::new("default-terminal-wrap")
                                .checked(self.preferences.terminal_wrap)
                                .on_click(cx.listener(|view, checked: &bool, _, cx| {
                                    view.preferences.terminal_wrap = *checked;
                                    if let Some(terminal) = &mut view.terminal {
                                        terminal.set_wrap(*checked);
                                    }
                                    view.save(cx);
                                })),
                        ),
                    ))
                    .child(setting_row(
                        theme,
                        tr("Default JSON format"),
                        tr("Apply when opening a terminal."),
                        formats,
                    ).when(narrow, |row| row.flex_col().items_start())),
            )
            .child(section_title(theme, tr("History")))
            .child(
                theme.surface()
                    .child(setting_row(
                        theme,
                        tr("Open topic history"),
                        if self.preferences.open_topic_history == 0 {
                            tr("Use each subscription’s history settings.")
                        } else {
                            tr("Extend history while a topic is selected, even when subscription history is off. The higher limit applies.")
                        },
                        Switch::new("open-topic-history")
                            .checked(self.preferences.open_topic_history != 0)
                            .on_click(cx.listener(|view, checked: &bool, _, cx| {
                                let limit = if *checked { view.open_history.value(cx) } else { 0 };
                                view.set_open_history(limit, cx);
                            })),
                    ))
                    .when(self.preferences.open_topic_history != 0, |card| {
                        card.child(self.open_history.render("history", tr("Messages for the selected topic"), theme))
                    }),
            )
            .child(section_title(theme, tr("Panels at startup")))
            .child(
                theme
                    .surface()
                    .child(setting_row(
                        theme,
                        tr("Restore last open panels"),
                        tr("Reopen the panels you were using when you quit."),
                        Switch::new("remember-panels")
                            .checked(remember)
                            .on_click(cx.listener(|view, checked: &bool, _, cx| {
                                view.preferences.last_panels = checked.then(|| {
                                    let mut panels = [false; 4];
                                    for panel in Panel::ALL {
                                        panels[panel.preference_index()] =
                                            view.panels.is_open(panel);
                                    }
                                    panels
                                });
                                view.save(cx);
                            })),
                    ))
                    .when(!remember, |card| {
                        card.children(Panel::ALL.into_iter().map(|panel| {
                            Self::toggle(
                                theme,
                                ("default-panel", panel.index()),
                                panel.name(),
                                tr("Start with this panel expanded."),
                                self.preferences.default_panels[panel.preference_index()],
                                move |prefs, checked| {
                                    prefs.default_panels[panel.preference_index()] = checked;
                                },
                                cx,
                            )
                        }))
                    }),
            )
            .into_any_element()
    }

    fn monitoring_view(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_title(theme, tr("Status bar")))
            .child(
                theme
                    .surface()
                    .child(Self::toggle(
                        theme,
                        "status",
                        tr("Status bar"),
                        tr("Show the connection, message count and rate."),
                        self.preferences.show_status,
                        |prefs, checked| prefs.show_status = checked,
                        cx,
                    ))
                    .when(self.preferences.show_status, |card| {
                        card.child(Self::toggle(
                            theme,
                            "rate-graph",
                            tr("Traffic graph"),
                            tr("Plot the recent message rate in the status bar."),
                            self.preferences.show_rate_graph,
                            |prefs, checked| prefs.show_rate_graph = checked,
                            cx,
                        ))
                    }),
            )
            .child(section_title(theme, tr("Rate sampling")))
            .child(
                theme
                    .surface()
                    .px_4()
                    .py_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(tr("Status bar refresh interval"))
                            .child(theme.badge(
                                format!("{} ms", self.preferences.rate_interval_ms),
                                theme.accent,
                            )),
                    )
                    .child(
                        Slider::new(&self.rate_interval)
                            .accessibility_label(tr("Status bar refresh interval"))
                            .w_full(),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .text_color(theme.muted)
                            .text_size(px(11.))
                            .child("500 ms")
                            .child("5 s"),
                    ),
            )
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
                                            .child(tr("Rate sample size")),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(theme.secondary)
                                            .child(tr("Messages used to calculate the rate")),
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
            .child(section_title(theme, tr("New subscriptions")))
            .child(
                theme
                    .surface()
                    .child(setting_row(
                        theme,
                        tr("Subscription QoS"),
                        tr("Only applies to new topic filters."),
                        choice_group([0u8, 1, 2].map(|qos| {
                            selection_button(
                                ("subscription-default-qos", qos as usize),
                                qos.to_string(),
                                self.preferences.subscribe_qos == qos,
                            )
                            .on_click(cx.listener(
                                move |view, _, _, cx| {
                                    view.preferences.subscribe_qos = qos;
                                    view.save(cx);
                                },
                            ))
                        })),
                    ))
                    .child(Self::toggle(
                        theme,
                        "subscription-default-history",
                        tr("Keep history"),
                        tr("Remember earlier messages for new subscriptions."),
                        self.preferences.subscription_history,
                        |prefs, checked| prefs.subscription_history = checked,
                        cx,
                    ))
                    .when(self.preferences.subscription_history, |card| {
                        card.child(self.subscription_retention.render(
                            "subscription-retention",
                            tr("Messages per topic"),
                            theme,
                        ))
                    }),
            )
            .child(section_title(theme, tr("Search defaults")))
            .child(
                theme
                    .surface()
                    .child(
                        setting_row(
                            theme,
                            tr("Scope"),
                            tr("Where a search looks for matches."),
                            choice_group(Scope::ALL.map(|scope| {
                                selection_button(
                                    ("default-scope", scope as usize),
                                    scope.name(),
                                    self.preferences.default_scope == scope,
                                )
                                .on_click(cx.listener(
                                    move |view, _, _, cx| {
                                        view.preferences.default_scope = scope;
                                        view.monitor.scope = scope;
                                        view.reset_topic_search();
                                        view.save(cx);
                                    },
                                ))
                            })),
                        )
                        .flex_col()
                        .items_start(),
                    )
                    .child(setting_row(
                        theme,
                        tr("Match"),
                        tr("How multiple search words are combined."),
                        choice_group([WordMatch::All, WordMatch::Any].map(|words| {
                            selection_button(
                                ("default-match", words as usize),
                                words.name(),
                                self.preferences.default_match == words,
                            )
                            .on_click(cx.listener(
                                move |view, _, _, cx| {
                                    view.preferences.default_match = words;
                                    view.monitor.words = words;
                                    view.reset_topic_search();
                                    view.save(cx);
                                },
                            ))
                        })),
                    )),
            )
            .into_any_element()
    }

    fn publishing_view(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_title(theme, tr("Defaults")))
            .child(theme.surface().child(setting_row(
                theme,
                tr("Default publish QoS"),
                tr("Set the initial quality of service for new drafts."),
                choice_group([0_u8, 1, 2].map(|qos| {
                    selection_button(
                        ("default-qos", usize::from(qos)),
                        qos.to_string(),
                        self.preferences.default_publish_qos == qos,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.preferences.default_publish_qos = qos;
                        view.publish_qos = qos;
                        view.save(cx);
                    }))
                })),
            )))
            .child(section_title(theme, tr("Shortcuts")))
            .child(self.shortcuts_view(theme, cx))
            .into_any_element()
    }

    fn advanced_view(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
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
            .child(section_title(theme, tr("Running session")))
            .child(
                theme
                    .surface()
                    .child(setting_row(
                        theme,
                        tr("Latest payloads"),
                        tr("Current usage of the 64 MiB payload buffer."),
                        format!("{:.1} MiB", buffered as f64 / (1024.0 * 1024.0)),
                    ))
                    .child(setting_row(
                        theme,
                        tr("History buffer"),
                        tr("Up to 100,000 previous messages share an 8 MiB payload budget."),
                        "8 MiB",
                    ))
                    .child(setting_row(
                        theme,
                        tr("Untracked messages"),
                        tr("Messages above the topic index limit."),
                        untracked.to_string(),
                    )),
            )
            .child(section_title(theme, tr("Storage")))
            .child(
                theme.surface().child(match &self.store {
                    Some(store) => {
                        let path = store.path().to_path_buf();
                        setting_row(
                            theme,
                            tr("Settings file"),
                            path.display().to_string(),
                            div()
                                .flex()
                                .gap_1()
                                .child(
                                    Button::new("copy-settings-path")
                                        .small()
                                        .outline()
                                        .label(tr("Copy path"))
                                        .on_click(cx.listener(|view, _, _, cx| {
                                            if let Some(store) = &view.store {
                                                cx.write_to_clipboard(
                                                    gpui_kit::ClipboardItem::new_string(
                                                        store.path().display().to_string(),
                                                    ),
                                                );
                                            }
                                        })),
                                )
                                .when(!cfg!(target_os = "ios") && path.is_file(), |actions| {
                                    actions.child(
                                        Button::new("reveal-settings")
                                            .small()
                                            .outline()
                                            .icon(IconName::FolderOpen)
                                            .tooltip(tr("Show settings file"))
                                            .on_click(move |_, _, cx| cx.reveal_path(&path)),
                                    )
                                }),
                        )
                    }
                    None => div()
                        .p_4()
                        .text_color(theme.secondary)
                        .child(tr("Settings are available for this session.")),
                }),
            )
            .when(cfg!(any(target_os = "macos", windows)), |pane| {
                pane.child(section_title(theme, tr("Flutter migration")))
                    .child(
                        theme.surface().p_4().flex().flex_col().gap_3()
                            .child(
                                div().text_color(theme.secondary).child(
                                    tr("Import broker profiles, charts, global shortcuts and variables from the Flutter app. Existing Rust settings and connections stay in place."),
                                ),
                            )
                            .child(
                                Button::new("import-flutter-settings")
                                    .outline()
                                    .icon(IconName::FolderOpen)
                                    .label(tr("Import from Flutter"))
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        if let Err(error) = view.import_flutter_settings(cx) {
                                            view.report(crate::i18n::localized!("Flutter import failed. {error:#}", "Flutter-import mislukt. {error:#}"), true, cx);
                                        }
                                    })),
                            ),
                    )
            })
            .into_any_element()
    }

    fn import_flutter_settings(&mut self, cx: &mut Context<Self>) -> Result<()> {
        let Some(imported) = crate::flutter_migration::load_from_flutter()? else {
            self.report(
                tr("No Flutter settings were found on this computer.").into(),
                false,
                cx,
            );
            return Ok(());
        };
        let mut merged = self.preferences.clone();
        let mut added = 0;
        for mut broker in imported.brokers {
            let imported_alias = format!("{} (flutter", broker.name.to_lowercase());
            if merged.brokers.iter().any(|existing| {
                (existing.name.eq_ignore_ascii_case(&broker.name)
                    || existing.name.to_lowercase().starts_with(&imported_alias))
                    && existing.host.eq_ignore_ascii_case(&broker.host)
                    && existing.port == broker.port
            }) {
                continue;
            }
            let original_name = broker.name.clone();
            if merged
                .brokers
                .iter()
                .any(|existing| existing.name.eq_ignore_ascii_case(&broker.name))
            {
                broker.name = format!("{} (Flutter)", broker.name);
                let mut suffix = 2;
                while merged
                    .brokers
                    .iter()
                    .any(|existing| existing.name.eq_ignore_ascii_case(&broker.name))
                {
                    broker.name = format!("{original_name} (Flutter {suffix})");
                    suffix += 1;
                }
            }
            if let Some(charts) = imported.charts.get(&original_name) {
                merged.charts.insert(broker.name.clone(), charts.clone());
            }
            merged.brokers.push(broker);
            added += 1;
        }
        let mut shortcuts = 0;
        for shortcut in imported.shortcuts {
            if !merged.shortcuts.contains(&shortcut) {
                merged.shortcuts.push(shortcut);
                shortcuts += 1;
            }
        }
        let mut variables = 0;
        for (name, value) in imported.variables {
            if let std::collections::btree_map::Entry::Vacant(entry) = merged.variables.entry(name)
            {
                entry.insert(value);
                variables += 1;
            }
        }
        if added + shortcuts + variables > 0 {
            if let Some(store) = &self.store {
                store.write(&merged)?;
            } else {
                anyhow::bail!(tr("Settings storage is unavailable."));
            }
            self.preferences = merged;
            for _ in 0..added {
                self.inactive_monitors
                    .push(Some(crate::monitor::Monitor::new(
                        self.preferences.default_scope,
                        self.preferences.default_match,
                    )));
            }
        }
        self.report(
            crate::i18n::localized!("Flutter import complete: {added} brokers, {shortcuts} shortcuts, {variables} variables added.", "Flutter-import voltooid. {added} brokers, {shortcuts} snelkoppelingen en {variables} variabelen toegevoegd."),
            false,
            cx,
        );
        Ok(())
    }

    fn about_view(&self, theme: Palette, _cx: &mut Context<Self>) -> AnyElement {
        #[cfg(any(target_os = "macos", windows))]
        let version = crate::updates::VERSION;
        #[cfg(not(any(target_os = "macos", windows)))]
        let version = env!("CARGO_PKG_VERSION");
        let card = theme
            .surface()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(gpui_kit::FontWeight::BOLD)
                    .text_size(px(18.0))
                    .child("MQTT Monitor"),
            )
            .child(crate::i18n::localized!(
                "Version {} · GPUI desktop",
                "Versie {} · GPUI desktop",
                version
            ))
            .child(
                div()
                    .text_color(theme.secondary)
                    .child(tr("MQTT 5 and MQTT 3.1.1")),
            )
            .child(
                div()
                    .text_color(theme.secondary)
                    .child(tr("GNU Affero General Public License, version 3")),
            );
        #[cfg(any(target_os = "macos", windows))]
        return div()
            .flex()
            .flex_col()
            .gap_3()
            .child(card)
            .child(self.update_settings(theme, _cx))
            .into_any_element();
        #[cfg(not(any(target_os = "macos", windows)))]
        card.into_any_element()
    }

    #[cfg(any(target_os = "macos", windows))]
    fn update_settings(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        use crate::updates::{State, enabled};
        let panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(section_title(theme, tr("Software updates")));
        if !enabled() {
            return panel.child(theme.surface().px_4().py_3().text_color(theme.secondary).child(tr("Updates are available in signed releases. This development build stays local."))).into_any_element();
        }
        let busy = matches!(self.update_state, State::Checking | State::Downloading);
        let (status, detail, label) = match &self.update_state {
            State::Idle => (
                tr("GitHub Releases"),
                tr("Check for a newer version.").to_owned(),
                tr("Check now"),
            ),
            State::Checking => (tr("Checking…"), String::new(), tr("Check now")),
            State::Current => (
                tr("Up to date"),
                tr("You are using the latest version.").to_owned(),
                tr("Check now"),
            ),
            State::Available(v) => (
                tr("Update available"),
                format!("MQTT Monitor {v}"),
                tr("Download"),
            ),
            State::Downloading => (
                tr("Downloading and verifying…"),
                String::new(),
                tr("Download"),
            ),
            State::Ready(v, _) => (
                tr("Ready to install"),
                format!("MQTT Monitor {v}"),
                tr("Install and restart"),
            ),
            State::Failed(reason) => (tr("Update failed"), reason.clone(), tr("Try again")),
        };
        let mut card = theme.surface().child(setting_row(
            theme,
            status,
            detail,
            Button::new("check-updates")
                .small()
                .primary()
                .rounded(px(7.))
                .label(label)
                .disabled(busy)
                .on_click(cx.listener(|view, _, _, cx| match view.update_state {
                    State::Available(_) => view.download_update(cx),
                    State::Ready(..) => view.install_update(cx),
                    _ => view.check_updates(cx),
                })),
        ));
        if let State::Available(version) | State::Ready(version, _) = &self.update_state {
            let url = format!("https://github.com/mijelsma/MQTT-Monitor/releases/tag/v{version}");
            card = card.child(
                Button::new("release-notes")
                    .ghost()
                    .small()
                    .label(tr("Release notes"))
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        panel
            .child(card)
            .child(
                theme
                    .surface()
                    .child(Self::toggle(
                        theme,
                        "auto-update",
                        tr("Check at startup"),
                        tr("Ask before downloading or installing."),
                        self.preferences.check_updates,
                        |prefs, v| prefs.check_updates = v,
                        cx,
                    ))
                    .child(setting_row(
                        theme,
                        tr("Include beta releases"),
                        tr("Also look for preview versions."),
                        Switch::new("beta-updates")
                            .checked(self.preferences.beta_updates)
                            .disabled(busy)
                            .on_click(cx.listener(|view, v: &bool, _, cx| {
                                view.preferences.beta_updates = *v;
                                view.save(cx);
                                view.check_updates(cx);
                            })),
                    )),
            )
            .into_any_element()
    }

    fn toggle(
        theme: Palette,
        id: impl Into<gpui_kit::ElementId>,
        label: &'static str,
        subtitle: &'static str,
        checked: bool,
        update: impl Fn(&mut Preferences, bool) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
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
            .filter(|(key, _)| !self.preferences.broker().variables.contains_key(*key))
            .chain(&self.preferences.broker().variables)
            .enumerate()
            .map(|(index, (key, value))| {
                let edit_key = key.clone();
                let delete_key = key.clone();
                item_row(
                    theme,
                    key.clone(),
                    if self.preferences.broker().variables.contains_key(key) {
                        format!("{} · {}", self.preferences.broker().name, value)
                    } else {
                        value.clone()
                    },
                    Button::new(("edit-variable", index))
                        .small()
                        .outline()
                        .label(tr("Edit"))
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.edit_variable(Some(edit_key.clone()), window, cx)
                        })),
                    theme
                        .delete_button(("delete-variable", index), tr("Delete variable"))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            let prefs = &mut view.preferences;
                            if prefs.brokers[prefs.active]
                                .variables
                                .remove(&delete_key)
                                .is_none()
                            {
                                prefs.variables.remove(&delete_key);
                            }
                            view.save(cx);
                        })),
                )
            });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_color(theme.secondary).child(tr(
                "Insert ${name} into a publish topic or payload to use its value.",
            )))
            .when(
                !self.preferences.variables.is_empty()
                    || !self.preferences.broker().variables.is_empty(),
                |pane| pane.child(theme.surface().children(rows)),
            )
            .child(
                Button::new("add-variable")
                    .primary()
                    .icon(IconName::Plus)
                    .label(tr("Add Variable"))
                    .on_click(
                        cx.listener(|view, _, window, cx| view.edit_variable(None, window, cx)),
                    ),
            )
            .into_any_element()
    }

    fn shortcuts_view(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        if self.preferences.visible_shortcuts().next().is_none() {
            return theme
                .surface()
                .p_4()
                .text_color(theme.secondary)
                .child(tr(
                    "Save a publish draft from the inspector to add a shortcut.",
                ))
                .into_any_element();
        }
        theme
            .surface()
            .children(
                self.preferences
                    .visible_shortcuts()
                    .enumerate()
                    .map(|(index, draft)| {
                        let draft_to_load = draft.clone();
                        item_row(
                            theme,
                            draft.topic.clone(),
                            format!(
                                "{}QoS {} · {} bytes",
                                if index >= self.preferences.shortcuts.len() {
                                    format!("{} · ", self.preferences.broker().name)
                                } else {
                                    String::new()
                                },
                                draft.qos,
                                draft.payload.len()
                            ),
                            Button::new(("open-shortcut", index))
                                .small()
                                .outline()
                                .label(tr("Open"))
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.navigate(Page::Monitor, window, cx);
                                    view.load_draft(draft_to_load.clone(), window, cx);
                                })),
                            theme
                                .delete_button(("delete-shortcut", index), tr("Delete shortcut"))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    let prefs = &mut view.preferences;
                                    if index < prefs.shortcuts.len() {
                                        prefs.shortcuts.remove(index);
                                    } else {
                                        prefs.brokers[prefs.active]
                                            .shortcuts
                                            .remove(index - prefs.shortcuts.len());
                                    }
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
            .child(section_title(theme, tr("Charts")))
            .when(!charts.is_empty(), |pane| {
                pane.child(theme.surface().children(charts.iter().enumerate().map(
                    |(index, chart)| {
                        let source = chart.clone();
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .pr_3()
                            .child(
                                theme
                                    .edit_target(
                                        ("settings-chart", index),
                                        crate::i18n::localized!(
                                            "Edit {}",
                                            "{} bewerken",
                                            chart.title
                                        ),
                                    )
                                    .debug_selector(|| format!("mqtt-settings-chart-{index}"))
                                    .flex_1()
                                    .min_w_0()
                                    .p_3()
                                    .child(item_details(
                                        theme,
                                        chart.title.clone(),
                                        chart.topic.clone(),
                                    ))
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.edit_chart(
                                            Some(index),
                                            Some(source.clone()),
                                            window,
                                            cx,
                                        )
                                    })),
                            )
                            .child(
                                theme
                                    .delete_button(("delete-chart", index), tr("Delete chart"))
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.remove_chart(index, cx)
                                    })),
                            )
                    },
                )))
            })
            .child(
                Button::new("settings-add-chart")
                    .primary()
                    .icon(IconName::Plus)
                    .label(tr("Add Chart"))
                    .on_click(
                        cx.listener(|view, _, window, cx| view.edit_chart(None, None, window, cx)),
                    ),
            )
            .into_any_element()
    }

    pub(crate) fn editor_view(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let (heading, description, fields) = match &self.editor {
            Some(Editor::Broker(editor)) => return self.broker_editor_view(editor, theme, cx),
            Some(Editor::Variable(editor)) => (
                if editor.previous.is_some() {
                    tr("Edit variable")
                } else {
                    tr("Add variable")
                },
                tr("Set a value to reuse in publish topics and payloads."),
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(field(theme, tr("Name"), &editor.key))
                    .child(field(theme, tr("Value"), &editor.value)),
            ),
            Some(Editor::Chart(editor)) => (
                if editor.index.is_some() {
                    tr("Edit chart")
                } else {
                    tr("Add chart")
                },
                tr("Choose the MQTT topic and numeric value to plot."),
                self.chart_fields(editor, theme, cx),
            ),
            None => return div().into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(Self::settings_heading(heading, description, theme))
            .child(theme.surface().p_4().child(fields))
            .into_any_element()
    }

    pub(crate) fn editor_footer(
        &self,
        theme: Palette,
        padding: f32,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        div()
            .flex_shrink_0()
            .bg(theme.pane)
            .border_t_1()
            .border_color(theme.border)
            .child(
                div()
                    .max_w(px(848.0))
                    .mx_auto()
                    .px(px(padding))
                    .py_2p5()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("editor-cancel")
                            .outline()
                            .label(tr("Cancel"))
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.cancel_settings_editor(cx);
                                if view.page == Page::Dashboard {
                                    window.close_dialog(cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("editor-save")
                            .primary()
                            .label(self.save_editor_label())
                            .on_click(cx.listener(
                                |view, _, window, cx| match view.commit_editor(cx) {
                                    Ok(()) if view.page == Page::Dashboard => {
                                        window.close_dialog(cx)
                                    }
                                    Ok(()) => (),
                                    Err(error) => view.report(error.to_string(), true, cx),
                                },
                            )),
                    ),
            )
    }

    pub fn cancel_settings_editor(&mut self, cx: &mut Context<Self>) -> bool {
        if self.editor.is_none() {
            return false;
        }
        if !self.cancel_sub_editor(cx) {
            self.close_settings_editor(cx);
        }
        true
    }

    fn close_settings_editor(&mut self, cx: &mut Context<Self>) {
        self.editor = None;
        self.chart_form_subscriptions.clear();
        self.notice = None;
        cx.notify();
    }

    fn edit_variable(&mut self, key: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let value = key
            .as_ref()
            .and_then(|key| self.preferences.variable(key))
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
    ) -> gpui_kit::Div {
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
                        .child(tr("Numeric fields in the latest payload")),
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
                form.child(theme.badge(
                    crate::i18n::localized!("Latest value  {}", "Laatste waarde  {}", field.value),
                    theme.success,
                ))
            })
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(field(theme, "Chart title (optional)", &editor.title))
                    .child(
                        div()
                            .w(px(100.0))
                            .child(field(theme, tr("Unit"), &editor.unit)),
                    ),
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
                            .child(tr("Chart type")),
                    )
                    .children(
                        [
                            (ChartStyle::Line, tr("Line")),
                            (ChartStyle::Bars, tr("Bars")),
                        ]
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
                    |_, _, event: &gpui_kit::component::input::InputEvent, cx| {
                        if matches!(event, gpui_kit::component::input::InputEvent::Change) {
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
        if self.page == Page::Dashboard {
            let workspace = cx.entity().downgrade();
            window.open_dialog(cx, move |dialog, window, cx| {
                let close_workspace = workspace.clone();
                let content = workspace.update(cx, |view, cx| {
                    let theme = Palette::new(
                        Palette::dark(view.preferences.appearance, window.appearance()),
                        view.preferences.accent_color,
                        view.preferences.theme_preset,
                    );
                    let fields = match &view.editor {
                        Some(Editor::Chart(editor)) => view.chart_fields(editor, theme, cx),
                        _ => div(),
                    };
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .when_some(view.notice.as_ref(), |content, (message, error)| {
                            content.child(
                                div()
                                    .text_color(if *error { theme.error } else { theme.success })
                                    .child(message.clone()),
                            )
                        })
                        .child(fields)
                        .child(view.editor_footer(theme, 0.0, cx))
                });
                dialog
                    .title(if index.is_some() {
                        tr("Edit chart")
                    } else {
                        tr("Add chart")
                    })
                    .width(px(530.0))
                    .centered()
                    .overlay_closable(false)
                    .on_close(move |_, _, cx| {
                        let _ = close_workspace.update(cx, |view, cx| {
                            view.cancel_settings_editor(cx);
                        });
                    })
                    .when_some(content.ok(), |dialog, content| dialog.child(content))
            });
        }
    }

    fn commit_editor(&mut self, cx: &mut Context<Self>) -> Result<()> {
        match self.editor.as_ref() {
            Some(Editor::Broker(_)) => return self.commit_broker_editor(cx),
            Some(Editor::Variable(editor)) => {
                let key = input_value(&editor.key, cx).trim().to_owned();
                ensure!(
                    !key.is_empty() && key.chars().all(|c| c.is_alphanumeric() || c == '_'),
                    tr("Use letters, numbers, or underscores in the variable name.")
                );
                ensure!(
                    editor.previous.as_ref() == Some(&key)
                        || self.preferences.variable(&key).is_none(),
                    tr("That variable name is already in use.")
                );
                let value = input_value(&editor.value, cx);
                let prefs = &mut self.preferences;
                let local = &mut prefs.brokers[prefs.active].variables;
                let variables = if editor
                    .previous
                    .as_ref()
                    .is_some_and(|k| local.contains_key(k))
                {
                    local
                } else {
                    &mut prefs.variables
                };
                if let Some(previous) = &editor.previous {
                    variables.remove(previous);
                }
                variables.insert(key, value);
            }
            Some(Editor::Chart(editor)) => {
                let topic = input_value(&editor.topic, cx).trim().to_owned();
                let pointer = input_value(&editor.pointer, cx).trim().to_owned();
                let mut title = input_value(&editor.title, cx).trim().to_owned();
                ensure!(
                    !topic.is_empty() && !topic.contains(['+', '#', '\0']),
                    tr("Enter a full MQTT topic.")
                );
                ensure!(
                    pointer.is_empty() || pointer.starts_with('/'),
                    tr("Start a JSON pointer with /.")
                );
                ensure!(
                    editor.index.is_some() || self.charts().len() < 24,
                    tr("This dashboard supports up to 24 charts.")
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

fn theme_thumbnail(preview: Palette) -> gpui_kit::Div {
    let line = |width, color| div().w(px(width)).h(px(3.0)).rounded_full().bg(color);
    div()
        .w_full()
        .h(px(61.0))
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(px(5.0))
        .border_1()
        .border_color(preview.border)
        .bg(preview.background)
        .child(
            div()
                .h(px(15.0))
                .flex()
                .items_center()
                .flex_shrink_0()
                .gap(px(3.0))
                .px_1p5()
                .bg(preview.title_bar)
                .children((0..3).map(|_| div().size(px(3.0)).rounded_full().bg(preview.muted))),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .child(
                    div()
                        .w(gpui_kit::relative(0.37))
                        .min_w(px(26.0))
                        .p_1p5()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .bg(preview.pane)
                        .border_r_1()
                        .border_color(preview.border)
                        .child(line(19.0, preview.secondary))
                        .child(line(14.0, preview.accent))
                        .child(line(17.0, preview.muted)),
                )
                .child(
                    div()
                        .min_w_0()
                        .m_1p5()
                        .flex_1()
                        .p_1p5()
                        .rounded(px(3.0))
                        .border_1()
                        .border_color(preview.border)
                        .bg(preview.surface)
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(line(23.0, preview.accent))
                        .child(line(30.0, preview.muted))
                        .child(line(17.0, preview.muted)),
                ),
        )
}

fn choice_group<const N: usize>(buttons: [Button; N]) -> gpui_kit::Div {
    // At its natural width, the grid gives every column room for the widest button.
    div()
        .grid()
        .grid_cols_min_content(N as u16)
        .gap_1()
        .children(buttons)
}

fn appearance_choice(
    id: impl Into<gpui_kit::ElementId>,
    label: &'static str,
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
        .small()
        .label(label)
        .text_color(if active {
            theme.on_accent
        } else {
            theme.primary
        })
        .rounded(px(9.0))
        .tooltip(label)
        .border_1()
        .border_color(Hsla::from(theme.border).opacity(0.65))
        .bg(color)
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
                ),
        )
}

fn field(theme: Palette, label: &'static str, state: &Entity<InputState>) -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap_1p5()
        .child(
            Label::new(label)
                .id(("settings-field-label", state.entity_id().as_u64() as usize))
                .text_color(theme.secondary)
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM),
        )
        .child(Input::new(state).aria_label(label))
}

fn section_title(theme: Palette, text: &'static str) -> gpui_kit::Div {
    div()
        .px_1()
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.primary)
        .child(text)
}

fn setting_row(
    theme: Palette,
    label: &'static str,
    subtitle: impl Into<SharedString>,
    control: impl IntoElement,
) -> gpui_kit::Div {
    div()
        .px_4()
        .py_3()
        .border_b_1()
        .border_color(Hsla::from(theme.border).opacity(0.65))
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(div().font_weight(gpui_kit::FontWeight::MEDIUM).child(label))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme.secondary)
                        .child(subtitle.into()),
                ),
        )
        .child(div().flex_shrink_0().child(control))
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
        .child(item_details(theme, title, subtitle))
        .child(open)
        .child(delete)
        .into_any_element()
}

fn item_details(
    theme: Palette,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
) -> gpui_kit::Div {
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
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{Render, TestAppContext};

    #[gpui_kit::test]
    fn choices_match_the_widest_label_in_a_narrow_settings_row(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);

        struct ChoiceRows;

        impl Render for ChoiceRows {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let theme = Palette::new(true, 0x3B82F6, ThemePreset::Graphite);
                let button = |label: &'static str| {
                    appearance_choice(label, label, false, theme, cx)
                        .debug_selector(|| label.into())
                };
                let natural = |label, selector: &'static str| {
                    appearance_choice(selector, label, false, theme, cx)
                        .debug_selector(|| selector.into())
                };
                div()
                    .w(px(380.0))
                    .flex()
                    .flex_col()
                    .items_start()
                    .child(
                        div()
                            .flex()
                            .child(natural("MQTT 3.1.1", "natural-mqtt"))
                            .child(natural("System", "natural-system").icon(IconName::Frame))
                            .child(natural("Bytes", "natural-bytes")),
                    )
                    .child(div().w_full().child(setting_row(
                        theme,
                        "Default broker protocol",
                        "Used when you add a new broker profile.",
                        choice_group(["MQTT 5.0", "MQTT 3.1.1"].map(button)),
                    )))
                    .child(div().w_full().child(setting_row(
                        theme,
                        "Theme mode",
                        "Follow your system or choose light or dark.",
                        choice_group([
                            button("System").icon(IconName::Frame),
                            button("Light").icon(IconName::Sun),
                            button("Dark").icon(IconName::Moon),
                        ]),
                    )))
                    .child(div().w_full().child(setting_row(
                        theme,
                        "Default payload view",
                        "Choose the format the inspector starts in.",
                        choice_group(["Text", "Bytes"].map(button)),
                    )))
            }
        }

        let (_, cx) = cx.add_window_view(|_, _| ChoiceRows);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let width = |cx: &mut gpui_kit::VisualTestContext, selector| {
            cx.debug_bounds(selector).expect(selector).size.width
        };
        for (reference, choices) in [
            ("natural-mqtt", &["MQTT 5.0", "MQTT 3.1.1"][..]),
            ("natural-system", &["System", "Light", "Dark"][..]),
            ("natural-bytes", &["Text", "Bytes"][..]),
        ] {
            let widest = width(cx, reference);
            assert!(widest > px(24.0));
            for label in choices {
                assert_eq!(width(cx, label), widest, "{label}");
            }
        }
    }

    #[gpui_kit::test]
    fn switch_language_without_reopening_settings(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{AppContext, base::Root, size};
        cx.update(gpui_kit::init);
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut view = Workspace::from_preferences(
                    window,
                    cx,
                    None,
                    Preferences {
                        startup_connection: StartupConnection::Disconnected,
                        ..Default::default()
                    },
                    None,
                );
                view.page = Page::Settings;
                view.section = SettingsSection::Interface;
                view
            });
            Root::new(view, window, cx)
        });
        cx.simulate_resize(size(px(1000.), px(750.)));
        for (locale, title) in [
            ("mqtt-language-Dutch", "Weergave"),
            ("mqtt-language-English", "Appearance"),
        ] {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let bounds = cx.debug_bounds(locale).unwrap();
            cx.simulate_click(bounds.center(), Default::default());
            assert_eq!(SettingsSection::Interface.title(), title);
            assert!(SettingsSection::Interface.matches("taal"));
        }
    }

    #[test]
    fn settings_search_finds_controls_by_words_from_their_panel() {
        assert!(SettingsSection::Interface.matches("animation speed"));
        assert!(SettingsSection::Topics.matches("topic preview"));
        assert!(SettingsSection::Interface.matches("forest theme"));
        assert!(SettingsSection::Inspector.matches("json line numbers"));
        assert!(SettingsSection::Inspector.matches("inline arrays"));
        assert!(SettingsSection::Inspector.matches("terminal wrap lines"));
        assert!(SettingsSection::Inspector.matches("default json format"));
        assert!(SettingsSection::Inspector.matches("minify json"));
        assert!(SettingsSection::Shortcuts.matches("publish qos"));
        assert!(SettingsSection::Brokers.matches("mqtt port"));
        assert!(!SettingsSection::Interface.matches("mqtt port"));
    }
}
