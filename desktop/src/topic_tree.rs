use std::ops::Range;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{
    AnyElement, Context, FontWeight, HighlightStyle, Hsla, Rgba, ScrollStrategy, StyledText, div,
    prelude::*, px, uniform_list,
};
use gpui_component::{
    IconName,
    button::{Button, ButtonVariants},
    scroll::Scrollbar,
};
use mqtt_monitor::{ConnectionState, TopicOutlineRow};

use crate::monitor::state_name;
use crate::theme::Palette;
use crate::workspace::Workspace;
use crate::workspace_view::empty;
use crate::{CollapseTopic, ExpandTopic, NextTopic, PreviousTopic};

const WINDOW_BLOCK: u32 = 32;
pub const ACTIVITY_MS: u64 = 500;

impl Workspace {
    pub fn reset_topic_scroll(&self) {
        self.tree_scroll
            .scroll_to_item_strict(0, ScrollStrategy::Top);
    }

    pub fn reset_topic_search(&mut self) {
        self.monitor.restart_outline();
        self.reset_topic_scroll();
        self.refresh_monitor();
    }

    fn topic_row_height(&self) -> f32 {
        if self.preferences.compact_rows {
            35.4
        } else {
            37.5
        }
    }

    pub fn topic_window(&self) -> Range<u32> {
        let scroll = self.tree_scroll.0.borrow();
        visible_window(
            -f32::from(scroll.base_handle.offset().y),
            f32::from(scroll.base_handle.bounds().size.height),
            self.topic_row_height(),
        )
    }

    pub fn topic_tree(&self, theme: Palette, width: f32, cx: &mut Context<Self>) -> AnyElement {
        if self.monitor.outline.is_empty() {
            return self.empty_topic_tree(theme, cx);
        }
        let entity = cx.entity().downgrade();
        let list = uniform_list(
            "topic-tree",
            self.monitor.outline.len(),
            move |range, _, app| {
                entity
                    .update(app, |view, cx| {
                        // UniformList also requests one row to measure its height.
                        // Only the visible range should request more live data.
                        if range.len() > 1
                            && (view.monitor.live_row(range.start).is_none()
                                || view.monitor.live_row(range.end - 1).is_none())
                        {
                            view.refresh_monitor();
                        }
                        let now = activity_clock();
                        range
                            .map(|index| view.topic_row(index, theme, width, now, cx))
                            .collect()
                    })
                    .unwrap_or_default()
            },
        )
        .track_scroll(self.tree_scroll.clone());
        div()
            .id("topic-tree-focus")
            .track_focus(&self.tree_focus)
            .key_context("TopicTree")
            .on_action(cx.listener(|view, _: &PreviousTopic, window, cx| {
                view.walk_topic(1, false, window, cx)
            }))
            .on_action(
                cx.listener(|view, _: &NextTopic, window, cx| view.walk_topic(1, true, window, cx)),
            )
            .on_action(cx.listener(|view, _: &CollapseTopic, window, cx| {
                view.step_branch(false, window, cx)
            }))
            .on_action(
                cx.listener(|view, _: &ExpandTopic, window, cx| view.step_branch(true, window, cx)),
            )
            .relative()
            .size_full()
            .child(list.size_full())
            .child(Scrollbar::vertical(&self.tree_scroll))
            .into_any_element()
    }

    fn empty_topic_tree(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let (title, label) = if self.monitor.connection() == ConnectionState::Connected {
            if self.monitor.query.trim().is_empty() {
                (
                    "Waiting for messages",
                    "Topics appear when messages match your subscription.".into(),
                )
            } else {
                (
                    "No matches",
                    "Try changing the search words or scope.".into(),
                )
            }
        } else if self.monitor.active() {
            (
                state_name(self.monitor.connection()),
                "Waiting for the broker.".into(),
            )
        } else {
            (
                "Connect to a broker",
                format!(
                    "Connect to {} to start monitoring.",
                    self.preferences.broker().name
                ),
            )
        };
        div()
            .size_full()
            .child(empty(theme, IconName::Inbox, title, label))
            .when(!self.monitor.active(), |panel| {
                panel.child(
                    div().flex().justify_center().child(
                        Button::new("empty-connect")
                            .primary()
                            .label("Connect")
                            .on_click(cx.listener(|view, _, _, cx| view.connect(cx))),
                    ),
                )
            })
            .into_any_element()
    }

    fn topic_row(
        &self,
        index: usize,
        theme: Palette,
        width: f32,
        now: u64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entry = &self.monitor.outline[index];
        let live = self.monitor.live_row(index);
        let id = entry.id;
        let selected = self.tree_cursor == Some(id);
        let accent = Hsla::from(theme.accent);
        let indent = (entry.depth as f32 * 18.0).min((width - 195.0).max(0.0));
        let preview = live
            .filter(|_| self.preferences.show_previews)
            .and_then(|live| live.preview.as_deref());
        let background = if selected {
            accent.opacity(0.14)
        } else {
            gpui::transparent_black()
        };
        let activity =
            live.filter(|_| self.preferences.topic_activity && self.preferences.animations);
        let pulse = activity.map_or(0.0, |row| activity_opacity(row.activity_ms, now));

        div()
            .id(("topic-row", id as usize))
            .relative()
            .w_full()
            .h(px(self.topic_row_height()))
            .cursor_pointer()
            .bg(background)
            .when(!selected, |row| {
                row.hover(|style| style.bg(Hsla::from(theme.control).opacity(0.70)))
            })
            .when(pulse > 0.0, |row| {
                row.child(div().absolute().inset_0().bg(accent.opacity(pulse)))
            })
            .when(selected, |row| {
                row.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(2.5))
                        .bg(accent),
                )
            })
            .child(
                div()
                    .size_full()
                    .pl(px(10.0 + indent))
                    .pr(px(14.0))
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(disclosure(entry, theme))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .line_clamp(1)
                            .text_ellipsis()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.primary)
                            .child(row_text(entry, preview, selected, theme)),
                    )
                    .when_some(
                        live.filter(|_| self.preferences.show_counts),
                        |row, live| {
                            row.when(entry.has_children, |row| {
                                row.child(pill(
                                    live.topics.into(),
                                    "topic",
                                    "topics",
                                    theme.secondary,
                                ))
                            })
                            .child(pill(
                                live.messages,
                                "msg",
                                "msgs",
                                theme.accent,
                            ))
                        },
                    ),
            )
            .when(index + 1 < self.monitor.outline.len(), |row| {
                row.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .right_0()
                        .left(px(37.0 + indent))
                        .h(px(0.5))
                        .bg(theme.border),
                )
            })
            .on_click(
                cx.listener(move |view, _, window, cx| view.choose_topic(id, true, window, cx)),
            )
            .into_any_element()
    }
}

fn visible_window(offset: f32, viewport_height: f32, row_height: f32) -> Range<u32> {
    let first = (offset / row_height).floor().max(0.0) as u32;
    let visible = if viewport_height > 0.0 {
        (viewport_height / row_height).ceil() as u32 + 1
    } else {
        WINDOW_BLOCK
    };
    let start = first.saturating_sub(WINDOW_BLOCK) / WINDOW_BLOCK * WINDOW_BLOCK;
    let end = (first + visible + WINDOW_BLOCK).next_multiple_of(WINDOW_BLOCK);
    start..end
}

fn disclosure(entry: &TopicOutlineRow, theme: Palette) -> impl IntoElement {
    div()
        .size(px(18.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .when_else(
            entry.has_children,
            |cell| {
                cell.child(
                    theme
                        .icon(
                            if entry.expanded {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            },
                            theme.muted,
                        )
                        .size(px(13.0))
                        .opacity(0.72),
                )
            },
            |cell| {
                cell.child(
                    div()
                        .size(px(5.0))
                        .rounded_full()
                        .bg(Hsla::from(theme.accent).opacity(0.60)),
                )
            },
        )
}

fn row_text(
    entry: &TopicOutlineRow,
    preview: Option<&str>,
    selected: bool,
    theme: Palette,
) -> StyledText {
    let label = if entry.label.is_empty() {
        "(empty level)"
    } else {
        &entry.label
    };
    let Some(preview) = preview else {
        return StyledText::new(label.to_owned());
    };
    let label_end = label.len();
    let preview_start = label_end + " = ".len();
    let text = format!("{label} = {preview}");
    let end = text.len();
    StyledText::new(text).with_highlights([
        (
            label_end..preview_start,
            HighlightStyle {
                color: Some(theme.muted.into()),
                font_weight: Some(FontWeight::NORMAL),
                ..Default::default()
            },
        ),
        (
            preview_start..end,
            HighlightStyle {
                color: Some(
                    if selected {
                        theme.accent
                    } else {
                        theme.secondary
                    }
                    .into(),
                ),
                font_weight: Some(if selected {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                }),
                ..Default::default()
            },
        ),
    ])
}

fn pill(count: u64, singular: &str, plural: &str, color: Rgba) -> impl IntoElement {
    let color = Hsla::from(color);
    let value = match count {
        0..=999 => count.to_string(),
        1_000..=9_999 => format!("{:.1}k", count as f64 / 1_000.0),
        10_000..=999_999 => format!("{:.0}k", count as f64 / 1_000.0),
        _ => format!("{:.1}m", count as f64 / 1_000_000.0),
    };
    let suffix = if count == 1 { singular } else { plural };
    div()
        .h(px(19.0))
        .px(px(5.0))
        .flex()
        .items_center()
        .flex_shrink_0()
        .rounded(px(6.0))
        .border_1()
        .border_color(color.opacity(0.24))
        .bg(color.opacity(0.10))
        .text_size(px(10.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color.opacity(0.90))
        .child(format!("{value} {suffix}"))
}

pub fn activity_clock() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn activity_opacity(timestamp: u64, now: u64) -> f32 {
    if timestamp == 0 {
        return 0.0;
    }
    let remaining = ACTIVITY_MS.saturating_sub(now.saturating_sub(timestamp));
    (remaining as f32 / ACTIVITY_MS as f32).powi(2) * 0.16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_follows_scroll_beyond_the_old_page_limit() {
        let height = 37.5;
        let viewport = 560.0;
        let top = visible_window(0.0, viewport, height);
        let far = visible_window(1_105.0 * height, viewport, height);
        assert!(top.contains(&0) && top.contains(&14));
        assert!(far.contains(&1_105) && far.contains(&1_120));
        assert!(far.start > 1_000 && far.len() <= 128);
        assert_eq!(far, visible_window(1_106.0 * height, viewport, height));
    }
}
