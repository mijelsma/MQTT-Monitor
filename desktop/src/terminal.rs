mod ansi;

use std::collections::VecDeque;
use std::sync::Arc;

use gpui_kit::component::{
    Disableable, IconName, Sizable,
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState},
};
use gpui_kit::{
    AnyElement, AppContext, ClipboardItem, Context, Entity, EntityId, FollowMode, FontWeight,
    KeyDownEvent, ListAlignment, ListState, Subscription, Window, div, list, prelude::*, px, rgb,
};
use mqtt_monitor::{ConnectionState, MonitorSession, TerminalEntry};

use crate::icons::MonitorIcon;
use crate::inspector::PAYLOAD_FONT;
use crate::preferences::qos;
use crate::theme::Palette;
use crate::workspace::{Page, Workspace};

const MAX_LOG_BYTES: usize = 8 * 1024 * 1024;
const MAX_MESSAGE_BYTES: usize = 16 * 1024;

pub(crate) struct Terminal {
    topic: String,
    destination: Entity<InputState>,
    command: Entity<InputState>,
    _submit: Subscription,
    commands: VecDeque<String>,
    recall: Option<usize>,
    draft: String,
    scroll: ListState,
    lines: VecDeque<String>,
    bytes: usize,
    after: u64,
    limit: usize,
}

pub(crate) struct Request {
    session: Arc<MonitorSession>,
    id: u32,
    after: u64,
    owner: EntityId,
}

pub(crate) struct Update {
    owner: EntityId,
    limit: usize,
    after: u64,
    lines: Vec<String>,
}

fn log_text(entry: TerminalEntry) -> String {
    let Some(bytes) = entry.payload else {
        return format!("{} [payload expired]", entry.preview.unwrap_or_default());
    };
    let sample = &bytes[..bytes.len().min(MAX_MESSAGE_BYTES)];
    if sample.contains(&0) {
        return format!("[binary · {} bytes]", bytes.len());
    }
    let mut text = String::from_utf8_lossy(sample).into_owned();
    if bytes.len() > sample.len() {
        text.push_str(" … [truncated]");
    }
    text
}

impl Request {
    pub fn fetch(self) -> Update {
        let batch = self.session.terminal_since(self.id, self.after);
        Update {
            owner: self.owner,
            limit: batch.limit,
            after: batch
                .entries
                .last()
                .map_or(self.after, |entry| entry.sequence),
            lines: batch.entries.into_iter().map(log_text).collect(),
        }
    }
}

impl Terminal {
    pub fn apply(&mut self, update: Update) -> bool {
        if self.command.entity_id() != update.owner
            || (self.limit == update.limit && update.lines.is_empty())
        {
            return false;
        }
        self.limit = update.limit;
        self.after = update.after;
        self.append(update.lines);
        true
    }

    fn append(&mut self, lines: Vec<String>) {
        let old = self.lines.len();
        self.bytes += lines.iter().map(String::len).sum::<usize>();
        self.lines.extend(lines);
        let mut removed = 0;
        while self.lines.len() > self.limit || self.bytes > MAX_LOG_BYTES {
            self.bytes -= self.lines.pop_front().unwrap().len();
            removed += 1;
        }
        let kept = old.saturating_sub(removed);
        if removed > 0 {
            self.scroll.splice(0..removed.min(old), 0);
        }
        if self.lines.len() > kept {
            self.scroll.splice(kept..kept, self.lines.len() - kept);
        }
    }

    fn clear(&mut self) {
        self.lines.clear();
        self.bytes = 0;
        self.scroll.reset(0);
        self.scroll.set_follow_mode(FollowMode::Tail);
    }

    fn recall(&mut self, older: bool, window: &mut Window, cx: &mut Context<Workspace>) {
        let count = self.commands.len();
        if count == 0 {
            return;
        }
        let index = self.recall.unwrap_or(count);
        if index == count {
            if !older {
                return;
            }
            self.draft = self.command.read(cx).value().to_string();
        }
        let index = if older {
            index.saturating_sub(1)
        } else {
            index + 1
        };
        self.recall = (index < count).then_some(index);
        let value = self.commands.get(index).unwrap_or(&self.draft).clone();
        self.command
            .update(cx, |input, cx| input.set_value(value, window, cx));
    }
}

impl Workspace {
    pub(crate) fn terminal_request(&self) -> Option<Request> {
        let terminal = self.terminal.as_ref()?;
        Some(Request {
            session: self.monitor.session.clone()?,
            id: self.monitor.selected?,
            after: terminal.after,
            owner: terminal.command.entity_id(),
        })
    }

    pub(crate) fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.monitor.selected else {
            return;
        };
        let Some(topic) = self
            .monitor
            .selected_path
            .clone()
            .or_else(|| self.monitor.session.as_ref()?.topic_path(id))
            .or_else(|| {
                self.monitor
                    .detail
                    .as_ref()
                    .map(|detail| detail.message.topic.clone())
            })
        else {
            return;
        };
        let destination = Self::new_input(window, cx, topic.clone());
        let command = cx.new(|cx| InputState::new(window, cx).placeholder("Send a message…"));
        let submit = cx.subscribe_in(
            &command,
            window,
            |view, input, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. })
                    && view.terminal.as_ref().is_some_and(|t| t.command == *input)
                {
                    view.send_terminal(window, cx);
                }
            },
        );
        let scroll = ListState::new(0, ListAlignment::Top, px(120.));
        scroll.set_follow_mode(FollowMode::Tail);
        let workspace = cx.entity_id();
        scroll.set_scroll_handler(move |_, _, cx| cx.notify(workspace));
        #[cfg(not(target_os = "ios"))]
        command.update(cx, |input, cx| input.focus(window, cx));
        self.terminal = Some(Terminal {
            topic,
            destination,
            command,
            _submit: submit,
            scroll,
            lines: VecDeque::new(),
            bytes: 0,
            after: 0,
            limit: 1,
            commands: VecDeque::new(),
            draft: String::new(),
            recall: None,
        });
        self.message_history_open = false;
        self.monitor.select_history(None);
        self.refresh_monitor();
        cx.notify();
    }

    pub(crate) fn close_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.terminal = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn send_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(terminal) = &mut self.terminal else {
            return;
        };
        let command = terminal.command.read(cx).value().to_string();
        if command.is_empty() || self.page != Page::Monitor {
            return;
        }
        let topic = terminal.destination.read(cx).value().to_string();
        let result = self
            .monitor
            .session
            .as_ref()
            .filter(|_| self.monitor.connection() == ConnectionState::Connected)
            .ok_or(mqtt_monitor::MonitorError::NotConnected)
            .and_then(|session| {
                session.publish(
                    topic.clone(),
                    command.as_bytes().to_vec(),
                    qos(self.preferences.default_publish_qos),
                    false,
                )
            });
        if let Err(error) = result {
            self.report(error.to_string(), true, cx);
            return;
        }
        if command.len() <= MAX_MESSAGE_BYTES && terminal.commands.back() != Some(&command) {
            if terminal.commands.len() == 100 {
                terminal.commands.pop_front();
            }
            terminal.commands.push_back(command.clone());
        }
        terminal.recall = None;
        terminal.draft.clear();
        terminal.command.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.focus(window, cx);
        });
        if topic != terminal.topic {
            let echo = if command.len() > MAX_MESSAGE_BYTES {
                "[large message sent]"
            } else {
                &command
            };
            terminal.append(vec![format!("\x1b[96m› {topic}\x1b[0m  {echo}")]);
        }
        self.refresh_monitor();
        cx.notify();
    }

    pub(crate) fn terminal_view(
        &self,
        terminal: &Terminal,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let connected = self.monitor.connection() == ConnectionState::Connected;
        let entity = cx.entity().downgrade();
        let log = list(terminal.scroll.clone(), move |index, _, app| {
            let item = entity.upgrade().and_then(|view| {
                let terminal = view.read(app).terminal.as_ref()?;
                terminal
                    .lines
                    .get(index)
                    .map(|raw| ansi::decode(raw).styled())
            });
            div()
                .w_full()
                .min_h(px(19.))
                .children(item)
                .into_any_element()
        });
        let following = terminal.scroll.is_following_tail();
        let scroll = terminal.scroll.clone();
        let source = terminal.topic.clone();
        let destination = source.clone();
        div()
            .debug_selector(|| "mqtt-terminal".into())
            .size_full()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(theme.pane)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_2()
                    .flex_shrink_0()
                    .bg(theme.surface)
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        Button::new("terminal-back")
                            .debug_selector(|| "mqtt-terminal-back".into())
                            .small()
                            .ghost()
                            .icon(IconName::ChevronLeft)
                            .label("Terminal")
                            .tooltip("Return to Message Detail")
                            .on_click(
                                cx.listener(|view, _, window, cx| view.close_terminal(window, cx)),
                            ),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("terminal-follow")
                            .small()
                            .ghost()
                            .icon(IconName::ArrowDown)
                            .label(if !following {
                                "Latest"
                            } else if connected {
                                "Live"
                            } else {
                                "Offline"
                            })
                            .text_color(if !connected {
                                theme.muted
                            } else if following {
                                theme.success
                            } else {
                                theme.accent
                            })
                            .tooltip(if following {
                                "Pause automatic scrolling"
                            } else {
                                "Jump to latest and follow"
                            })
                            .on_click(cx.listener(move |_, _, _, cx| {
                                scroll.set_follow_mode(if following {
                                    FollowMode::Normal
                                } else {
                                    FollowMode::Tail
                                });
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("terminal-copy")
                            .small()
                            .ghost()
                            .icon(IconName::Copy)
                            .tooltip("Copy terminal as plain text")
                            .on_click(cx.listener(|view, _, _, cx| {
                                if let Some(t) = &view.terminal {
                                    let text = t
                                        .lines
                                        .iter()
                                        .map(|s| ansi::decode(s).text)
                                        .collect::<Vec<_>>()
                                        .join("\n");
                                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                                }
                            })),
                    )
                    .child(
                        Button::new("terminal-clear")
                            .small()
                            .ghost()
                            .icon(MonitorIcon::Clear)
                            .debug_selector(|| "mqtt-terminal-clear".into())
                            .tooltip("Clear screen only")
                            .on_click(cx.listener(|view, _, _, cx| {
                                if let Some(t) = &mut view.terminal {
                                    t.clear();
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .flex_shrink_0()
                    .child(
                        div()
                            .size(px(7.))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(if connected {
                                theme.success
                            } else {
                                theme.muted
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(PAYLOAD_FONT)
                            .text_size(px(12.))
                            .text_color(theme.primary)
                            .truncate()
                            .child(source.clone()),
                    )
                    .child(
                        Button::new("terminal-copy-topic")
                            .small()
                            .ghost()
                            .icon(IconName::Copy)
                            .tooltip("Copy listening topic")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(source.clone()))
                            })),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.secondary)
                            .child(format!("{} / {}", terminal.lines.len(), terminal.limit)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .px_3()
                    .py_2()
                    .bg(if theme.background.r < 0.5 {
                        theme.background
                    } else {
                        rgb(0x171b22)
                    })
                    .font_family(PAYLOAD_FONT)
                    .text_size(px(12.5))
                    .line_height(px(19.))
                    .text_color(rgb(0xdce1ea))
                    .when(terminal.lines.is_empty(), |body| {
                        body.child(div().text_color(rgb(0x9299a8)).child(if connected {
                            "Waiting for messages…"
                        } else {
                            "Offline"
                        }))
                    })
                    .when(!terminal.lines.is_empty(), |body| {
                        body.child(log.size_full())
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .px_3()
                    .py_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(theme.secondary)
                                    .child("Send to"),
                            )
                            .child(
                                Input::new(&terminal.destination)
                                    .small()
                                    .flex_1()
                                    .min_w_0()
                                    .aria_label("Publish topic")
                                    .font_family(PAYLOAD_FONT),
                            )
                            .child(
                                Button::new("terminal-reset-target")
                                    .small()
                                    .ghost()
                                    .icon(IconName::Undo2)
                                    .tooltip("Use the listening topic")
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        if let Some(t) = &view.terminal {
                                            t.destination.update(cx, |input, cx| {
                                                input.set_value(destination.clone(), window, cx)
                                            });
                                        }
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .font_family(PAYLOAD_FONT)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.accent)
                                    .child(">"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .debug_selector(|| "mqtt-terminal-command".into())
                                    .capture_key_down(cx.listener(
                                        |view, event: &KeyDownEvent, window, cx| {
                                            let key = event.keystroke.key.as_str();
                                            if matches!(key, "up" | "down")
                                                && event.keystroke.modifiers == Default::default()
                                                && let Some(t) = &mut view.terminal
                                            {
                                                t.recall(key == "up", window, cx);
                                                cx.stop_propagation();
                                            }
                                        },
                                    ))
                                    .child(
                                        Input::new(&terminal.command)
                                            .flex_1()
                                            .min_w_0()
                                            .font_family(PAYLOAD_FONT)
                                            .aria_label("Terminal message")
                                            .appearance(false)
                                            .focus_bordered(false),
                                    ),
                            )
                            .child(
                                Button::new("terminal-send")
                                    .primary()
                                    .small()
                                    .icon(MonitorIcon::Publish)
                                    .debug_selector(|| "mqtt-terminal-send".into())
                                    .label("Send")
                                    .disabled(!connected)
                                    .tooltip("Publish with Enter · Retain off")
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.send_terminal(window, cx)
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{Preferences, StartupConnection};
    use gpui_kit::{TestAppContext, base::Root, size};

    #[gpui_kit::test]
    #[ignore = "requires Mosquitto on 127.0.0.1:1884"]
    fn terminal_publishes_to_another_topic_while_listening(cx: &mut TestAppContext) {
        use mqtt_monitor::{BrokerProfile, Protocol, QoS};
        use std::time::{Duration, Instant};

        let wait = |condition: &dyn Fn() -> bool| {
            let start = Instant::now();
            while !condition() {
                assert!(start.elapsed() < Duration::from_secs(5), "broker timeout");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let session = MonitorSession::connect(BrokerProfile {
            host: "127.0.0.1".into(),
            port: 1884,
            protocol: Protocol::Mqtt5,
            filter: "#".into(),
            qos: QoS::AtLeastOnce,
        })
        .unwrap();
        wait(&|| session.connection_state() == ConnectionState::Connected);
        let source = format!("terminal-log-{}", std::process::id());
        let target = format!("terminal-send-{}", std::process::id());
        let lookup = |topic: &str| {
            session
                .snapshot(mqtt_monitor::OutlineRequest {
                    query: String::new(),
                    expanded: vec![],
                    offset: 0,
                    limit: 100,
                    since_revision: None,
                })
                .unwrap()
                .rows
                .into_iter()
                .find(|r| r.label == topic)
                .map(|r| r.id)
        };
        session
            .publish(
                source.clone(),
                b"\x1b[32m[I] ready\x1b[0m".to_vec(),
                QoS::AtLeastOnce,
                false,
            )
            .unwrap();
        wait(&|| lookup(&source).is_some());
        let id = lookup(&source).unwrap();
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
                view.monitor.session = Some(session.clone());
                view.monitor.select(Some(id));
                view.sync_open_topic();
                view.open_terminal(window, cx);
                let update = view.terminal_request().unwrap().fetch();
                let t = view.terminal.as_mut().unwrap();
                t.apply(update);
                assert_eq!(ansi::decode(&t.lines[0]).text, "[I] ready");
                t.destination
                    .update(cx, |input, cx| input.set_value(target.clone(), window, cx));
                view
            });
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.unwrap();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let prompt = cx.debug_bounds("mqtt-terminal-command").unwrap();
        cx.simulate_click(prompt.center(), Default::default());
        cx.simulate_input("status $raw");
        cx.simulate_keystrokes("enter");
        wait(&|| lookup(&target).is_some());
        let result = session.detail(lookup(&target).unwrap(), None).unwrap();
        assert_eq!(result.preview.as_deref(), Some("status $raw"));
        assert!(!result.retained);
        session
            .publish(
                source.clone(),
                b"still listening".to_vec(),
                QoS::AtLeastOnce,
                false,
            )
            .unwrap();
        wait(&|| session.detail(id, None).unwrap().topic_sequence == 2);
        workspace.update(cx, |view, cx| {
            let update = view.terminal_request().unwrap().fetch();
            let t = view.terminal.as_mut().unwrap();
            t.apply(update);
            assert_eq!(t.topic, source);
            assert_eq!(t.lines.back().unwrap(), "still listening");
            assert!(t.command.read(cx).value().is_empty());
        });
        session.disconnect();
    }

    #[gpui_kit::test]
    fn terminal_keeps_topic_and_prompt_separate_and_follows_live_messages(cx: &mut TestAppContext) {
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
                view.monitor.select(Some(1));
                view.monitor.selected_path = Some("device/log".to_owned());
                view.compact_inspector = true;
                view
            });
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.unwrap();
        cx.simulate_resize(size(px(375.), px(700.)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let tab = cx.debug_bounds("mqtt-terminal-tab").unwrap();
        cx.simulate_click(tab.center(), Default::default());
        let owner = workspace.update(cx, |view, cx| {
            let terminal = view.terminal.as_mut().expect("terminal opened");
            assert_eq!(terminal.destination.read(cx).value().as_ref(), "device/log");
            let owner = terminal.command.entity_id();
            terminal.apply(Update {
                owner,
                limit: 5000,
                after: 5000,
                lines: (1..=5000)
                    .map(|i| format!("\x1b[32m[I] {i}\x1b[0m"))
                    .collect(),
            });
            terminal.commands.push_back("status".into());
            cx.notify();
            owner
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let send = cx.debug_bounds("mqtt-terminal-send").unwrap();
        assert!(send.right() <= px(375.) && send.bottom() <= px(700.));
        let prompt = cx.debug_bounds("mqtt-terminal-command").unwrap();
        cx.simulate_click(prompt.center(), Default::default());
        cx.simulate_keystrokes("up");
        workspace.read_with(cx, |view, cx| {
            let t = view.terminal.as_ref().unwrap();
            assert!(t.scroll.is_following_tail());
            assert!(t.scroll.logical_scroll_top().item_ix > 4900);
            assert_eq!(t.command.read(cx).value().as_ref(), "status");
        });
        cx.simulate_keystrokes("enter");
        workspace.read_with(cx, |view, cx| {
            assert!(view.notice.as_ref().is_some_and(|(_, error)| *error));
            assert_eq!(
                view.terminal
                    .as_ref()
                    .unwrap()
                    .command
                    .read(cx)
                    .value()
                    .as_ref(),
                "status"
            );
        });
        cx.simulate_keystrokes("down");
        workspace.update(cx, |view, cx| {
            let t = view.terminal.as_mut().unwrap();
            assert_eq!(t.command.read(cx).value().as_ref(), "");
            t.apply(Update {
                owner,
                limit: 5000,
                after: 5001,
                lines: vec!["last".into()],
            });
            assert_eq!(t.lines.len(), 5000);
            assert_eq!(t.lines.back().unwrap(), "last");
            assert_eq!(t.scroll.item_count(), 5000);
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let clear = cx.debug_bounds("mqtt-terminal-clear").unwrap();
        cx.simulate_click(clear.center(), Default::default());
        workspace.read_with(cx, |view, _| {
            let t = view.terminal.as_ref().unwrap();
            assert_eq!(t.after, 5001);
            assert!(t.lines.is_empty());
        });
        let back = cx.debug_bounds("mqtt-terminal-back").unwrap();
        cx.simulate_click(back.center(), Default::default());
        workspace.read_with(cx, |view, _| {
            assert!(view.terminal.is_none());
            assert_eq!(view.monitor.selected, Some(1));
        });
    }
}
