use crate::i18n::tr;
use std::f32::consts::FRAC_PI_2;
use std::ops::Range;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::component::{
    IconName, Sizable,
    button::{Button, ButtonVariants},
    list::ListItem,
    scroll::Scrollbar,
    tag::Tag,
};
use gpui_kit::{
    AnyElement, Context, FontWeight, HighlightStyle, Hsla, Rgba, ScrollStrategy, StyledText,
    Window, div, prelude::*, px, radians, uniform_list,
};
use mqtt_monitor::{ConnectionState, TopicOutlineRow};

use crate::monitor::state_name;
use crate::theme::Palette;
use crate::workspace::Workspace;
use crate::workspace_view::empty;
use crate::{CollapseTopic, ExpandTopic, NextTopic, PreviousTopic};

const WINDOW_BLOCK: u32 = 32;
const ROW_INSET_Y: f32 = 2.0;
const ACTIVITY_PEAK: f32 = 0.28;
const DISCLOSURE_DURATION: Duration = Duration::from_millis(150);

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
        if cfg!(target_os = "ios") {
            44.0
        } else if self.preferences.compact_rows {
            24.0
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
            move |range, window, app| {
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
                        let pulse_time = view.preferences.topic_activity.then(activity_clock);
                        let pulse_duration = view.preferences.topic_pulse.millis();
                        let now = Instant::now();
                        let mut moving = false;
                        let rows = range
                            .map(|index| {
                                let entry = &view.monitor.outline[index];
                                let pulse = pulse_time.zip(view.monitor.live_row(index)).map_or(
                                    0.0,
                                    |(now, row)| {
                                        activity_opacity(row.activity_ms, now, pulse_duration)
                                    },
                                );
                                let target = if entry.expanded { FRAC_PI_2 } else { 0.0 };
                                let (angle, rotating) =
                                    if entry.has_children && view.preferences.animations {
                                        branch_angle(window, entry.id, target, now)
                                    } else {
                                        (target, false)
                                    };
                                moving |= pulse > 0.0 || rotating;
                                view.topic_row(index, theme, width, pulse, angle, cx)
                            })
                            .collect();
                        if moving {
                            window.request_animation_frame();
                        }
                        rows
                    })
                    .unwrap_or_default()
            },
        )
        .track_scroll(&self.tree_scroll);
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
                let subscriptions = self.preferences.broker().subscriptions();
                match subscriptions.as_ref() {
                    [] => (
                        tr("No subscriptions"),
                        tr("Add a topic filter in the broker settings.").into(),
                    ),
                    [subscription] => (
                        tr("No topics yet"),
                        crate::i18n::localized!(
                            "Subscribed to {}.",
                            "Geabonneerd op {}.",
                            subscription.filter
                        ),
                    ),
                    many => (
                        tr("No topics yet"),
                        crate::i18n::localized!(
                            "Subscribed to {} topic filters.",
                            "Geabonneerd op {} topicfilters.",
                            many.len()
                        ),
                    ),
                }
            } else {
                (
                    tr("No matches"),
                    tr("Try changing the search words or scope.").into(),
                )
            }
        } else if self.monitor.active() {
            (
                state_name(self.monitor.connection()),
                tr("Waiting for the broker.").into(),
            )
        } else {
            (
                tr("Connect to a broker"),
                crate::i18n::localized!(
                    "Connect to {} to start monitoring.",
                    "Verbind met {} om te beginnen.",
                    self.preferences.broker().name
                ),
            )
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(empty(theme, IconName::FolderOpen, title, label))
            .when(!self.monitor.active(), |panel| {
                panel.child(
                    div().flex().justify_center().child(
                        Button::new("empty-connect")
                            .small()
                            .primary()
                            .label(tr("Connect"))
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
        pulse: f32,
        angle: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entry = &self.monitor.outline[index];
        let live = self.monitor.live_row(index);
        let id = entry.id;
        let selected = self.tree_cursor == Some(id);
        let row_height = self.topic_row_height();
        let item_height = px(row_height - 2.0 * ROW_INSET_Y);
        let radius = px(6.0);
        let accent = Hsla::from(theme.accent);
        let indent = (entry.depth as f32 * 18.0).min((width - 195.0).max(0.0));
        let preview = live
            .filter(|_| self.preferences.show_previews)
            .and_then(|live| live.preview.as_deref());
        let row = ListItem::new(("topic-row", id as usize))
            .debug_selector(|| format!("mqtt-topic-row-{id}"))
            .accessibility_label(if entry.label.is_empty() {
                tr("Empty topic level").into()
            } else {
                entry.label.clone()
            })
            .selected(selected && self.preferences.highlight_selection)
            .w_full()
            .h(item_height)
            .p_0()
            .rounded(radius)
            .overflow_hidden()
            .cursor_pointer()
            .when(pulse > 0.0, |row| {
                row.child(
                    div()
                        .debug_selector(|| format!("mqtt-topic-pulse-{id}"))
                        .absolute()
                        .inset_0()
                        .rounded(radius)
                        .bg(accent.opacity(pulse)),
                )
            })
            .when(selected, |row| {
                row.child(
                    div()
                        .debug_selector(|| format!("mqtt-topic-selection-{id}"))
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(2.5))
                        .rounded_full()
                        .bg(accent),
                )
            })
            .child(
                // ListItem sizes the pulse's parent to its content, which otherwise
                // only spans the text line even when the row is taller.
                div()
                    .w_full()
                    .h(item_height)
                    .pl(px(8.0 + indent))
                    .pr(px(8.0))
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(disclosure(
                        entry.has_children,
                        live.is_some_and(|row| row.preview.is_some()),
                        angle,
                        theme,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .line_clamp(1)
                            .text_ellipsis()
                            .text_size(px(13.0))
                            .font_weight(if entry.label.is_empty() {
                                FontWeight::NORMAL
                            } else if selected || entry.has_children {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(if entry.label.is_empty() {
                                theme.muted
                            } else {
                                theme.primary
                            })
                            .child(row_text(entry, preview, selected, theme)),
                    )
                    .when_some(
                        live.filter(|_| self.preferences.show_counts),
                        |row, live| {
                            row.when(entry.has_children && width >= 295.0, |row| {
                                row.child(pill(
                                    live.topics.into(),
                                    "topic",
                                    "topics",
                                    theme.secondary,
                                ))
                            })
                            .child(pill(
                                live.messages,
                                tr("msg"),
                                tr("msgs"),
                                if selected || pulse > 0.0 {
                                    theme.accent
                                } else {
                                    theme.secondary
                                },
                            ))
                        },
                    ),
            )
            .on_click(
                cx.listener(move |view, _, window, cx| view.choose_topic(id, true, window, cx)),
            );
        div()
            .w_full()
            .h(px(row_height))
            .px_2()
            .py(px(ROW_INSET_Y))
            .child(row)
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

fn disclosure(
    has_children: bool,
    has_preview: bool,
    angle: f32,
    theme: Palette,
) -> impl IntoElement {
    div()
        .size(px(18.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .when_else(
            has_children,
            |cell| {
                cell.child(
                    theme
                        .icon(IconName::ChevronRight, theme.tertiary)
                        .size(px(15.0))
                        .rotate(radians(angle)),
                )
            },
            |cell| {
                cell.child(div().size(px(5.0)).rounded_full().bg(if has_preview {
                    Hsla::from(theme.accent).opacity(0.60)
                } else {
                    theme.muted.into()
                }))
            },
        )
}

struct BranchMotion {
    from: f32,
    target: f32,
    started: Instant,
}

impl BranchMotion {
    fn new(angle: f32, now: Instant) -> Self {
        Self {
            from: angle,
            target: angle,
            started: now,
        }
    }

    fn retarget(&mut self, target: f32, now: Instant) {
        if self.target != target {
            self.from = self.sample(now).0;
            self.target = target;
            self.started = now;
        }
    }

    fn sample(&self, now: Instant) -> (f32, bool) {
        let elapsed = now.duration_since(self.started);
        if elapsed >= DISCLOSURE_DURATION || self.from == self.target {
            return (self.target, false);
        }
        let progress = elapsed.as_secs_f32() / DISCLOSURE_DURATION.as_secs_f32();
        let eased = 1.0 - (1.0 - progress).powi(3);
        (self.from + (self.target - self.from) * eased, true)
    }
}

fn branch_angle(window: &mut Window, id: u32, target: f32, now: Instant) -> (f32, bool) {
    // Element state is scoped to the rows GPUI renders, so scrolling never animates unseen branches.
    window.with_global_id(("topic-disclosure", id as usize).into(), |key, window| {
        window.with_element_state(key, |previous: Option<BranchMotion>, _| {
            let mut motion = previous.unwrap_or_else(|| BranchMotion::new(target, now));
            motion.retarget(target, now);
            (motion.sample(now), motion)
        })
    })
}

pub(crate) fn level_label(level: &str) -> &str {
    if level.is_empty() { "/" } else { level }
}

fn row_text(
    entry: &TopicOutlineRow,
    preview: Option<&str>,
    selected: bool,
    theme: Palette,
) -> StyledText {
    let label = level_label(&entry.label);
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
    Tag::custom(
        color.opacity(0.085),
        color.opacity(0.90),
        gpui_kit::transparent_black(),
    )
    .small()
    .h(px(18.0))
    .px(px(6.0))
    .flex_shrink_0()
    .rounded(px(5.0))
    .text_size(px(10.5))
    .font_weight(FontWeight::SEMIBOLD)
    .child(format!("{value} {suffix}"))
}

fn activity_clock() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn activity_opacity(timestamp: u64, now: u64, duration_ms: u64) -> f32 {
    if timestamp == 0 {
        return 0.0;
    }
    let remaining = duration_ms.saturating_sub(now.saturating_sub(timestamp));
    (remaining as f32 / duration_ms as f32).powi(2) * ACTIVITY_PEAK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn activity_and_selection_span_the_row_after_density_changes(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use crate::preferences::{Preferences, StartupConnection};
        use gpui_kit::{AppContext, Entity, Render};

        // Hold the pulse at its peak so the test is independent of the wall clock.
        struct ActiveRow(Entity<Workspace>);
        impl Render for ActiveRow {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                self.0.update(cx, |view, cx| {
                    let theme = Palette::new(
                        true,
                        view.preferences.accent_color,
                        view.preferences.theme_preset,
                    );
                    div().w(px(360.)).line_height(px(19.)).child(view.topic_row(
                        0,
                        theme,
                        360.,
                        ACTIVITY_PEAK,
                        0.,
                        cx,
                    ))
                })
            }
        }

        cx.update(gpui_kit::init);
        let (row, cx) = cx.add_window_view(|window, cx| {
            ActiveRow(cx.new(|cx| {
                let preferences = Preferences {
                    startup_connection: StartupConnection::Disconnected,
                    ..Default::default()
                };
                let mut view = Workspace::from_preferences(window, cx, None, preferences, None);
                view.tree_cursor = Some(1);
                view.monitor.outline = std::sync::Arc::from([TopicOutlineRow {
                    id: 1,
                    depth: 0,
                    label: "logs".into(),
                    expanded: false,
                    has_children: false,
                }]);
                view
            }))
        });
        for compact in [false, true, false] {
            row.update(cx, |row, cx| {
                row.0
                    .update(cx, |view, _| view.preferences.compact_rows = compact);
                cx.notify();
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let bounds = cx.debug_bounds("mqtt-topic-row-1").unwrap();
            let pulse = cx.debug_bounds("mqtt-topic-pulse-1").unwrap();
            assert_eq!(pulse, bounds, "compact = {compact}");
            let marker = cx.debug_bounds("mqtt-topic-selection-1").unwrap();
            assert_eq!(marker.origin, bounds.origin, "compact = {compact}");
            assert_eq!(marker.bottom(), bounds.bottom(), "compact = {compact}");
        }
    }

    #[test]
    fn disclosure_reverses_without_jumping_to_an_endpoint() {
        let start = Instant::now();
        let mut motion = BranchMotion::new(0.0, start);
        motion.retarget(FRAC_PI_2, start);
        let middle = start + DISCLOSURE_DURATION / 2;
        let (angle, moving) = motion.sample(middle);
        assert!(moving && angle > 0.0 && angle < FRAC_PI_2);
        motion.retarget(0.0, middle);
        assert_eq!(motion.sample(middle), (angle, true));
        assert_eq!(motion.sample(middle + DISCLOSURE_DURATION), (0.0, false));
    }

    #[test]
    fn topic_activity_restarts_at_peak_and_fades_away() {
        let received = 10_000;
        use crate::preferences::TopicPulse;

        for pulse in [
            TopicPulse::Brief,
            TopicPulse::Standard,
            TopicPulse::Extended,
        ] {
            let duration = pulse.millis();
            assert_eq!(activity_opacity(0, received, duration), 0.0);
            assert_eq!(
                activity_opacity(received, received, duration),
                ACTIVITY_PEAK
            );
            assert!(
                activity_opacity(received, received + duration / 3, duration)
                    > activity_opacity(received, received + 2 * duration / 3, duration)
            );
            assert_eq!(
                activity_opacity(received, received + duration, duration),
                0.0
            );
            let next = received + 300;
            assert_eq!(activity_opacity(next, next, duration), ACTIVITY_PEAK);
        }
    }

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
