use crate::i18n::tr;
mod ansi;

use std::cell::Cell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::{
    Disableable, IconName, Sizable,
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState},
    menu::{DropdownMenu, PopupMenuItem},
    scroll::ScrollableElement,
};
use gpui_kit::{
    AnyElement, AppContext, ClipboardItem, Context, Entity, EntityId, FollowMode, FontWeight,
    KeyDownEvent, ListAlignment, ListState, Pixels, ScrollHandle, Subscription, Window,
    assets::IconName as Glyph, div, list, prelude::*, px, rgb,
};
use mqtt_monitor::{ConnectionState, MonitorSession, TerminalEntry};

use crate::icons::MonitorIcon;
use crate::inspector::PAYLOAD_FONT;
use crate::preferences::{TerminalJson, qos};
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
    wrap: bool,
    json: TerminalJson,
    scroll: ListState,
    horizontal: ScrollHandle,
    content_width: Rc<Cell<Pixels>>,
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

fn display_line(raw: &str, format: TerminalJson, inline_limit: usize) -> ansi::Line {
    if format != TerminalJson::Original
        && raw.trim_start().starts_with(['{', '['])
        && serde_json::from_str::<serde_json::Value>(raw).is_ok()
    {
        let formatted = crate::inspector_payload::format_json(
            raw,
            (format == TerminalJson::Pretty).then_some(inline_limit),
        );
        return ansi::decode(&formatted);
    }
    ansi::decode(raw)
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
    pub(crate) fn refresh_language(&self, window: &mut Window, cx: &mut Context<Workspace>) {
        self.command.update(cx, |input, cx| {
            input.set_placeholder(tr("Send a message…"), window, cx)
        });
    }

    pub(crate) fn set_wrap(&mut self, wrap: bool) {
        self.wrap = wrap;
        self.reflow();
    }

    pub(crate) fn set_json(&mut self, json: TerminalJson) {
        self.json = json;
        self.reflow();
    }

    pub(crate) fn inline_limit_changed(&self) {
        if self.json == TerminalJson::Pretty {
            self.reflow();
        }
    }

    fn reflow(&self) {
        self.content_width.set(px(0.));
        self.horizontal.set_offset(Default::default());
        self.scroll.remeasure();
    }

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
        self.content_width.set(px(0.));
        self.horizontal.set_offset(Default::default());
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
        let command = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Send a message…")));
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
            wrap: self.preferences.terminal_wrap,
            json: self.preferences.terminal_json,
            scroll,
            horizontal: ScrollHandle::new(),
            content_width: Default::default(),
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
                tr("[large message sent]")
            } else {
                &command
            };
            terminal.append(vec![format!("\x1b[96m› {topic}\x1b[0m  {echo}")]);
        }
        self.refresh_monitor();
        cx.notify();
    }

    fn terminal_json_menu(
        format: TerminalJson,
        theme: Palette,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let workspace = cx.weak_entity();
        Button::new("terminal-json")
            .debug_selector(|| "mqtt-terminal-json".into())
            .small()
            .ghost()
            .icon(Glyph::Braces)
            .when(wide, |b| {
                b.label(match format {
                    TerminalJson::Original => "JSON",
                    TerminalJson::Pretty => tr("Pretty"),
                    TerminalJson::Minified => tr("Minified"),
                })
            })
            .dropdown_caret(true)
            .tooltip(tr("JSON formatting"))
            .when(format != TerminalJson::Original, |b| {
                b.bg(theme.selected).text_color(theme.accent)
            })
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |mut menu, _, _| {
                for (choice, label) in [
                    (TerminalJson::Original, tr("Original")),
                    (TerminalJson::Pretty, tr("Prettify JSON")),
                    (TerminalJson::Minified, tr("Minify JSON")),
                ] {
                    let view = workspace.clone();
                    menu = menu.item(
                        PopupMenuItem::element(move |_, _| {
                            div()
                                .debug_selector(|| format!("mqtt-terminal-json-{choice:?}"))
                                .child(label)
                        })
                        .accessibility_label(label)
                        .checked(choice == format)
                        .on_click(move |_, _, cx| {
                            let _ = view.update(cx, |view, cx| {
                                if let Some(terminal) = &mut view.terminal {
                                    terminal.set_json(choice);
                                    cx.notify();
                                }
                            });
                        }),
                    );
                }
                menu
            })
    }

    pub(crate) fn terminal_view(
        &self,
        terminal: &Terminal,
        theme: Palette,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let connected = self.monitor.connection() == ConnectionState::Connected;
        let wrap = terminal.wrap;
        let format = terminal.json;
        let inline_limit = self.preferences.json_inline_array_max_items;
        let wide = width >= 480.;
        let entity = cx.entity().downgrade();
        let width = terminal.content_width.clone();
        let log = list(terminal.scroll.clone(), move |index, _, app| {
            let item = entity.upgrade().and_then(|view| {
                let terminal = view.read(app).terminal.as_ref()?;
                terminal
                    .lines
                    .get(index)
                    .map(|raw| display_line(raw, format, inline_limit).styled())
            });
            let row = div().w_full().min_h(px(19.));
            if wrap {
                row.children(item).into_any_element()
            } else {
                // A tail-following virtual list lays out its items backwards. Infer
                // the horizontal extent from the unwrapped children it actually draws.
                let width = width.clone();
                row.flex()
                    .child(div().flex_shrink_0().whitespace_nowrap().children(item))
                    .on_children_prepainted(move |children, window, _| {
                        if let Some(bounds) = children.first()
                            && bounds.size.width > width.get()
                        {
                            width.set(bounds.size.width.ceil());
                            window.request_animation_frame();
                        }
                    })
                    .into_any_element()
            }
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
                            .tooltip(tr("Return to Message Detail"))
                            .on_click(
                                cx.listener(|view, _, window, cx| view.close_terminal(window, cx)),
                            ),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("terminal-wrap")
                            .debug_selector(|| "mqtt-terminal-wrap".into())
                            .small()
                            .ghost()
                            .icon(Glyph::TextWrap)
                            .when(wide, |b| b.label(tr("Wrap lines")))
                            .rounded(px(6.))
                            .toggled(wrap)
                            .when(wrap, |b| b.bg(theme.selected).text_color(theme.accent))
                            .tooltip(tr("Wrap lines"))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if let Some(terminal) = &mut view.terminal {
                                    terminal.set_wrap(!wrap);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(Self::terminal_json_menu(format, theme, wide, cx))
                    .child(
                        Button::new("terminal-follow")
                            .small()
                            .ghost()
                            .icon(IconName::ArrowDown)
                            .label(if !following {
                                tr("Latest")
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
                                tr("Pause automatic scrolling")
                            } else {
                                tr("Jump to latest and follow")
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
                            .tooltip(tr("Copy terminal as plain text"))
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
                            .tooltip(tr("Clear screen only"))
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
                            .tooltip(tr("Copy listening topic"))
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
                            tr("Waiting for messages…")
                        } else {
                            "Offline"
                        }))
                    })
                    .when(!terminal.lines.is_empty(), |body| {
                        if wrap {
                            body.child(log.size_full())
                        } else {
                            // Scroll the entire virtual list on one horizontal axis. The
                            // list itself continues to handle vertical scrolling and follow.
                            body.child(
                                div()
                                    .relative()
                                    .size_full()
                                    .child(
                                        div()
                                            .id("terminal-horizontal")
                                            .size_full()
                                            .flex()
                                            .overflow_x_scroll()
                                            .track_scroll(&terminal.horizontal)
                                            .child(
                                                log.w(terminal.content_width.get())
                                                    .h_full()
                                                    .min_w_full()
                                                    .flex_shrink_0(),
                                            ),
                                    )
                                    .horizontal_scrollbar(&terminal.horizontal),
                            )
                        }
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
                                    .child(tr("Send to")),
                            )
                            .child(
                                Input::new(&terminal.destination)
                                    .small()
                                    .flex_1()
                                    .min_w_0()
                                    .aria_label(tr("Publish topic"))
                                    .font_family(PAYLOAD_FONT),
                            )
                            .child(
                                Button::new("terminal-reset-target")
                                    .small()
                                    .ghost()
                                    .icon(IconName::Undo2)
                                    .tooltip(tr("Use the listening topic"))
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
                                            .aria_label(tr("Terminal message"))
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
                                    .label(tr("Send"))
                                    .disabled(!connected)
                                    .tooltip(tr("Publish with Enter · Retain off"))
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

    #[test]
    fn formatting_only_applies_to_complete_json_messages() {
        let json = "{\n \"a\": [1, 2]\n}";
        assert_eq!(display_line(json, TerminalJson::Original, 2).text, json);
        assert_eq!(
            display_line(json, TerminalJson::Minified, 2).text,
            r#"{"a":[1,2]}"#
        );
        assert_eq!(
            display_line(json, TerminalJson::Pretty, 1).text,
            "{\n  \"a\": [\n    1,\n    2\n  ]\n}"
        );
        assert_eq!(
            display_line(json, TerminalJson::Pretty, 2).text,
            "{\n  \"a\": [1, 2]\n}"
        );
        for message in [
            "[I] ready",
            "{missing",
            "temp: {\"value\":42}",
            "\x1b[32m[I] café\x1b[0m",
            "1.2300",
            "[] … [truncated]",
        ] {
            let expected = ansi::decode(message).text;
            for format in [TerminalJson::Pretty, TerminalJson::Minified] {
                assert_eq!(display_line(message, format, 2).text, expected);
            }
        }
    }

    #[gpui_kit::test]
    fn inspector_defaults_survive_temporary_display_changes(cx: &mut TestAppContext) {
        use crate::settings::SettingsSection;

        cx.update(gpui_kit::init);
        let mut workspace = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let preferences = Preferences {
                    startup_connection: StartupConnection::Disconnected,
                    animations: false,
                    ..Default::default()
                };
                let mut view = Workspace::from_preferences(window, cx, None, preferences, None);
                view.monitor.select(Some(1));
                view.monitor.selected_path = Some("device/log".to_owned());
                view.open_terminal(window, cx);
                view.navigate(Page::Settings, window, cx);
                view.section = SettingsSection::Inspector;
                view
            });
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.unwrap();
        cx.simulate_resize(size(px(375.), px(960.)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let first = cx
            .debug_bounds("mqtt-default-terminal-json-Original")
            .unwrap();
        let last = cx
            .debug_bounds("mqtt-default-terminal-json-Minified")
            .unwrap();
        assert!(first.left() >= px(0.) && last.right() <= px(375.));
        assert!(last.size.height > px(12.) && first.right() < last.left());
        for selector in [
            "mqtt-default-wrap",
            "mqtt-default-pretty-json",
            "mqtt-default-terminal-json-Pretty",
        ] {
            let button = cx.debug_bounds(selector).expect(selector);
            assert!(button.bottom() <= px(960.), "{selector} is visible");
            cx.simulate_click(button.center(), Default::default());
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        cx.update(|window, cx| {
            workspace.update(cx, |v, cx| {
                assert!(!v.preferences.terminal_wrap);
                assert_eq!(v.preferences.terminal_json, TerminalJson::Pretty);
                assert!(v.preferences.json_minified && v.json_minified);
                let terminal = v.terminal.as_mut().unwrap();
                assert!(!terminal.wrap);
                assert_eq!(terminal.json, TerminalJson::Pretty);
                terminal.set_wrap(true);
                terminal.set_json(TerminalJson::Original);
                v.close_terminal(window, cx);
                v.open_terminal(window, cx);
                let reopened = v.terminal.as_ref().unwrap();
                assert!(!reopened.wrap);
                assert_eq!(reopened.json, TerminalJson::Pretty);
                v.json_minified = false;
                v.reset_message_history();
                assert!(v.json_minified);
            })
        });
    }

    #[gpui_kit::test]
    fn terminal_wrap_switches_between_multiline_and_horizontal_scrolling(cx: &mut TestAppContext) {
        use gpui_kit::{ScrollDelta, ScrollEvent, point};
        cx.update(gpui_kit::init);
        let mut workspace = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut view = Workspace::from_preferences(
                    window,
                    cx,
                    None,
                    Preferences {
                        startup_connection: StartupConnection::Disconnected,
                        animations: false,
                        ..Default::default()
                    },
                    None,
                );
                view.monitor.select(Some(1));
                view.monitor.selected_path = Some("test/log".into());
                view.compact_inspector = true;
                view.open_terminal(window, cx);
                let terminal = view.terminal.as_mut().unwrap();
                terminal.limit = 200;
                terminal.append(vec![
                    format!("\x1b[32m{}\x1b[0m", "sample ".repeat(24));
                    100
                ]);
                view
            });
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.unwrap();
        cx.simulate_resize(size(px(375.), px(700.)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let (scroll, horizontal) = workspace.read_with(cx, |v, _| {
            let t = v.terminal.as_ref().unwrap();
            (t.scroll.clone(), t.horizontal.clone())
        });
        assert!(scroll.bounds_for_item(99).unwrap().size.height > px(19.));
        let button = cx.debug_bounds("mqtt-terminal-wrap").unwrap();
        cx.simulate_click(button.center(), Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(workspace.read_with(cx, |v, _| v.preferences.terminal_wrap));
        assert_eq!(scroll.bounds_for_item(99).unwrap().size.height, px(19.));
        assert!(
            horizontal.max_offset().x > px(100.),
            "no horizontal overflow: {:?}",
            horizontal.max_offset()
        );
        cx.simulate_event(ScrollEvent {
            position: horizontal.bounds().center(),
            delta: ScrollDelta::Pixels(point(px(-75.), px(0.))),
            ..Default::default()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(horizontal.offset().x < px(0.));
        assert!(scroll.is_following_tail());
        cx.simulate_event(ScrollEvent {
            position: horizontal.bounds().center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(90.))),
            ..Default::default()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(!scroll.is_following_tail());
        cx.simulate_click(button.center(), Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(workspace.read_with(cx, |v, _| v.terminal.as_ref().unwrap().wrap));
        assert_eq!(horizontal.offset().x, px(0.));
        assert!(!scroll.is_following_tail());
        assert_eq!(scroll.item_count(), 100);

        let menu = cx.debug_bounds("mqtt-terminal-json").unwrap();
        cx.simulate_click(menu.center(), Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let minify = cx.debug_bounds("mqtt-terminal-json-Minified").unwrap();
        cx.simulate_click(minify.center(), Default::default());
        assert_eq!(
            workspace.read_with(cx, |v, _| v.terminal.as_ref().unwrap().json),
            TerminalJson::Minified
        );
        assert!(workspace.read_with(cx, |v, _| v.terminal.as_ref().unwrap().wrap));
        assert_eq!(scroll.item_count(), 100);
        assert_eq!(
            workspace.read_with(cx, |v, _| v.preferences.terminal_json),
            TerminalJson::Original
        );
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
