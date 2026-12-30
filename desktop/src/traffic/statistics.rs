//! Sort an index once per frozen snapshot; paint and format only visible rows.
use super::*;
use gpui_kit::{
    MouseButton, MouseDownEvent, MouseMoveEvent, ScrollHandle, ScrollStrategy,
    UniformListScrollHandle,
    assets::IconName as Glyph,
    canvas,
    component::{
        menu::ContextMenuExt,
        plot::{Curve, shape::Line},
        scroll::Scrollbar,
        tooltip::Tooltip,
    },
    relative, uniform_list,
};
use std::{
    cell::{Cell, RefCell},
    cmp::Ordering,
    io::{self, Write},
    rc::Rc,
    sync::Weak,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Column {
    Topic,
    Rate,
    Bytes,
    Messages,
    Average,
    Share,
    Last,
}

const COLUMNS: [Column; 7] = [
    Column::Topic,
    Column::Rate,
    Column::Bytes,
    Column::Messages,
    Column::Average,
    Column::Share,
    Column::Last,
];
const WIDTHS: [f32; 7] = [235., 118., 108., 100., 99., 110., 110.];

fn average(s: &TrafficStats) -> f64 {
    s.bytes as f64 / s.messages.max(1) as f64
}

impl Column {
    fn title(self) -> &'static str {
        match self {
            Self::Topic => "Topic",
            Self::Rate => t("Msg/s", "Ber./s"),
            Self::Bytes => "Payload/s",
            Self::Messages => t("Messages", "Berichten"),
            Self::Average => t("Avg size", "Gem. grootte"),
            Self::Share => t("Share", "Aandeel"),
            Self::Last => t("Last active", "Laatst actief"),
        }
    }

    fn compare(self, l: &TrafficRow, r: &TrafficRow) -> Ordering {
        let (a, b) = (&l.stats, &r.stats);
        match self {
            Self::Topic => l.path.cmp(&r.path),
            Self::Rate => a.rate.total_cmp(&b.rate),
            Self::Bytes => a.throughput.total_cmp(&b.throughput),
            Self::Messages | Self::Share => a.messages.cmp(&b.messages),
            Self::Average => average(a).total_cmp(&average(b)),
            Self::Last => a.last_ms.cmp(&b.last_ms),
        }
    }
}

struct Index {
    source: Weak<TrafficSnapshot>,
    rows: Arc<[usize]>,
}

pub(super) struct StatisticsState {
    column: Column,
    descending: bool,
    index: RefCell<Option<Index>>,
    widths: [f32; 7],
    auto_topic: bool,
    drag: Option<(usize, f32, f32)>,
    scroll: UniformListScrollHandle,
    horizontal: ScrollHandle,
}

impl Default for StatisticsState {
    fn default() -> Self {
        Self {
            column: Column::Messages,
            descending: true,
            index: RefCell::default(),
            widths: WIDTHS,
            auto_topic: true,
            drag: None,
            scroll: Default::default(),
            horizontal: ScrollHandle::new(),
        }
    }
}

impl StatisticsState {
    fn order(&self, data: &Arc<TrafficSnapshot>) -> Arc<[usize]> {
        if let Some(index) = &*self.index.borrow()
            && index.source.as_ptr() == Arc::as_ptr(data)
        {
            return index.rows.clone();
        }
        let mut order: Vec<usize> = (0..data.rows.len()).collect();
        order.sort_unstable_by(|&i, &j| {
            let (l, r) = (&data.rows[i], &data.rows[j]);
            let cmp = self.column.compare(l, r);
            (if self.descending { cmp.reverse() } else { cmp }).then_with(|| l.path.cmp(&r.path))
        });
        let rows: Arc<[usize]> = order.into();
        self.index.replace(Some(Index {
            source: Arc::downgrade(data),
            rows: rows.clone(),
        }));
        rows
    }

    fn sort(&mut self, column: Column) {
        self.descending = if self.column == column {
            !self.descending
        } else {
            column != Column::Topic
        };
        self.column = column;
        self.index.take();
        self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
    }

    fn column(&self, col: Column) -> gpui_kit::Div {
        div()
            .w(px(self.widths[col as usize]))
            .flex_shrink_0()
            .flex()
            .min_w_0()
            .items_center()
            .when(col == Column::Topic && self.auto_topic, |d| d.flex_grow(1.))
            .when(col != Column::Topic, |d| d.justify_end())
    }
}

impl Workspace {
    pub(super) fn traffic_statistics(
        &self,
        theme: Palette,
        _: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = &self.traffic.statistics;
        let data = self.traffic.data.clone();
        let indices = state.order(&data);
        let width = state.widths.iter().sum::<f32>();
        let owner = cx.entity().downgrade();
        let list = uniform_list("traffic-table", indices.len(), move |range, _, app| {
            owner
                .update(app, |view, cx| {
                    range
                        .map(|i| view.traffic_record(&data, &data.rows[indices[i]], theme, cx))
                        .collect()
                })
                .unwrap_or_default()
        })
        .track_scroll(&state.scroll);
        let header = div()
            .flex()
            .items_center()
            .h(px(30.))
            .bg(theme.pane)
            .border_b_1()
            .border_color(theme.border)
            .flex_shrink_0()
            .children(COLUMNS.map(|column| {
                let active = state.column == column;
                let id = column as usize;
                let color = if active {
                    theme.accent
                } else {
                    theme.secondary
                };
                let measured = Rc::new(Cell::new(state.widths[id]));
                let width = measured.clone();
                state
                    .column(column)
                    .h_full()
                    .relative()
                    .child(
                        div()
                            .id(("traffic-sort", id))
                            .debug_selector(move || format!("traffic-sort-{id}"))
                            .h_full()
                            .flex_1()
                            .min_w_0()
                            .px_2()
                            .flex()
                            .items_center()
                            .gap_1()
                            .cursor_pointer()
                            .hover(move |d| d.bg(theme.control))
                            .text_color(color)
                            .when(column != Column::Topic, |d| d.justify_end())
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(div().truncate().child(column.title()))
                            .when(active, |d| {
                                d.child(
                                    theme
                                        .icon(
                                            if state.descending {
                                                Glyph::ArrowDown
                                            } else {
                                                Glyph::ArrowUp
                                            },
                                            color,
                                        )
                                        .size(px(12.)),
                                )
                            })
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.traffic.statistics.sort(column);
                                cx.notify();
                            })),
                    )
                    .child(
                        canvas(
                            move |bounds, _, _| width.set(bounds.size.width.as_f32()),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        div()
                            .id(("traffic-width", id))
                            .debug_selector(move || format!("traffic-width-{id}"))
                            .absolute()
                            .right_0()
                            .w(px(6.))
                            .h_full()
                            .cursor_col_resize()
                            .flex()
                            .justify_center()
                            .items_center()
                            .hover(move |d| d.bg(theme.selected))
                            .child(div().w(px(1.)).h(px(14.)).bg(theme.border))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |view, e: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    view.traffic.statistics.drag =
                                        Some((id, e.position.x.as_f32(), measured.get()));
                                }),
                            ),
                    )
            }));
        let count = self.traffic.data.rows.len();
        div()
            .size_full()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(
                div()
                    .h(px(34.))
                    .flex_shrink_0()
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(12.))
                    .text_color(theme.secondary)
                    .child(format!(
                        "{count} {}",
                        if count == 1 { "topic" } else { "topics" }
                    ))
                    .child(
                        Button::new("traffic-export-csv")
                            .ghost()
                            .small()
                            .icon(Glyph::Download)
                            .label(t("Export CSV", "CSV exporteren"))
                            .on_click(cx.listener(|view, _, _, cx| view.export_traffic_csv(cx))),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .relative()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .on_mouse_move(cx.listener(|view, e: &MouseMoveEvent, _, cx| {
                        let table = &mut view.traffic.statistics;
                        if let Some((id, x, width)) = table.drag {
                            if e.pressed_button != Some(MouseButton::Left) {
                                table.drag = None;
                                return;
                            }
                            let min = if id == 0 { 128. } else { 84. };
                            table.widths[id] =
                                (width + e.position.x.as_f32() - x).clamp(min, 1200.);
                            if id == 0 {
                                table.auto_topic = false;
                            }
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|view, _, _, _| view.traffic.statistics.drag = None),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|view, _, _, _| view.traffic.statistics.drag = None),
                    )
                    .child(
                        div()
                            .id("traffic-horizontal")
                            .size_full()
                            .overflow_x_scroll()
                            .track_scroll(&state.horizontal)
                            .child(
                                div()
                                    .w_full()
                                    .min_w(px(width))
                                    .h_full()
                                    .flex()
                                    .flex_col()
                                    .child(header)
                                    .child(
                                        div().relative().flex_1().min_h_0().child(list.size_full()),
                                    ),
                            ),
                    )
                    .child(Scrollbar::vertical(&state.scroll))
                    .child(Scrollbar::horizontal(&state.horizontal)),
            )
            .into_any_element()
    }

    fn traffic_record(
        &self,
        data: &TrafficSnapshot,
        row: &TrafficRow,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path = row.path.to_string();
        let selected = self.traffic.selected.as_deref() == Some(&path);
        let state = &self.traffic.statistics;
        let stats = &row.stats;
        let share = stats.messages as f64 / data.total.messages.max(1) as f64;
        let label = path.clone();
        let menu = self.traffic_menu(path.clone(), cx);
        let spark = row.spark;
        div()
            .id(("traffic-record", row.id as usize))
            .debug_selector(|| format!("traffic-record-{}", row.id))
            .h(px(33.))
            .w_full()
            .flex()
            .items_center()
            .border_b_1()
            .border_color(Hsla::from(theme.border).opacity(0.55))
            .text_size(px(12.))
            .cursor_pointer()
            .when(selected, |d| d.bg(theme.selected))
            .when(!selected, |d| d.hover(move |d| d.bg(theme.control)))
            .child(
                state
                    .column(Column::Topic)
                    .px_2()
                    .gap_2()
                    .child(div().flex_shrink_0().size(px(5.)).rounded_full().bg(
                        if stats.active > 0 {
                            theme.success
                        } else {
                            theme.tertiary
                        },
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(if selected {
                                theme.accent
                            } else {
                                theme.primary
                            })
                            .child(label.clone()),
                    ),
            )
            .child(
                state
                    .column(Column::Rate)
                    .px_2()
                    .gap_1p5()
                    .child(
                        canvas(
                            |b, _, _| b,
                            move |_, b, window, _| {
                                let peak =
                                    spark.iter().copied().max().unwrap_or_default().max(1) as f32;
                                let h = b.size.height.as_f32() - 2.;
                                let w = b.size.width.as_f32();
                                let line = spark.iter().enumerate().map(|(i, &n)| {
                                    (w * i as f32 / 11., 1. + h * (1. - n as f32 / peak))
                                });
                                Line::new()
                                    .data(line)
                                    .curve(Curve::Linear)
                                    .x(|p: &(f32, f32)| Some(p.0))
                                    .y(|p| Some(p.1))
                                    .stroke(theme.accent)
                                    .stroke_width(px(1.3))
                                    .paint(&b, window);
                            },
                        )
                        .h(px(16.))
                        .min_w_0()
                        .flex_1()
                        .max_w(px(44.)),
                    )
                    .child(div().truncate().child(format!("{:.2}", stats.rate))),
            )
            .child(
                state.column(Column::Bytes).px_2().child(
                    div()
                        .truncate()
                        .child(format!("{}/s", bytes(stats.throughput))),
                ),
            )
            .child(
                state
                    .column(Column::Messages)
                    .px_2()
                    .child(div().truncate().child(stats.messages.to_string())),
            )
            .child(
                state
                    .column(Column::Average)
                    .px_2()
                    .child(div().truncate().child(bytes(average(stats)))),
            )
            .child(
                state
                    .column(Column::Share)
                    .px_2()
                    .gap_1p5()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .max_w(px(54.))
                            .h(px(4.))
                            .rounded_full()
                            .bg(theme.control)
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .bg(theme.accent)
                                    .w(relative(share.clamp(0., 1.) as f32)),
                            ),
                    )
                    .child(format!("{:.1}%", share * 100.)),
            )
            .child(
                state
                    .column(Column::Last)
                    .px_2()
                    .text_color(theme.secondary)
                    .child(div().truncate().child(if stats.last_ms > 0 {
                        age(data.end_ms, stats.last_ms)
                    } else {
                        "—".to_string()
                    })),
            )
            .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
            .on_click(cx.listener(move |view, _, _, cx| view.traffic_select(path.clone(), cx)))
            .context_menu(menu)
            .into_any_element()
    }

    fn export_traffic_csv(&self, cx: &mut Context<Self>) {
        let dirs = directories::UserDirs::new();
        let directory = dirs
            .as_ref()
            .map(|d| d.document_dir().unwrap_or_else(|| d.home_dir()))
            .unwrap_or_else(|| std::path::Path::new("."));
        let chosen = cx.prompt_for_new_path(directory, Some("MQTT Traffic.csv"));
        let data = self.traffic.data.clone();
        let rows = self.traffic.statistics.order(&data);
        let executor = cx.background_executor().clone();
        let success = t("Traffic exported.", "Verkeer geëxporteerd.");
        cx.spawn(async move |this, cx| {
            let Ok(result) = chosen.await else { return };
            let result = match result {
                Ok(Some(path)) => executor
                    .spawn(async move {
                        let directory = path.parent().unwrap_or_else(|| std::path::Path::new("."));
                        let mut staged = tempfile::NamedTempFile::new_in(directory)?;
                        {
                            let mut writer = io::BufWriter::new(staged.as_file_mut());
                            export(&mut writer, &data, &rows)?;
                            writer.flush()?;
                        }
                        staged
                            .persist(path)
                            .map(|_| ())
                            .map_err(|error| error.error)
                    })
                    .await
                    .map_err(|e| e.to_string()),
                Ok(None) => return,
                Err(err) => Err(err.to_string()),
            };
            let _ = this.update(cx, |view, cx| match result {
                Ok(()) => view.report(success.into(), false, cx),
                Err(message) => view.report(message, true, cx),
            });
        })
        .detach();
    }
}

fn export(out: &mut impl Write, data: &TrafficSnapshot, order: &[usize]) -> io::Result<()> {
    write!(
        out,
        "topic,msg_per_s,payload_bytes_per_s,messages,average_payload_bytes,share_percent,last_active_unix_ms,payload_bytes,start_unix_ms,end_unix_ms\r\n"
    )?;
    for &i in order {
        let r = &data.rows[i];
        let s = &r.stats;
        // A broker can publish untrusted names, including spreadsheet formulas.
        let guard = if r.path.trim_start().starts_with(['=', '+', '-', '@'])
            || r.path.starts_with(['\t', '\n', '\r'])
        {
            "'"
        } else {
            ""
        };
        write!(
            out,
            "\"{}{}\",{},{},{},{:.3},{:.5},{},{},{},{}\r\n",
            guard,
            r.path.replace('"', "\"\""),
            s.rate,
            s.throughput,
            s.messages,
            average(s),
            100. * s.messages as f64 / data.total.messages.max(1) as f64,
            s.last_ms,
            s.bytes,
            data.start_ms,
            data.end_ms
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_sort_and_export_match_the_snapshot() {
        let mut data = TrafficSnapshot::default();
        for (path, messages) in [("β", 2), ("alpha", 2), ("=1,\"x\"", 3)] {
            let row = TrafficRow {
                path: path.into(),
                stats: TrafficStats {
                    messages,
                    ..Default::default()
                },
                ..Default::default()
            };
            data.total.messages += messages;
            data.rows.push(row);
        }
        let data = Arc::new(data);
        let mut state = StatisticsState::default();
        let first = state.order(&data);
        assert_eq!(&*first, &[2, 1, 0]);
        assert!(Arc::ptr_eq(&first, &state.order(&data)));
        state.sort(Column::Messages);
        let sorted = state.order(&data);
        assert_eq!(&*sorted, &[1, 0, 2]);
        let mut csv = Vec::new();
        export(&mut csv, &data, &sorted).unwrap();
        let text = String::from_utf8(csv).unwrap();
        assert_eq!(text.lines().count(), 4);
        assert!(
            text.lines()
                .last()
                .unwrap()
                .starts_with("\"'=1,\"\"x\"\"\"")
        );
    }
}
