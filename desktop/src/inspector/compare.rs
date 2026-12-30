use bytes::Bytes;
use gpui_kit::{ListAlignment, ListState, ScrollStrategy, Task, list};
use mqtt_monitor::HistoryPreview;
use similar::{ChangeTag, TextDiff};
use std::sync::Arc;

use super::*;

const DIFF_LIMIT: usize = 1024 * 1024;

#[derive(Clone)]
struct Snapshot {
    sequence: u64,
    number: u64,
    bytes: Option<Bytes>,
    preview: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Payload,
    Unified,
    Split,
}

#[derive(Default)]
pub(crate) struct Comparison {
    current: Option<Snapshot>,
    previous: Option<Snapshot>,
    pinned: Option<Snapshot>,
    layout: Option<Layout>,
    raw: bool,
    reversed: bool,
    task: Option<Task<()>>,
    result: Option<RenderedDiff>,
}

struct RenderedDiff {
    diff: Arc<Diff>,
    unified: ListState,
    split: ListState,
}

struct Diff {
    mode: &'static str,
    lines: Vec<Line>,
    pairs: Vec<(Option<usize>, Option<usize>)>,
    added: usize,
    removed: usize,
}

struct Line {
    old: Option<usize>,
    new: Option<usize>,
    tag: ChangeTag,
    text: String,
}

impl Comparison {
    pub(super) fn selected(&self) -> Option<u64> {
        self.current.as_ref().map(|message| message.sequence)
    }

    pub(super) fn is_pinned(&self, sequence: u64) -> bool {
        self.pinned.as_ref().is_some_and(|a| a.sequence == sequence)
    }

    fn pair(&self) -> Result<(&Snapshot, &Snapshot), &'static str> {
        let b = self.current.as_ref().ok_or(tr("Select a message"))?;
        let a = self
            .pinned
            .as_ref()
            .or(self.previous.as_ref())
            .ok_or(tr("No previous message in history"))?;
        if a.sequence == b.sequence {
            return Err(tr("Baseline pinned · Select another message"));
        }
        for item in [a, b] {
            let bytes = item
                .bytes
                .as_ref()
                .ok_or(tr("Full payload no longer available"))?;
            if bytes.len() > DIFF_LIMIT {
                return Err(tr("Diff limited to 1 MiB per message"));
            }
        }
        Ok(if self.reversed { (b, a) } else { (a, b) })
    }
}

// History is newest first. Other topics share the global sequence counter.
fn previous_index(history: &HistoryPreview, index: usize) -> Option<usize> {
    let current = &history.entries.get(index)?.message;
    let previous = &history.entries.get(index + 1)?.message;
    (previous.topic_sequence.checked_add(1) == Some(current.topic_sequence)).then_some(index + 1)
}

impl Workspace {
    pub(super) fn start_history(&mut self, cx: &mut Context<Self>) {
        if self.comparison.current.is_some() {
            return;
        }
        let Some(history) = &self.monitor.history else {
            return;
        };
        let selected = self
            .monitor
            .history_sequence
            .and_then(|seq| history.entries.iter().find(|e| e.message.sequence == seq));
        let Some(entry) = selected.or_else(|| history.entries.first()) else {
            return;
        };
        // A cached list can lag behind the Message tab until the first history refresh.
        if selected.is_none()
            && self
                .monitor
                .detail
                .as_ref()
                .is_some_and(|latest| latest.message.topic_sequence > entry.message.topic_sequence)
        {
            return;
        }
        self.browse_history(entry.message.sequence, cx);
    }

    pub(crate) fn update_history_browser(&mut self, before: Option<u64>, cx: &mut Context<Self>) {
        let Some(history) = &self.monitor.history else {
            return;
        };
        let newest = history.entries.first().map(|e| e.message.sequence);
        if self.comparison.current.is_none() {
            self.start_history(cx);
        } else if before != newest
            && let Some(before) = before
        {
            // Keep the list anchored while reading older entries, but let new rows appear at the top.
            let state = self.history_scroll.0.borrow();
            let mut offset = state.base_handle.offset();
            if offset.y < px(0.)
                && let Some(size) = state.last_item_size
                && let Some(added) = history
                    .entries
                    .iter()
                    .position(|e| e.message.sequence == before)
            {
                offset.y -= size.item.height * added as f32;
                state.base_handle.set_offset(offset);
            }
        }
    }

    fn snapshot(&self, index: usize) -> Option<Snapshot> {
        let item = self.monitor.history.as_ref()?.entries.get(index)?;
        let sequence = item.message.sequence;
        let bytes = self
            .monitor
            .session
            .as_ref()
            .zip(self.monitor.selected)
            .and_then(|(session, topic)| session.payload_prefix(topic, sequence, usize::MAX));
        Some(Snapshot {
            sequence,
            number: item.message.topic_sequence,
            bytes,
            preview: item.preview.clone(),
        })
    }

    pub(super) fn browse_history(&mut self, sequence: u64, cx: &mut Context<Self>) {
        let Some(history) = &self.monitor.history else {
            return;
        };
        let Some(index) = history
            .entries
            .iter()
            .position(|item| item.message.sequence == sequence)
        else {
            return;
        };
        self.history_scroll
            .scroll_to_item(index, ScrollStrategy::Nearest);
        if self.comparison.selected() == Some(sequence) {
            cx.notify();
            return;
        }
        self.comparison.current = self.snapshot(index);
        self.comparison.previous = previous_index(history, index).and_then(|i| self.snapshot(i));
        self.comparison.reversed = false;
        self.monitor.select_history(Some(sequence));
        self.refresh_monitor();
        self.refresh_diff(cx);
    }

    pub(super) fn pin_history(&mut self, sequence: u64, cx: &mut Context<Self>) {
        self.comparison.pinned = if self.comparison.is_pinned(sequence) {
            None
        } else if self.comparison.selected() == Some(sequence) {
            self.comparison.current.clone()
        } else {
            self.monitor
                .history
                .as_ref()
                .and_then(|history| {
                    history
                        .entries
                        .iter()
                        .position(|e| e.message.sequence == sequence)
                })
                .and_then(|index| self.snapshot(index))
        };
        self.comparison.reversed = false;
        self.refresh_diff(cx);
    }

    fn refresh_diff(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        // Cancel the previous job when browsing quickly. Payloads share the broker buffer.
        self.comparison.task = None;
        self.comparison.result = None;
        if self.comparison.layout == Some(Layout::Payload) {
            return;
        }
        let Ok((a, b)) = self.comparison.pair() else {
            return;
        };
        let (Some(left), Some(right)) = (a.bytes.clone(), b.bytes.clone()) else {
            return;
        };
        let raw = self.comparison.raw;
        let executor = cx.background_executor().clone();
        self.comparison.task = Some(cx.spawn(async move |entity, cx| {
            let diff = executor
                .spawn(async move { diff_payloads(&left, &right, raw) })
                .await;
            let _ = entity.update(cx, |view, cx| {
                view.comparison.result = Some(RenderedDiff {
                    unified: ListState::new(diff.lines.len(), ListAlignment::Top, px(120.)),
                    split: ListState::new(diff.pairs.len(), ListAlignment::Top, px(120.)),
                    diff: Arc::new(diff),
                });
                cx.notify();
            });
        }));
    }

    pub(super) fn history_toolbar(
        &self,
        theme: Palette,
        history: &HistoryPreview,
        cx: &mut Context<Self>,
    ) -> Div {
        let limit = history.visible_limit;
        let stored = history.entries.len();
        let selection = self.comparison.selected();
        let index = history
            .entries
            .iter()
            .position(|e| Some(e.message.sequence) == selection);
        let step = |id: &'static str, icon: IconName, help: &'static str, index: Option<usize>| {
            let target = index
                .and_then(|i| history.entries.get(i))
                .map(|e| e.message.sequence);
            quiet_action(id, icon, help, theme)
                .disabled(target.is_none())
                .debug_selector(|| format!("mqtt-{id}"))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(seq) = target {
                        view.browse_history(seq, cx);
                    }
                }))
        };
        let newest = history.entries[0].message.sequence;
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .h(px(38.))
            .gap_1()
            .child(
                div()
                    .id("history-retention")
                    .child(theme.badge(
                        crate::i18n::localized!("{stored} stored", "{stored} bewaard"),
                        theme.secondary,
                    ))
                    .tooltip(move |window, cx| {
                        Tooltip::new(crate::i18n::localized!(
                            "History limit for this topic: {limit} messages",
                            "Historielimiet voor dit topic: {limit} berichten"
                        ))
                        .build(window, cx)
                    }),
            )
            .child(div().flex_1())
            .when_some(self.comparison.pinned.as_ref(), |row, pin| {
                let seq = pin.sequence;
                row.child(
                    Button::new("unpin")
                        .ghost()
                        .small()
                        .icon(Glyph::Pin)
                        .label(format!("#{}", pin.number))
                        .text_color(theme.accent)
                        .tooltip(tr("Unpin and compare with previous"))
                        .on_click(cx.listener(move |view, _, _, cx| view.pin_history(seq, cx))),
                )
            })
            .child(
                Button::new("history-latest")
                    .small()
                    .ghost()
                    .label(tr("Latest"))
                    .on_click(cx.listener(move |view, _, _, cx| view.browse_history(newest, cx))),
            )
            .child(step(
                "history-newer",
                IconName::ChevronUp,
                tr("Newer message"),
                index.and_then(|i| i.checked_sub(1)),
            ))
            .child(step(
                "history-older",
                IconName::ChevronDown,
                tr("Older message"),
                index.map(|i| i + 1),
            ))
    }

    pub(super) fn history_reader(
        &self,
        theme: Palette,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = &self.comparison;
        let Some(current) = &state.current else {
            return div().into_any_element();
        };
        let pair = state.pair();
        let layout = state.layout.unwrap_or(if width >= 580. {
            Layout::Split
        } else {
            Layout::Unified
        });
        let payload = layout == Layout::Payload || pair.is_err();
        let mut toolbar = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .py_1p5()
            .child(
                segment_group(theme).children(
                    [
                        (Layout::Payload, "Payload"),
                        (Layout::Unified, tr("Diff")),
                        (Layout::Split, tr("Split")),
                    ]
                    .into_iter()
                    .map(|(mode, label)| {
                        let active = if payload {
                            mode == Layout::Payload
                        } else {
                            layout == mode
                        };
                        segment(theme, ("history-layout", mode as usize), label, active)
                            .disabled(mode != Layout::Payload && pair.is_err())
                            .tooltip(match mode {
                                Layout::Payload => tr("Read the selected payload"),
                                Layout::Unified => tr("Show changes inline"),
                                Layout::Split => tr("Compare side by side"),
                            })
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.comparison.layout = Some(mode);
                                if mode != Layout::Payload && view.comparison.result.is_none() {
                                    view.refresh_diff(cx);
                                } else {
                                    cx.notify();
                                }
                            }))
                    }),
                ),
            )
            .child(div().flex_1());
        if !payload {
            if state.raw || state.result.as_ref().is_some_and(|r| r.diff.mode == "JSON") {
                toolbar = toolbar.child(
                    segment(theme, "raw-diff", tr("RAW"), state.raw)
                        .tooltip(tr("Compare original text"))
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.comparison.raw = !view.comparison.raw;
                            view.refresh_diff(cx);
                        })),
                );
            }
            toolbar = toolbar.child(
                Button::new("swap")
                    .small()
                    .ghost()
                    .icon(Glyph::ArrowLeftRight)
                    .tooltip(tr("Reverse comparison"))
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.comparison.reversed = !view.comparison.reversed;
                        view.refresh_diff(cx);
                    })),
            );
        }
        let card = theme
            .surface()
            .bg(theme.input)
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden();
        let content = match pair {
            Ok((a, b)) if !payload => {
                let split = layout == Layout::Split;
                let title = |number: u64, color, count: Option<usize>, sign: &str| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .px_2()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(theme.badge(format!("#{number}"), color))
                        .when_some(count, |row, count| {
                            row.child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(color)
                                    .child(format!("{sign}{count}")),
                            )
                        })
                };
                let result = state.result.as_ref();
                let header = div()
                    .h(px(32.))
                    .flex_shrink_0()
                    .bg(theme.surface)
                    .flex()
                    .items_center()
                    .child(title(
                        a.number,
                        theme.error,
                        result.map(|r| r.diff.removed),
                        "−",
                    ))
                    .when(split, |bar| {
                        bar.child(div().w(px(1.)).h_full().bg(theme.border))
                    })
                    .when(!split, |bar| {
                        bar.child(theme.icon(IconName::ArrowRight, theme.muted).size(px(13.)))
                    })
                    .child(title(
                        b.number,
                        theme.success,
                        result.map(|r| r.diff.added),
                        "+",
                    ));
                let body = match result {
                    None => div()
                        .p_3()
                        .text_color(theme.secondary)
                        .child(tr("Comparing…"))
                        .into_any_element(),
                    Some(result) if result.diff.lines.is_empty() => div()
                        .flex()
                        .gap_2()
                        .p_3()
                        .items_center()
                        .child(theme.icon(IconName::Check, theme.success))
                        .child(tr("Identical payloads"))
                        .into_any_element(),
                    Some(result) => {
                        let rows = result.diff.clone();
                        let scroll = if split {
                            &result.split
                        } else {
                            &result.unified
                        };
                        list(scroll.clone(), move |index, _, _| {
                            if split {
                                rows.split_row(index, theme)
                            } else {
                                rows.lines[index].render(theme)
                            }
                        })
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .into_any_element()
                    }
                };
                card.debug_selector(|| "mqtt-diff".into())
                    .child(header)
                    .child(body)
            }
            _ => {
                let inspection = self
                    .monitor
                    .historical
                    .as_ref()
                    .or(self.monitor.detail.as_ref())
                    .filter(|item| item.message.sequence == current.sequence);
                let text = inspection
                    .and_then(|item| item.message.preview.as_deref())
                    .or(current.preview.as_deref());
                let content = if let Some(json) = inspection.and_then(|item| item.json.as_ref()) {
                    toolbar = toolbar.child(self.json_format_button(width, theme, cx));
                    self.json_preview(json, theme)
                } else {
                    match text {
                        Some("") => plain_preview(tr("Empty payload"), theme.muted),
                        Some(text) => plain_preview(text, theme.primary),
                        None => plain_preview(tr("Payload unavailable"), theme.muted),
                    }
                };
                card.debug_selector(|| "mqtt-history-payload".into())
                    .child(
                        div()
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .bg(theme.surface)
                            .child(theme.badge(format!("#{}", current.number), theme.accent))
                            .when_some(pair.err(), |row, reason| {
                                row.child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(theme.secondary)
                                        .child(reason),
                                )
                            })
                            .when(
                                inspection.is_some_and(|item| item.message.truncated),
                                |row| row.child(caption(theme, tr("PREVIEW"))),
                            ),
                    )
                    .child(
                        div()
                            .id(("history-payload", current.sequence as usize))
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(content),
                    )
            }
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(content)
            .into_any_element()
    }
}

impl Diff {
    // Pair each run of deletions with the corresponding insertions. Empty cells
    // preserve alignment when a block grows, shrinks or wraps on just one side.
    fn aligned_rows(lines: &[Line]) -> Vec<(Option<usize>, Option<usize>)> {
        let mut pairs = Vec::new();
        let mut cursor = 0;
        while cursor < lines.len() {
            if lines[cursor].tag == ChangeTag::Equal {
                pairs.push((Some(cursor), Some(cursor)));
                cursor += 1;
                continue;
            }
            let start = cursor;
            while cursor < lines.len() && lines[cursor].tag == ChangeTag::Delete {
                cursor += 1;
            }
            let middle = cursor;
            while cursor < lines.len() && lines[cursor].tag == ChangeTag::Insert {
                cursor += 1;
            }
            for offset in 0..(middle - start).max(cursor - middle) {
                pairs.push((
                    (start + offset < middle).then_some(start + offset),
                    (middle + offset < cursor).then_some(middle + offset),
                ));
            }
        }
        pairs
    }

    fn split_row(&self, index: usize, theme: Palette) -> AnyElement {
        let (old, new) = self.pairs[index];
        let cell = |i: Option<usize>, left: bool| {
            let cell = div()
                .flex_1()
                .min_w_0()
                .flex()
                .gap_1p5()
                .py(px(2.))
                .px_1p5();
            let Some(i) = i else {
                return cell.bg(theme.pane);
            };
            let line = &self.lines[i];
            let number = if left { line.old } else { line.new };
            let color = if left { theme.error } else { theme.success };
            let changed = line.tag != ChangeTag::Equal;
            cell.when(changed, |c| c.bg(Hsla::from(color).opacity(0.13)))
                .child(
                    div()
                        .w(px(27.))
                        .flex_shrink_0()
                        .text_right()
                        .text_size(px(10.))
                        .text_color(if changed { color } else { theme.muted })
                        .child(number.map(|n| (n + 1).to_string()).unwrap_or_default()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(theme.primary)
                        .child(line.text.clone()),
                )
        };
        div()
            .flex()
            .w_full()
            .font_family(PAYLOAD_FONT)
            .text_size(px(12.))
            .line_height(px(19.))
            .child(cell(old, true))
            .child(div().w(px(1.)).bg(theme.border))
            .child(cell(new, false))
            .into_any_element()
    }
}

impl Line {
    fn render(&self, theme: Palette) -> AnyElement {
        let (prefix, color) = match self.tag {
            ChangeTag::Delete => ("−", theme.error),
            ChangeTag::Insert => ("+", theme.success),
            ChangeTag::Equal => (" ", theme.secondary),
        };
        let number = |n: Option<usize>| n.map(|i| (i + 1).to_string()).unwrap_or_default();
        div()
            .font_family(PAYLOAD_FONT)
            .text_size(px(12.))
            .line_height(px(19.))
            .flex()
            .w_full()
            .py(px(1.))
            .pr_2()
            .gap_2()
            .when(self.tag != ChangeTag::Equal, |row| {
                row.bg(Hsla::from(color).opacity(0.12))
            })
            .child(
                div()
                    .text_color(theme.muted)
                    .flex_shrink_0()
                    .text_size(px(10.))
                    .child(format!("{:>5} {:>5}", number(self.old), number(self.new))),
            )
            .child(div().text_color(color).child(prefix))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(theme.primary)
                    .child(self.text.clone()),
            )
            .into_any_element()
    }
}

fn diff_payloads(a: &[u8], b: &[u8], raw: bool) -> Diff {
    let mut result = Diff {
        mode: tr("TEXT"),
        lines: vec![],
        pairs: vec![],
        added: 0,
        removed: 0,
    };
    if a == b {
        return result;
    }
    let (a, b, mode) = comparison_text(a, b, raw);
    result.mode = mode;
    let diff = TextDiff::configure()
        .timeout(Duration::from_millis(250))
        .diff_lines(&a, &b);
    for group in diff.grouped_ops(3) {
        if !result.lines.is_empty() {
            result.lines.push(Line {
                old: None,
                new: None,
                tag: ChangeTag::Equal,
                text: "⋯".into(),
            });
        }
        for op in &group {
            for change in diff.iter_changes(op) {
                match change.tag() {
                    ChangeTag::Delete => result.removed += 1,
                    ChangeTag::Insert => result.added += 1,
                    ChangeTag::Equal => (),
                }
                let line = change.value();
                let text = if let Some(line) = line.strip_suffix('\n') {
                    if mode == tr("TEXT") && (a.ends_with('\n') != b.ends_with('\n')) {
                        format!("{line}↵")
                    } else {
                        line.replace('\r', "␍")
                    }
                } else {
                    line.to_owned()
                };
                result.lines.push(Line {
                    old: change.old_index(),
                    new: change.new_index(),
                    tag: change.tag(),
                    text,
                });
            }
        }
    }
    result.pairs = Diff::aligned_rows(&result.lines);
    result
}

fn comparison_text(a: &[u8], b: &[u8], raw: bool) -> (String, String, &'static str) {
    // Bound the size of individual GPUI text runs and the diff's line index.
    let usable = |s: &str| {
        !s.contains('\0')
            && s.lines().take(65537).count() <= 65536
            && s.lines().all(|l| l.len() <= 8192)
    };
    let pretty = |s: &str| {
        let value: serde_json::Value = serde_json::from_str(s).ok()?;
        serde_json::to_string_pretty(&value)
            .ok()
            .filter(|s| usable(s))
    };
    if let (Ok(left), Ok(right)) = (std::str::from_utf8(a), std::str::from_utf8(b)) {
        if !raw
            && let (Some(x), Some(y)) = (pretty(left), pretty(right))
            && x != y
        {
            return (x, y, "JSON");
        }
        if usable(left) && usable(right) {
            return (left.to_owned(), right.to_owned(), tr("TEXT"));
        }
    }
    let hex = |bytes: &[u8]| {
        bytes
            .chunks(16)
            .map(|row| hex_string(row) + "\n")
            .collect::<String>()
    };
    (hex(a), hex(b), "BYTES")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(sequence: u64, topic_sequence: u64) -> mqtt_monitor::HistoryPreviewEntry {
        mqtt_monitor::HistoryPreviewEntry {
            message: mqtt_monitor::HistoryEntry {
                sequence,
                topic_sequence,
                received_at_ms: 0,
                payload_size: 11,
                qos: mqtt_monitor::QoS::AtLeastOnce,
                retained: false,
            },
            preview: Some("test".into()),
            payload_available: true,
        }
    }

    #[test]
    fn previous_means_same_topic_without_a_history_gap() {
        let history = HistoryPreview {
            visible_limit: 10,
            revision: 1,
            entries: vec![entry(12, 5), entry(9, 4), entry(3, 1)],
        };
        assert_eq!(previous_index(&history, 0), Some(1));
        assert_eq!(previous_index(&history, 1), None);
        assert_eq!(previous_index(&history, 2), None);
    }

    #[test]
    fn split_rows_align_unequal_blocks_and_preserve_context() {
        let diff = diff_payloads(b"head\na\nb\ntail\n", b"head\nc\ntail\n", false);
        assert_eq!(
            diff.pairs,
            [
                (Some(0), Some(0)),
                (Some(1), Some(3)),
                (Some(2), None),
                (Some(4), Some(4))
            ]
        );
        let insert = diff_payloads(b"", b"a\nb\n", false);
        assert_eq!(insert.pairs, [(None, Some(0)), (None, Some(1))]);
    }

    #[gpui_kit::test]
    fn comparison_renders_and_closes_on_topic_change(cx: &mut gpui_kit::TestAppContext) {
        use crate::preferences::{Preferences, StartupConnection};
        use gpui_kit::base::Root;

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
                view.message_history_open = true;
                view.comparison.previous = Some(Snapshot {
                    sequence: 4,
                    number: 1,
                    bytes: Some(Bytes::from_static(br#"{"temp":21}"#)),
                    preview: None,
                });
                view.comparison.current = Some(Snapshot {
                    sequence: 8,
                    number: 2,
                    bytes: Some(Bytes::from_static(br#"{"temp":22}"#)),
                    preview: None,
                });
                view.monitor.history = Some(HistoryPreview {
                    visible_limit: 10,
                    revision: 1,
                    entries: vec![entry(8, 2), entry(4, 1)],
                });
                view.refresh_diff(cx);
                view
            });
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.unwrap();
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.debug_bounds("mqtt-diff").expect("comparison shown");
        for selector in [
            "mqtt-segment-Split",
            "mqtt-segment-Payload",
            "mqtt-segment-Diff",
        ] {
            let mode = cx.debug_bounds(selector).unwrap();
            cx.simulate_click(mode.center(), Default::default());
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.debug_bounds("mqtt-history-message-8")
                .expect("history remains visible");
            cx.debug_bounds(if selector == "mqtt-segment-Payload" {
                "mqtt-history-payload"
            } else {
                "mqtt-diff"
            })
            .unwrap();
        }
        cx.simulate_resize(gpui_kit::size(px(2500.), px(840.)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let row = cx.debug_bounds("mqtt-history-message-8").unwrap();
        let diff = cx.debug_bounds("mqtt-diff").unwrap();
        assert!(
            row.right() <= diff.left(),
            "a wide inspector keeps history next to the diff"
        );
        let raw = cx.debug_bounds("mqtt-segment-RAW").unwrap();
        cx.simulate_click(raw.center(), Default::default());
        cx.run_until_parked();
        workspace.update(cx, |view, _| {
            assert_eq!(view.comparison.result.as_ref().unwrap().diff.mode, "TEXT");
            view.reset_message_history();
            assert!(view.comparison.selected().is_none());
        });
    }

    #[test]
    fn pin_overrides_the_previous_message_until_released() {
        let snapshot = |number| Snapshot {
            sequence: number * 3,
            number,
            bytes: Some(Bytes::from_static(b"payload")),
            preview: None,
        };
        let mut state = Comparison {
            previous: Some(snapshot(4)),
            current: Some(snapshot(5)),
            pinned: Some(snapshot(1)),
            ..Default::default()
        };
        let numbers = |state: &Comparison| state.pair().map(|(a, b)| (a.number, b.number));
        assert_eq!(numbers(&state), Ok((1, 5)));
        state.current = Some(snapshot(6));
        state.previous = Some(snapshot(5));
        assert_eq!(numbers(&state), Ok((1, 6)));
        state.pinned = None;
        assert_eq!(numbers(&state), Ok((5, 6)));
        state.reversed = true;
        assert_eq!(numbers(&state), Ok((6, 5)));
        state.previous.as_mut().unwrap().bytes = None;
        assert!(numbers(&state).is_err());
    }

    #[test]
    fn json_is_compared_by_field_and_raw_changes_are_preserved() {
        let a = br#"{"a":1,"b":2}"#;
        let b = br#"{"a":1,"b":3}"#;
        let diff = diff_payloads(a, b, false);
        assert_eq!((diff.mode, diff.removed, diff.added), ("JSON", 1, 1));
        assert_eq!(diff.lines[2].old, Some(2));
        assert_eq!(diff.lines[3].new, Some(2));
        assert_eq!(diff_payloads(a, b, true).mode, "TEXT");
        assert_eq!(diff_payloads(a, br#"{ "a":1, "b":2 }"#, false).removed, 1);
        assert!(diff_payloads(a, a, false).lines.is_empty());
    }
    #[test]
    fn binary_and_empty_messages_compare_without_preview_clipping() {
        let mut a = vec![0; 16384];
        let b = a.clone();
        a.push(0xff);
        let diff = diff_payloads(&a, &b, false);
        assert_eq!((diff.mode, diff.removed, diff.added), ("BYTES", 1, 0));
        assert_eq!(diff.lines.last().unwrap().text, "FF");
        assert_eq!(diff_payloads(b"", b"hello", false).added, 1);
        assert_eq!(diff_payloads(b"a", b"a\n", false).removed, 1);
    }
}
