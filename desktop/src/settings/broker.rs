use crate::i18n::tr;
use std::path::PathBuf;

use anyhow::{Context as _, Result, ensure};
use gpui_kit::component::{
    Disableable, Icon, IconName, Sizable,
    button::{Button, ButtonVariants},
    input::{Input, InputState},
    menu::{DropdownMenu, PopupMenuItem},
    switch::Switch,
    tab::{Tab, TabBar},
};
use gpui_kit::{
    AnyElement, App, Context, Entity, FontWeight, IntoElement, PathPromptOptions, Window, div,
    prelude::*, px,
};

use super::{
    Editor, ItemLimit, SettingsSection, appearance_choice, choice_group, field, input_value,
    section_title, setting_row,
};
use crate::preferences::{Broker, BrokerSubscription};
use crate::theme::Palette;
use crate::workspace::Workspace;

#[derive(Clone, Copy, Eq, PartialEq)]
enum BrokerTab {
    Connection,
    Security,
    Subscriptions,
}

impl BrokerTab {
    const ALL: [Self; 3] = [Self::Connection, Self::Security, Self::Subscriptions];

    fn label(self) -> &'static str {
        match self {
            Self::Connection => tr("Connection"),
            Self::Security => tr("Security"),
            Self::Subscriptions => tr("Subscriptions"),
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Connection => IconName::Inbox,
            Self::Security => IconName::Eye,
            Self::Subscriptions => IconName::Folder,
        }
    }
}

#[derive(Clone, Copy)]
enum Certificate {
    Root,
    Identity,
    Key,
}

impl Certificate {
    const ALL: [Self; 3] = [Self::Root, Self::Identity, Self::Key];

    fn label(self) -> &'static str {
        match self {
            Self::Root => tr("Root CA certificate"),
            Self::Identity => tr("Client certificate"),
            Self::Key => tr("Client private key"),
        }
    }

    fn path(self, broker: &mut Broker) -> &mut Option<PathBuf> {
        match self {
            Self::Root => &mut broker.root_ca,
            Self::Identity => &mut broker.client_certificate,
            Self::Key => &mut broker.client_key,
        }
    }

    fn description(self, broker: &Broker) -> String {
        let path = match self {
            Self::Root => &broker.root_ca,
            Self::Identity => &broker.client_certificate,
            Self::Key => &broker.client_key,
        };
        path.as_deref().map_or_else(
            || match self {
                Self::Root => tr("System trust store").into(),
                Self::Identity | Self::Key => tr("Optional PEM file").into(),
            },
            |path| {
                path.file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            },
        )
    }

    fn configured(self, broker: &Broker) -> bool {
        match self {
            Self::Root => broker.root_ca.is_some(),
            Self::Identity => broker.client_certificate.is_some(),
            Self::Key => broker.client_key.is_some(),
        }
    }
}

pub struct BrokerEditor {
    index: Option<usize>,
    draft: Broker,
    tab: BrokerTab,
    name: Entity<InputState>,
    group: Entity<InputState>,
    host: Entity<InputState>,
    port: Entity<InputState>,
    client_id: Entity<InputState>,
    username: Entity<InputState>,
    password: Entity<InputState>,
    loading_password: bool,
    remove_password: bool,
    subscription: Option<SubscriptionEditor>,
}

struct SubscriptionEditor {
    index: Option<usize>,
    name: Entity<InputState>,
    filter: Entity<InputState>,
    qos: u8,
    history: bool,
    retention: ItemLimit,
}

impl BrokerEditor {
    fn mask_password(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        self.loading_password = false;
        self.password
            .update(cx, |input, cx| input.set_masked(true, window, cx));
    }

    fn subscriptions(&self) -> &[BrokerSubscription] {
        self.draft
            .subscriptions
            .as_deref()
            .expect("broker editor subscriptions")
    }

    fn subscriptions_mut(&mut self) -> &mut Vec<BrokerSubscription> {
        self.draft
            .subscriptions
            .as_mut()
            .expect("broker editor subscriptions")
    }

    fn settings(&self, cx: &App) -> Result<Broker> {
        let mut broker = self.draft.clone();
        broker.name = input_value(&self.name, cx).trim().to_owned();
        broker.group = optional_input(&self.group, cx);
        broker.host = input_value(&self.host, cx).trim().to_owned();
        broker.port = input_value(&self.port, cx).trim().parse().context(tr(
            "Enter a port between 1 and 65535 on the Connection tab.",
        ))?;
        broker.client_id = optional_input(&self.client_id, cx);
        broker.username = optional_input(&self.username, cx);
        Ok(broker)
    }
}

impl Workspace {
    pub fn edit_broker(
        &mut self,
        editing: Option<usize>,
        duplicate: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut broker = editing.or(duplicate).map_or_else(
            || Broker {
                host: String::new(),
                port: 1883,
                mqtt5: self.preferences.default_mqtt5,
                ..Broker::default()
            },
            |index| self.preferences.brokers[index].clone(),
        );
        if duplicate.is_some() {
            broker.name.push_str(" copy");
            broker.variables.clear();
            broker.shortcuts.clear();
        } else if editing.is_none() {
            broker.name.clear();
        }
        let subscriptions = if editing.or(duplicate).is_none() {
            vec![BrokerSubscription {
                filter: "#".into(),
                name: String::new(),
                qos: self.preferences.subscribe_qos,
                history_limit: Some(if self.preferences.subscription_history {
                    self.preferences.subscription_retention
                } else {
                    0
                }),
            }]
        } else {
            broker.subscriptions().into_owned()
        };
        broker.subscriptions = Some(subscriptions);
        broker.filter.clear();

        self.editor = Some(Editor::Broker(Box::new(BrokerEditor {
            index: editing,
            tab: BrokerTab::Connection,
            name: new_field(window, cx, tr("e.g. Home broker"), &broker.name),
            group: new_field(
                window,
                cx,
                tr("Optional, e.g. Home"),
                broker.group.as_deref().unwrap_or_default(),
            ),
            host: new_field(window, cx, "broker.example.com", &broker.host),
            port: new_field(window, cx, "1883", &broker.port.to_string()),
            client_id: new_field(
                window,
                cx,
                "mqtt-monitor",
                broker.client_id.as_deref().unwrap_or_default(),
            ),
            username: new_field(
                window,
                cx,
                tr("Optional"),
                broker.username.as_deref().unwrap_or_default(),
            ),
            password: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(if broker.password_ref.is_some() {
                        tr("Saved password")
                    } else if broker.password.is_some() {
                        tr("Leave blank to keep the saved password.")
                    } else {
                        tr("Optional")
                    })
                    .default_value(
                        broker
                            .password
                            .as_ref()
                            .map(|value| value.0.clone())
                            .unwrap_or_default(),
                    )
                    .masked(true)
            }),
            draft: broker,
            loading_password: false,
            remove_password: false,
            subscription: None,
        })));
        self.notice = None;
        cx.notify();
    }

    pub(super) fn broker_editor_section(&self) -> usize {
        match &self.editor {
            Some(Editor::Broker(editor)) if editor.subscription.is_some() => 5,
            Some(Editor::Broker(editor)) => 1 + editor.tab as usize,
            _ => 0,
        }
    }

    fn update_broker_editor(
        &mut self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut BrokerEditor),
    ) {
        if let Some(Editor::Broker(editor)) = &mut self.editor {
            update(editor);
            self.notice = None;
            cx.notify();
        }
    }

    pub(super) fn broker_editor_view(
        &self,
        editor: &BrokerEditor,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = if editor.index.is_some() {
            tr("Edit broker")
        } else {
            tr("Add broker")
        };
        let name = editor.draft.name.clone();
        let subscription_open = editor.subscription.is_some();
        let tabs = BrokerTab::ALL.map(|tab| {
            let active = tab == editor.tab;
            Tab::new()
                .debug_selector(|| format!("mqtt-broker-tab-{}", tab as usize))
                .aria_label(tab.label())
                // Tab::icon selects Kit's fixed-width, icon-only layout.
                .child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_2()
                        .child(Icon::new(tab.icon()).size(px(15.0)))
                        .child(
                            div()
                                .debug_selector(|| {
                                    format!("mqtt-broker-tab-label-{}", tab as usize)
                                })
                                .whitespace_nowrap()
                                .child(tab.label()),
                        ),
                )
                .disabled(subscription_open && !active)
        });
        let content = match editor.tab {
            BrokerTab::Connection => self.broker_connection_fields(editor, theme, cx),
            BrokerTab::Security => self.broker_security_fields(editor, theme, cx),
            BrokerTab::Subscriptions => self.broker_subscriptions(editor, theme, cx),
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div().flex().items_center().gap_3().child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(19.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .when(!name.trim().is_empty(), |title| {
                            title.child(
                                div()
                                    .whitespace_normal()
                                    .text_color(theme.secondary)
                                    .child(name),
                            )
                        }),
                ),
            )
            .child(
                TabBar::new("broker-tabs")
                    .segmented()
                    .selected_index(editor.tab as usize)
                    .children(tabs)
                    .on_click(cx.listener(|view, index: &usize, window, cx| {
                        if let Some(tab) = BrokerTab::ALL.get(*index).copied()
                            && let Some(Editor::Broker(editor)) = &mut view.editor
                        {
                            if tab != BrokerTab::Security {
                                editor.mask_password(window, cx);
                            }
                            editor.tab = tab;
                            view.notice = None;
                            cx.notify();
                        }
                    })),
            )
            .child(content)
            .into_any_element()
    }

    fn broker_connection_fields(
        &self,
        editor: &BrokerEditor,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let group_names: Vec<_> = self
            .preferences
            .broker_groups()
            .into_iter()
            .filter_map(|(name, _)| name)
            .collect();
        let group_view = cx.entity().downgrade();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_title(theme, tr("Profile")))
            .child(
                theme
                    .surface()
                    .child(div().p_4().child(field(theme, tr("Name"), &editor.name)))
                    .child(
                        div()
                            .p_4()
                            .flex()
                            .items_end()
                            .gap_2()
                            .child(field(theme, tr("Group"), &editor.group))
                            .when(!group_names.is_empty(), |row| {
                                row.child(
                                    Button::new("broker-group-options")
                                        .small()
                                        .outline()
                                        .icon(IconName::Folder)
                                        .label(tr("Existing groups"))
                                        .tooltip(tr("Choose a saved group or type a new one"))
                                        .dropdown_menu(move |mut menu, _, _| {
                                            let view = group_view.clone();
                                            menu = menu.item(
                                                PopupMenuItem::new(tr("No group")).on_click(
                                                    move |_, window, cx| {
                                                        let _ = view.update(cx, |view, cx| {
                                                            if let Some(Editor::Broker(editor)) =
                                                                &mut view.editor
                                                            {
                                                                editor.group.update(
                                                                    cx,
                                                                    |input, cx| {
                                                                        input.set_value(
                                                                            "", window, cx,
                                                                        )
                                                                    },
                                                                );
                                                            }
                                                            cx.notify();
                                                        });
                                                    },
                                                ),
                                            );
                                            for group in &group_names {
                                                let group = group.clone();
                                                let view = group_view.clone();
                                                menu = menu.item(
                                                    PopupMenuItem::new(group.clone()).on_click(
                                                        move |_, window, cx| {
                                                            let _ = view.update(cx, |view, cx| {
                                                                if let Some(Editor::Broker(
                                                                    editor,
                                                                )) = &mut view.editor
                                                                {
                                                                    editor.group.update(
                                                                        cx,
                                                                        |input, cx| {
                                                                            input.set_value(
                                                                                group.clone(),
                                                                                window,
                                                                                cx,
                                                                            )
                                                                        },
                                                                    );
                                                                }
                                                                cx.notify();
                                                            });
                                                        },
                                                    ),
                                                );
                                            }
                                            menu
                                        }),
                                )
                            }),
                    ),
            )
            .child(section_title(theme, tr("MQTT connection")))
            .child(
                theme
                    .surface()
                    .child(
                        div()
                            .p_4()
                            .flex()
                            .gap_3()
                            .child(field(theme, "Host", &editor.host))
                            .child(
                                div()
                                    .w(px(90.0))
                                    .child(field(theme, tr("Port"), &editor.port)),
                            ),
                    )
                    .child(setting_row(
                        theme,
                        "Protocol",
                        tr("Choose the MQTT version supported by the broker."),
                        choice_group([(true, "MQTT 5.0"), (false, "MQTT 3.1.1")].map(
                            |(mqtt5, label)| {
                                appearance_choice(
                                    ("broker-protocol", usize::from(mqtt5)),
                                    label,
                                    editor.draft.mqtt5 == mqtt5,
                                    theme,
                                    cx,
                                )
                                .on_click(cx.listener(
                                    move |view, _, _, cx| {
                                        view.update_broker_editor(cx, |editor| {
                                            editor.draft.mqtt5 = mqtt5
                                        });
                                    },
                                ))
                            },
                        )),
                    ))
                    .child(
                        div()
                            .p_4()
                            .child(field(theme, tr("Client ID"), &editor.client_id)),
                    )
                    .child(setting_row(
                        theme,
                        tr("Unique client ID suffix"),
                        tr("Append a suffix to avoid sharing a client ID with another connection."),
                        Switch::new("broker-client-suffix")
                            .checked(editor.draft.random_client_id_suffix)
                            .on_click(cx.listener(|view, checked: &bool, _, cx| {
                                view.update_broker_editor(cx, |editor| {
                                    editor.draft.random_client_id_suffix = *checked
                                });
                            })),
                    )),
            )
            .into_any_element()
    }

    fn toggle_password_visibility(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Editor::Broker(editor)) = &mut self.editor else {
            return;
        };
        if editor.remove_password || editor.loading_password {
            return;
        }
        let input = editor.password.read(cx);
        let reference = editor
            .draft
            .password_ref
            .as_ref()
            .filter(|_| input.presentation().is_masked() && input.value().is_empty());
        let Some(reference) = reference.cloned() else {
            editor
                .password
                .update(cx, |state, cx| state.toggle_masked(window, cx));
            cx.notify();
            return;
        };

        // A v1 profile may not have connected yet. Only read the old credential
        // on request, and ignore the result if the user left or started typing.
        editor.loading_password = true;
        let field = editor.password.downgrade();
        let read = cx
            .background_executor()
            .spawn(async move { crate::credentials::read(&reference) });
        cx.spawn_in(window, async move |this, cx| {
            let value = read.await;
            let _ = this.update_in(cx, |view, window, cx| {
                let Some(Editor::Broker(editor)) = &mut view.editor else {
                    return;
                };
                if editor.password.downgrade() != field || !editor.loading_password {
                    return;
                }
                editor.loading_password = false;
                cx.notify();
                if !editor.password.read(cx).value().is_empty() {
                    return;
                }
                match value {
                    Ok(value) => editor.password.update(cx, |state, cx| {
                        state.set_value(value, window, cx);
                        state.set_masked(false, window, cx);
                    }),
                    Err(error) => view.report(error.to_string(), true, cx),
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn broker_security_fields(
        &self,
        editor: &BrokerEditor,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let saved_password = editor.draft.password_ref.is_some() || editor.draft.password.is_some();
        let masked = editor.password.read(cx).presentation().is_masked();
        let action = if masked {
            tr("Show password")
        } else {
            tr("Hide password")
        };
        let password_field = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme.secondary)
                    .child(tr("Password")),
            )
            .child(
                Input::new(&editor.password)
                    .aria_label(tr("Password"))
                    .disabled(editor.remove_password)
                    .suffix(
                        Button::new("broker-password-visibility")
                            .debug_selector(|| "mqtt-password-visibility".into())
                            .xsmall()
                            .ghost()
                            .icon(if masked {
                                IconName::Eye
                            } else {
                                IconName::EyeOff
                            })
                            .tooltip(action)
                            .disabled(editor.remove_password || editor.loading_password)
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.toggle_password_visibility(window, cx)
                            })),
                    ),
            );
        let auth = theme
            .surface()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(field(theme, tr("Username"), &editor.username))
            .child(password_field)
            .when(saved_password, |card| {
                card.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(12.))
                                .text_color(theme.secondary)
                                .child(if editor.remove_password {
                                    tr("Saved password will be removed.")
                                } else if editor.draft.password_ref.is_some() {
                                    tr("Leave blank to keep the saved password.")
                                } else {
                                    ""
                                }),
                        )
                        .child(
                            Button::new("broker-clear-password")
                                .small()
                                .outline()
                                .label(if editor.remove_password {
                                    tr("Keep password")
                                } else {
                                    tr("Remove password")
                                })
                                .on_click(cx.listener(|view, _, window, cx| {
                                    if let Some(Editor::Broker(editor)) = &mut view.editor {
                                        editor.remove_password = !editor.remove_password;
                                        editor.mask_password(window, cx);
                                        view.notice = None;
                                        cx.notify();
                                    }
                                })),
                        ),
                )
            });
        div().debug_selector(|| "mqtt-broker-security".into()).flex().flex_col().gap_3()
            .child(section_title(theme, tr("Authentication")))
            .child(auth)
            .child(section_title(theme, tr("Transport security")))
            .child(theme.surface()
                .child(setting_row(theme, tr("Use TLS"), tr("Encrypt the connection to the broker."),
                    Switch::new("broker-tls").checked(editor.draft.tls)
                        .on_click(cx.listener(|view, checked: &bool, window, cx| {
                            if let Some(Editor::Broker(editor)) = &mut view.editor {
                                editor.draft.tls = *checked;
                                let port = input_value(&editor.port, cx);
                                let standard = if *checked { ("1883", "8883") } else { ("8883", "1883") };
                                if port.trim() == standard.0 {
                                    editor.port.update(cx, |input, cx| input.set_value(standard.1, window, cx));
                                }
                                cx.notify();
                            }
                        }))
                ))
                .when(editor.draft.tls, |card| {
                    card.child(setting_row(theme, tr("Verify broker certificate"),
                        if editor.draft.verify_server { tr("Verify the certificate chain and hostname.") } else { tr("The broker’s identity will not be verified.") },
                        Switch::new("broker-verify-certificate").checked(editor.draft.verify_server)
                            .on_click(cx.listener(|view, checked: &bool, _, cx| {
                                view.update_broker_editor(cx, |editor| editor.draft.verify_server = *checked);
                            }))
                    ))
                }))
            .when(editor.draft.tls, |pane| {
                if cfg!(target_os = "ios") {
                    return pane.child(div().text_color(theme.secondary)
                        .child(tr("iPad uses the system trust store. Custom CA and client certificate files are not supported yet.")));
                }
                pane.child(section_title(theme, tr("Certificates")))
                    .child(theme.surface().children(Certificate::ALL.map(|kind| {
                        let configured = kind.configured(&editor.draft);
                        setting_row(theme, kind.label(), kind.description(&editor.draft),
                            div().flex().gap_1()
                                .child(Button::new(("broker-choose-file", kind as usize)).small().outline()
                                    .icon(IconName::FolderOpen)
                                    .label(if configured { tr("Replace") } else { tr("Choose") })
                                    .on_click(cx.listener(move |view, _, _, cx| view.choose_certificate(kind, cx))))
                                .when(configured, |buttons| {
                                    buttons.child(Button::new(("broker-remove-file", kind as usize)).small().ghost()
                                        .icon(IconName::Close).tooltip(tr("Remove file"))
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            view.update_broker_editor(cx, |editor| *kind.path(&mut editor.draft) = None);
                                        })))
                                })
                        )
                    })))
            })
            .into_any_element()
    }

    fn choose_certificate(&mut self, kind: Certificate, cx: &mut Context<Self>) {
        let Some(Editor::Broker(editor)) = &self.editor else {
            return;
        };
        let id = editor.name.entity_id();
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(kind.label().into()),
        });
        cx.spawn(async move |entity, cx| {
            let Ok(result) = chosen.await else { return };
            let _ = entity.update(cx, |view, cx| {
                let Some(Editor::Broker(editor)) = &mut view.editor else {
                    return;
                };
                if editor.name.entity_id() != id {
                    return;
                }
                match result {
                    Ok(Some(paths)) => {
                        *kind.path(&mut editor.draft) = paths.into_iter().next();
                        view.notice = None;
                        cx.notify();
                    }
                    Ok(None) => {}
                    Err(error) => view.report(error.to_string(), true, cx),
                }
            });
        })
        .detach();
    }

    fn broker_subscriptions(
        &self,
        editor: &BrokerEditor,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(subscription) = &editor.subscription {
            return self.subscription_fields(subscription, theme, cx);
        }
        let subscriptions = editor.subscriptions();
        div()
            .debug_selector(|| "mqtt-broker-subscriptions".into())
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_title(theme, tr("Topic filters")))
                    .child(
                        Button::new("broker-add-subscription")
                            .small()
                            .outline()
                            .icon(IconName::Plus)
                            .label(tr("Add subscription"))
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.edit_subscription(None, window, cx)
                            })),
                    ),
            )
            .child(
                theme
                    .surface()
                    .when(subscriptions.is_empty(), |card| {
                        card.child(div().p_4().text_color(theme.secondary).child(tr(
                            "Add a topic filter to receive messages from this broker.",
                        )))
                    })
                    .children(subscriptions.iter().enumerate().map(|(index, sub)| {
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .pr_4()
                            .when(index > 0, |row| row.border_t_1().border_color(theme.border))
                            .child(
                                theme
                                    .edit_target(
                                        ("broker-subscription", index),
                                        crate::i18n::localized!(
                                            "Edit {}",
                                            "{} bewerken",
                                            sub.label()
                                        ),
                                    )
                                    .debug_selector(|| format!("mqtt-broker-subscription-{index}"))
                                    .flex_1()
                                    .min_w_0()
                                    .flex_col()
                                    .items_start()
                                    .px_4()
                                    .py_2p5()
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.edit_subscription(Some(index), window, cx)
                                    }))
                                    .child(
                                        div()
                                            .max_w_full()
                                            .font_weight(FontWeight::MEDIUM)
                                            .truncate()
                                            .child(sub.label().to_owned()),
                                    )
                                    .child(
                                        div()
                                            .max_w_full()
                                            .text_size(px(11.0))
                                            .text_color(theme.secondary)
                                            .truncate()
                                            .child(if sub.name.is_empty() {
                                                format!("QoS {} · {}", sub.qos, sub.history_label())
                                            } else {
                                                format!(
                                                    "{} · QoS {} · {}",
                                                    sub.filter,
                                                    sub.qos,
                                                    sub.history_label()
                                                )
                                            }),
                                    ),
                            )
                            .when(subscriptions.len() > 1, |row| {
                                row.children(
                                    [
                                        (index.checked_sub(1), IconName::ArrowUp, tr("Move up")),
                                        (
                                            (index + 1 < subscriptions.len()).then_some(index + 1),
                                            IconName::ArrowDown,
                                            tr("Move down"),
                                        ),
                                    ]
                                    .into_iter()
                                    .enumerate()
                                    .map(
                                        |(direction, (target, icon, label))| {
                                            Button::new((
                                                "broker-move-subscription",
                                                index * 2 + direction,
                                            ))
                                            .small()
                                            .ghost()
                                            .icon(icon)
                                            .tooltip(label)
                                            .disabled(target.is_none())
                                            .on_click(
                                                cx.listener(move |view, _, _, cx| {
                                                    if let Some(target) = target {
                                                        view.update_broker_editor(cx, |editor| {
                                                            editor
                                                                .subscriptions_mut()
                                                                .swap(index, target)
                                                        });
                                                    }
                                                }),
                                            )
                                        },
                                    ),
                                )
                            })
                            .child(
                                theme
                                    .delete_button(
                                        ("broker-remove-subscription", index),
                                        tr("Remove subscription"),
                                    )
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.update_broker_editor(cx, |editor| {
                                            editor.subscriptions_mut().remove(index);
                                        });
                                    })),
                            )
                    })),
            )
            .into_any_element()
    }

    fn edit_subscription(
        &mut self,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Editor::Broker(editor)) = &mut self.editor else {
            return;
        };
        let existing = index.and_then(|index| editor.subscriptions().get(index));
        let retention = existing.map_or(self.preferences.subscription_retention, |sub| {
            sub.history_limit
                .unwrap_or(mqtt_monitor::Subscription::MAX_HISTORY)
                .max(1)
        });
        editor.subscription = Some(SubscriptionEditor {
            index,
            name: new_field(
                window,
                cx,
                tr("Optional"),
                existing.map_or("", |sub| &sub.name),
            ),
            filter: new_field(
                window,
                cx,
                "e.g. home/+/sensor/#",
                existing.map_or("", |sub| &sub.filter),
            ),
            qos: existing.map_or(self.preferences.subscribe_qos, |sub| sub.qos),
            history: existing.map_or(self.preferences.subscription_history, |sub| {
                sub.history_limit != Some(0)
            }),
            // The broker draft is committed by Save subscription.
            retention: ItemLimit::new(
                retention,
                mqtt_monitor::Subscription::MAX_HISTORY,
                window,
                cx,
                |_, _, _| {},
            ),
        });
        self.notice = None;
        cx.notify();
    }

    fn subscription_fields(
        &self,
        sub: &SubscriptionEditor,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .debug_selector(|| "mqtt-broker-subscription-editor".into())
            .flex()
            .flex_col()
            .gap_3()
            .child(section_title(
                theme,
                if sub.index.is_some() {
                    tr("Edit subscription")
                } else {
                    tr("New subscription")
                },
            ))
            .child(
                theme
                    .surface()
                    .child(
                        div()
                            .p_4()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(field(theme, tr("Display name"), &sub.name))
                            .child(field(theme, tr("Topic filter"), &sub.filter)),
                    )
                    .child(setting_row(
                        theme,
                        tr("Quality of service"),
                        [tr("At most once"), tr("At least once"), tr("Exactly once")]
                            [usize::from(sub.qos.min(2))],
                        choice_group([(0, "QoS 0"), (1, "QoS 1"), (2, "QoS 2")].map(
                            |(qos, label)| {
                                appearance_choice(
                                    ("subscribe-qos", qos as usize),
                                    label,
                                    sub.qos == qos,
                                    theme,
                                    cx,
                                )
                                .on_click(cx.listener(
                                    move |view, _, _, cx| {
                                        view.update_broker_editor(cx, |editor| {
                                            if let Some(sub) = &mut editor.subscription {
                                                sub.qos = qos;
                                            }
                                        });
                                    },
                                ))
                            },
                        )),
                    )),
            )
            .child(section_title(theme, tr("Message history")))
            .child(
                theme
                    .surface()
                    .child(setting_row(
                        theme,
                        tr("Keep history"),
                        if sub.history {
                            tr("Overlapping filters use the highest enabled limit.")
                        } else {
                            tr("Other matching filters can still retain history.")
                        },
                        Switch::new("subscription-history")
                            .checked(sub.history)
                            .on_click(cx.listener(|view, checked: &bool, _, cx| {
                                view.update_broker_editor(cx, |editor| {
                                    if let Some(sub) = &mut editor.subscription {
                                        sub.history = *checked;
                                    }
                                });
                            })),
                    ))
                    .when(sub.history, |card| {
                        card.child(
                            sub.retention
                                .render("history", tr("Messages per topic"), theme),
                        )
                    }),
            )
            .into_any_element()
    }

    pub(super) fn cancel_sub_editor(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(Editor::Broker(editor)) = &mut self.editor
            && editor.subscription.take().is_some()
        {
            editor.tab = BrokerTab::Subscriptions;
            self.notice = None;
            cx.notify();
            return true;
        }
        false
    }

    pub(super) fn commit_broker_editor(&mut self, cx: &mut Context<Self>) -> Result<()> {
        let Some(Editor::Broker(editor)) = &mut self.editor else {
            return Ok(());
        };
        if let Some(sub) = &editor.subscription {
            let subscription = BrokerSubscription {
                filter: input_value(&sub.filter, cx).trim().into(),
                name: input_value(&sub.name, cx).trim().into(),
                qos: sub.qos,
                history_limit: if sub.history {
                    let limit = sub.retention.value(cx);
                    if limit == mqtt_monitor::Subscription::MAX_HISTORY
                        && sub.index.is_some_and(|index| {
                            editor.subscriptions()[index].history_limit.is_none()
                        })
                    {
                        None
                    } else {
                        Some(limit)
                    }
                } else {
                    Some(0)
                },
            };
            subscription.subscription().validated()?;
            ensure!(
                !editor
                    .subscriptions()
                    .iter()
                    .enumerate()
                    .any(|(i, other)| Some(i) != sub.index && other.filter == subscription.filter),
                tr("A subscription already uses this topic filter.")
            );
            match sub.index {
                Some(index) => editor.subscriptions_mut()[index] = subscription,
                None => editor.subscriptions_mut().push(subscription),
            }
            self.cancel_sub_editor(cx);
            return Ok(());
        }

        let mut broker = editor.settings(cx)?;
        let index = editor.index;
        if let Some(group) = &broker.group
            && let Some(existing) = self
                .preferences
                .brokers
                .iter()
                .enumerate()
                .filter(|(other, _)| Some(*other) != index)
                .filter_map(|(_, broker)| broker.group.as_ref())
                .find(|existing| existing.eq_ignore_ascii_case(group))
        {
            broker.group = Some(existing.clone());
        }
        let old = index.map(|index| &self.preferences.brokers[index]);
        let entered = input_value(&editor.password, cx);
        let password = if editor.remove_password {
            None
        } else if entered.is_empty() {
            broker.saved_password()?
        } else {
            Some(entered)
        };
        self.preferences.validate_broker(&broker, index)?;
        let connection = broker.connection(password.clone()).validated()?;
        if let Some(tls) = &connection.tls
            && old.is_none_or(|previous| previous.connection(None).tls.as_ref() != Some(tls))
        {
            tls.transport().map_err(anyhow::Error::msg)?;
        }

        ensure!(
            password.is_none() || self.store.is_some(),
            tr("Settings storage is unavailable. The password was not saved.")
        );
        broker.password = password.map(crate::preferences::FilePassword);
        broker.password_ref = None;
        let reconnect = index
            .and_then(|index| self.broker_monitor(index))
            .is_some_and(crate::monitor::Monitor::active)
            && old.is_some_and(|previous| {
                previous.password != broker.password
                    || previous.password_ref != broker.password_ref
                    || previous.connection(None) != broker.connection(None)
            });
        let mut preferences = self.preferences.clone();
        if let Some(index) = index {
            let old = std::mem::replace(&mut preferences.brokers[index], broker.clone());
            if old.name != broker.name
                && let Some(charts) = preferences.charts.remove(&old.name)
            {
                preferences.charts.insert(broker.name, charts);
            }
        } else {
            preferences.brokers.push(broker);
        }
        if let Some(store) = &self.store
            && let Err(error) = store.write(&preferences)
        {
            return Err(error.context(tr("Could not save the broker profile.")));
        }
        self.preferences = preferences;
        if index.is_none() {
            self.inactive_monitors
                .push(Some(crate::monitor::Monitor::new(
                    self.preferences.default_scope,
                    self.preferences.default_match,
                )));
        }
        self.close_settings_editor(cx);
        if reconnect && let Some(index) = index {
            self.connect_broker(index, cx);
        }
        Ok(())
    }

    pub(super) fn remove_broker(&mut self, index: usize, cx: &mut Context<Self>) -> Result<()> {
        let active = self.preferences.active;
        let mut preferences = self.preferences.clone();
        if preferences.brokers.len() <= 1 || index >= preferences.brokers.len() {
            return Ok(());
        }
        let broker = preferences.brokers.remove(index);
        preferences.charts.remove(&broker.name);
        preferences
            .connected_brokers
            .retain(|connected| *connected != index);
        for connected in &mut preferences.connected_brokers {
            if *connected > index {
                *connected -= 1;
            }
        }
        preferences.active = if index == active {
            0
        } else if index < active {
            active - 1
        } else {
            active
        };
        if let Some(store) = &self.store {
            store
                .write(&preferences)
                .context(tr("Could not delete the broker profile."))?;
        }
        let previous = std::mem::replace(
            &mut self.monitor,
            crate::monitor::Monitor::new(
                self.preferences.default_scope,
                self.preferences.default_match,
            ),
        );
        let mut monitors = std::mem::take(&mut self.inactive_monitors);
        monitors[active] = Some(previous);
        let removed = monitors
            .remove(index)
            .expect("deleted broker monitor exists");
        removed.disconnect();
        self.monitor = monitors[preferences.active]
            .take()
            .expect("selected broker monitor exists");
        self.inactive_monitors = monitors;
        self.preferences = preferences;
        if index == active {
            self.dashboard.reset();
            self.traffic.reset();
            self.tree_cursor = None;
            self.reset_message_history();
            self.sync_open_topic();
            self.reset_topic_scroll();
        }
        self.refresh_monitor();
        cx.notify();
        Ok(())
    }

    pub(super) fn save_editor_label(&self) -> &'static str {
        match &self.editor {
            Some(Editor::Broker(editor)) if editor.subscription.is_some() => {
                tr("Save subscription")
            }
            Some(Editor::Broker(_)) => tr("Save broker"),
            _ => tr("Save"),
        }
    }

    pub fn show_broker_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.section = SettingsSection::Brokers;
        self.navigate(crate::workspace::Page::Settings, window, cx);
    }
}

fn new_field(
    window: &mut Window,
    cx: &mut Context<Workspace>,
    hint: &'static str,
    value: &str,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(hint)
            .default_value(value.to_owned())
    })
}

fn optional_input(state: &Entity<InputState>, cx: &App) -> Option<String> {
    let value = input_value(state, cx).trim().to_owned();
    (!value.is_empty()).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{Preferences, StartupConnection};
    use crate::workspace::Page;
    use gpui_kit::{TestAppContext, base::Root, size};

    #[gpui_kit::test]
    fn password_is_saved_in_settings_by_default_and_can_be_removed(cx: &mut TestAppContext) {
        use crate::preferences::PreferenceStore;
        cx.update(gpui_kit::init);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        let mut workspace = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut view = Workspace::from_preferences(
                    window,
                    cx,
                    Some(PreferenceStore::for_test(path.clone())),
                    Preferences {
                        startup_connection: StartupConnection::Disconnected,
                        animations: false,
                        ..Default::default()
                    },
                    None,
                );
                view.page = Page::Settings;
                view.section = SettingsSection::Brokers;
                view.edit_broker(Some(0), None, window, cx);
                view.update_broker_editor(cx, |e| e.tab = BrokerTab::Security);
                view
            });
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.unwrap();
        cx.simulate_resize(size(px(1100.), px(1000.)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, cx| {
            workspace.update(cx, |view, cx| {
                let Some(Editor::Broker(editor)) = &view.editor else {
                    panic!()
                };
                editor.password.update(cx, |input, cx| {
                    input.set_value(" synthetic secret ", window, cx)
                });
                view.commit_broker_editor(cx).unwrap();
                let saved = view.store.as_ref().unwrap().read().unwrap();
                assert!(saved.broker().password_ref.is_none());
                assert_eq!(
                    saved.broker().saved_password().unwrap().as_deref(),
                    Some(" synthetic secret ")
                );
                assert!(!format!("{:?}", saved.broker()).contains("synthetic secret"));
                view.edit_broker(Some(0), None, window, cx);
                view.update_broker_editor(cx, |e| e.tab = BrokerTab::Security);
            });
            window.draw(cx).clear(cx);
        });
        let check_password = |view: &Workspace, cx: &App, masked: bool| {
            let Some(Editor::Broker(editor)) = &view.editor else {
                panic!()
            };
            let password = editor.password.read(cx);
            assert!(password.value().as_ref() == " synthetic secret ");
            assert_eq!(password.presentation().is_masked(), masked);
        };
        workspace.read_with(cx, |view, cx| check_password(view, cx, true));
        for masked in [false, true, false] {
            let eye = cx.debug_bounds("mqtt-password-visibility").unwrap();
            cx.simulate_click(eye.center(), Default::default());
            workspace.read_with(cx, |view, cx| check_password(view, cx, masked));
        }
        let tab = cx.debug_bounds("mqtt-broker-tab-0").unwrap();
        cx.simulate_click(tab.center(), Default::default());
        cx.update(|window, cx| {
            workspace.update(cx, |view, cx| {
                check_password(view, cx, true);
                view.commit_broker_editor(cx).unwrap();
                assert!(view.preferences.broker().password.is_some());
                view.edit_broker(Some(0), None, window, cx);
                view.update_broker_editor(cx, |e| e.remove_password = true);
                view.commit_broker_editor(cx).unwrap();
            })
        });
        let json = std::fs::read_to_string(path).unwrap();
        assert!(!json.contains("synthetic secret"));
        assert!(!json.contains("\"password\""));
    }

    #[gpui_kit::test]
    fn broker_history_changes_only_the_subscription_draft(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut workspace = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let prefs = Preferences {
                startup_connection: StartupConnection::Disconnected,
                animations: false,
                ..Default::default()
            };
            let view = cx.new(|cx| {
                let mut view = Workspace::from_preferences(window, cx, None, prefs, None);
                view.page = Page::Settings;
                view.section = SettingsSection::Brokers;
                view.edit_broker(Some(0), None, window, cx);
                view.update_broker_editor(cx, |e| e.tab = BrokerTab::Subscriptions);
                view.edit_subscription(Some(0), window, cx);
                view
            });
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.unwrap();
        cx.simulate_resize(size(px(1024.), px(1000.)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let track = cx.debug_bounds("mqtt-history-slider").unwrap();
        cx.simulate_click(track.center(), Default::default());
        workspace.read_with(cx, |view, cx| {
            let Some(Editor::Broker(editor)) = &view.editor else {
                panic!()
            };
            let value = editor.subscription.as_ref().unwrap().retention.value(cx);
            assert!((490..=510).contains(&value), "{value}");
            assert_eq!(editor.subscriptions()[0].history_limit, None);
        });
        let number = cx.debug_bounds("mqtt-history-number").unwrap();
        cx.simulate_click(number.center(), Default::default());
        cx.simulate_keystrokes("cmd-a");
        cx.simulate_input("137");
        workspace.update(cx, |view, cx| {
            view.commit_broker_editor(cx).unwrap();
            let Some(Editor::Broker(editor)) = &view.editor else {
                panic!()
            };
            assert_eq!(editor.subscriptions()[0].history_limit, Some(137));
            assert_eq!(
                view.preferences.broker().subscriptions()[0].history_limit,
                None
            );
        });
    }
}
