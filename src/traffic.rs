//! Traffic analysis uses payload lengths and topic IDs, never a second payload history.
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{QoS, Subscription};

/// Times are Unix milliseconds. Rates use the last five seconds of the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrafficQuery {
    pub window_secs: u32,
    pub end_ms: Option<u64>,
    pub search: String,
    pub exclude: String,
    pub subscription: String,
    pub focus: Option<String>,
    pub selected: Option<String>,
    pub qos: Option<u8>,
    pub retained: Option<bool>,
    pub min_rate: Option<f64>,
    pub max_rate: Option<f64>,
    pub min_size: u64,
    pub active: Option<bool>,
    /// Keep the most frequently observed topics. Zero includes all matches.
    pub top: usize,
}

#[derive(Clone, Debug, Default)]
pub struct TrafficSnapshot {
    pub rows: Vec<TrafficRow>,
    pub total: TrafficStats,
    pub series: Vec<TrafficPoint>,
    pub selected_series: Vec<TrafficPoint>,
    pub start_ms: u64,
    pub end_ms: u64,
    /// Some requested history was outside the time or memory budget.
    pub truncated: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TrafficRow {
    pub id: u32,
    pub path: Arc<str>,
    pub stats: TrafficStats,
    pub spark: [u32; 12],
    pub last_sequence: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TrafficStats {
    pub messages: u64,
    pub bytes: u64,
    pub rate: f64,
    pub throughput: f64,
    pub min_size: u64,
    pub max_size: u64,
    pub first_ms: u64,
    pub last_ms: u64,
    pub qos: [u64; 3],
    pub retained: u64,
    pub topics: u32,
    pub active: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TrafficPoint {
    pub time_ms: u64,
    pub rate: f64,
    pub throughput: f64,
    pub active: u32,
    pub average: f64,
}

impl TrafficStats {
    /// Combine disjoint sets of topics from the same time range.
    pub fn merge(&mut self, other: &Self) {
        if other.messages != 0 {
            self.min_size = if self.messages == 0 {
                other.min_size
            } else {
                self.min_size.min(other.min_size)
            };
            self.first_ms = if self.messages == 0 {
                other.first_ms
            } else {
                self.first_ms.min(other.first_ms)
            };
            self.max_size = self.max_size.max(other.max_size);
            self.last_ms = self.last_ms.max(other.last_ms);
        }
        self.messages += other.messages;
        self.bytes += other.bytes;
        self.rate += other.rate;
        self.throughput += other.throughput;
        for (sum, count) in self.qos.iter_mut().zip(other.qos) {
            *sum += count;
        }
        self.retained += other.retained;
        self.topics += other.topics;
        self.active += other.active;
    }
}

// TopicStore bounds IDs below 2^17. A block holds up to four seconds of data,
// so the timestamp delta fits in twelve bits, leaving three for QoS + retain.
// A broker packet is at most 8 MiB. Its payload size leaves one byte for
// extra identical publications arriving in the same millisecond. Eight bytes
// per run retain one hour at 2,000 msg/s under a 64 MiB sample budget.
pub(crate) const ID_BITS: u32 = 17;
const SIZE_MASK: u32 = (1 << 24) - 1;
const _: () = assert!(crate::session::MAX_PACKET_SIZE <= SIZE_MASK);
const ID_MASK: u32 = (1 << ID_BITS) - 1;
const MS_MASK: u32 = (1 << 12) - 1;
const BLOCK_LEN: usize = 4096;
const MAX_ENTRIES: usize = 8 * 1024 * 1024;
const MAX_RETENTION: u32 = 3600;

#[derive(Clone, Copy)]
struct Sample {
    metadata: u32,
    payload: u32,
}

impl Sample {
    fn new(id: u32, delta: u32, size: usize, qos: QoS, retained: bool) -> Self {
        debug_assert!(id <= ID_MASK && delta <= MS_MASK && size <= SIZE_MASK as usize);
        Self {
            metadata: id | (delta << ID_BITS) | ((qos as u32) << 29) | ((retained as u32) << 31),
            payload: size as u32,
        }
    }

    fn size(self) -> u64 {
        (self.payload & SIZE_MASK) as u64
    }
    fn count(self) -> u32 {
        (self.payload >> 24) + 1
    }

    fn id(self) -> usize {
        (self.metadata & ID_MASK) as usize
    }
    fn delta(self) -> u64 {
        ((self.metadata >> ID_BITS) & MS_MASK) as u64
    }
    fn qos(self) -> u8 {
        ((self.metadata >> 29) & 3) as u8
    }
    fn retained(self) -> bool {
        self.metadata >> 31 != 0
    }
}

#[derive(Clone)]
struct Block {
    start: u64,
    sequence: u64,
    events: Arc<[Sample]>,
}

impl Block {
    fn end(&self) -> u64 {
        self.start + self.events.last().unwrap().delta()
    }
}

pub(crate) struct TrafficHistory {
    blocks: VecDeque<Block>,
    entries: usize,
    start: u64,
    sequence: u64,
    pending: Vec<Sample>,
    retention: u32,
    earliest_ms: u64,
    discarded_through: Option<u64>,
}

impl Default for TrafficHistory {
    fn default() -> Self {
        Self {
            blocks: VecDeque::new(),
            entries: 0,
            start: 0,
            sequence: 0,
            pending: Vec::new(),
            retention: MAX_RETENTION,
            earliest_ms: 0,
            discarded_through: None,
        }
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

impl TrafficHistory {
    pub(crate) fn empty(&self) -> Self {
        Self {
            retention: self.retention,
            ..Self::default()
        }
    }

    pub(crate) fn set_retention(&mut self, secs: u32) {
        let now = now_ms();
        let new = secs.clamp(1, MAX_RETENTION);
        if new > self.retention {
            // Increasing the window must not resurrect stale samples in a partially
            // expired block or the still-open tail of an idle connection.
            self.earliest_ms = self
                .earliest_ms
                .max(now.saturating_sub(self.retention as u64 * 1000 - 1));
        }
        self.retention = new;
        self.trim(now);
    }

    fn trim(&mut self, now: u64) {
        let cutoff = now
            .saturating_sub(self.retention as u64 * 1000)
            .max(self.earliest_ms.saturating_sub(1));
        while self
            .blocks
            .front()
            .is_some_and(|b| b.end() <= cutoff || self.entries > MAX_ENTRIES - BLOCK_LEN)
        {
            let removed = self.blocks.pop_front().unwrap();
            self.entries -= removed.events.len();
            self.discarded_through = Some(removed.end());
        }
    }

    #[cold]
    fn roll(&mut self, time: u64, sequence: u64) {
        if !self.pending.is_empty() {
            self.entries += self.pending.len();
            self.blocks.push_back(Block {
                start: self.start,
                sequence: self.sequence,
                events: Arc::from(self.pending.as_slice()),
            });
            self.pending.clear();
            self.trim(time);
        }
        self.start = time;
        self.sequence = sequence;
    }

    pub(crate) fn record(
        &mut self,
        id: u32,
        sequence: u64,
        time: u64,
        size: usize,
        qos: QoS,
        retained: bool,
    ) {
        if self.pending.is_empty()
            || time.wrapping_sub(self.start) > MS_MASK as u64
            || self.pending.len() == BLOCK_LEN
        {
            self.roll(time, sequence);
        }
        let sample = Sample::new(id, (time - self.start) as u32, size, qos, retained);
        if let Some(last) = self.pending.last_mut()
            && last.metadata == sample.metadata
            && (last.payload & SIZE_MASK) == sample.payload
            && let Some(incremented) = last.payload.checked_add(1 << 24)
        {
            last.payload = incremented;
            return;
        }
        self.pending.push(sample);
    }

    // Clone only shared handles and the final short tail under the session lock.
    pub(crate) fn read(
        &self,
        query: &TrafficQuery,
        paths: Vec<(u32, Arc<str>, u64)>,
    ) -> TrafficRead {
        self.read_at(query, paths, now_ms())
    }

    fn read_at(
        &self,
        query: &TrafficQuery,
        paths: Vec<(u32, Arc<str>, u64)>,
        now: u64,
    ) -> TrafficRead {
        let end = query.end_ms.unwrap_or(now).min(now);
        let duration = u64::from(query.window_secs.clamp(1, MAX_RETENTION)) * 1000;
        let start = end.saturating_sub(duration - 1);
        let cutoff = now
            .saturating_sub(self.retention as u64 * 1000 - 1)
            .max(self.earliest_ms);
        let retained_from = start.max(cutoff);
        let mut blocks: Vec<_> = self
            .blocks
            .iter()
            .filter(|b| b.start <= end && b.end() >= retained_from)
            .cloned()
            .collect();
        if !self.pending.is_empty()
            && self.start <= end
            && self.start + MS_MASK as u64 >= retained_from
        {
            blocks.push(Block {
                start: self.start,
                sequence: self.sequence,
                events: Arc::from(self.pending.as_slice()),
            });
        }
        let truncated = start < cutoff || self.discarded_through.is_some_and(|t| start <= t);
        TrafficRead {
            paths,
            blocks,
            start,
            end,
            truncated,
            retained_from,
        }
    }
}

pub(crate) struct TrafficRead {
    paths: Vec<(u32, Arc<str>, u64)>,
    blocks: Vec<Block>,
    start: u64,
    end: u64,
    truncated: bool,
    retained_from: u64,
}

// Branch prefixes must end on a topic boundary ("a" does not include "ab").
fn in_branch(topic: &str, branch: &str) -> bool {
    topic == branch
        || topic
            .strip_prefix(branch)
            .is_some_and(|tail| tail.starts_with('/'))
}

fn subscription(filter: &str) -> Subscription {
    Subscription {
        filter: filter.into(),
        qos: QoS::AtMostOnce,
        history_limit: None,
    }
}

enum Pattern {
    Text(String),
    Wildcard(Subscription),
}

impl Pattern {
    fn new(search: &str) -> Self {
        if search.contains(['+', '#']) {
            let filter = subscription(search);
            if filter.validated().is_ok() {
                Self::Wildcard(filter)
            } else {
                Self::Text(search.to_lowercase())
            }
        } else {
            Self::Text(search.to_lowercase())
        }
    }

    fn matches(&self, path: &str) -> bool {
        match self {
            Self::Text(value) => value.is_empty() || path.to_lowercase().contains(value),
            Self::Wildcard(filter) => filter.matches(path),
        }
    }
}

impl TrafficQuery {
    fn includes(&self, event: Sample) -> bool {
        event.size() >= self.min_size
            && self.qos.is_none_or(|qos| qos == event.qos())
            && self
                .retained
                .is_none_or(|retained| retained == event.retained())
    }

    fn keeps(&self, stats: &TrafficStats) -> bool {
        (stats.messages > 0
            || (self.min_size == 0 && self.qos.is_none() && self.retained.is_none()))
            && self
                .active
                .is_none_or(|active| active == (stats.active != 0))
            && self.min_rate.is_none_or(|min| stats.rate >= min)
            && self.max_rate.is_none_or(|max| stats.rate <= max)
    }
}

impl TrafficRead {
    pub(crate) fn analyze(self, query: &TrafficQuery) -> TrafficSnapshot {
        let duration = self.end - self.start + 1;
        let rate_ms = duration.min(5000);
        let recent = self.end - (rate_ms - 1);
        let search = Pattern::new(&query.search);
        let exclude = (!query.exclude.is_empty()).then(|| Pattern::new(&query.exclude));
        let filter = (!query.subscription.is_empty()).then(|| subscription(&query.subscription));
        let mut index = vec![
            usize::MAX;
            self.paths
                .iter()
                .map(|(id, _, _)| *id as usize)
                .max()
                .unwrap_or(0)
                + 1
        ];
        let mut rows = Vec::with_capacity(self.paths.len());
        for (id, path, first) in self.paths {
            if first > self.end
                || query.focus.as_ref().is_some_and(|p| !in_branch(&path, p))
                || filter.as_ref().is_some_and(|f| !f.matches(&path))
                || !search.matches(&path)
                || exclude.as_ref().is_some_and(|e| e.matches(&path))
            {
                continue;
            }
            index[id as usize] = rows.len();
            rows.push(TrafficRow {
                id,
                path,
                ..Default::default()
            });
        }
        // Once rate filters and top N have been resolved, replay only the same
        // matching samples for the graph. The common unfiltered case needs one pass.
        let post_filter = query.top != 0
            || query.min_rate.is_some()
            || query.max_rate.is_some()
            || query.active.is_some();
        let mut series = Series::new(
            self.start,
            duration,
            index.len(),
            query.selected.as_deref(),
            &rows,
        );
        let mut truncated = self.truncated;
        for block in &self.blocks {
            let mut sequence = block.sequence;
            for &sample in block.events.iter() {
                let count = u64::from(sample.count());
                sequence += count;
                let time = block.start + sample.delta();
                // The sample ring may still contain IDs above the last visible topic.
                let Some(row) = index.get(sample.id()).and_then(|&i| rows.get_mut(i)) else {
                    truncated |=
                        sample.id() == 0 && (self.retained_from..=self.end).contains(&time);
                    continue;
                };
                if time < self.retained_from || time > self.end || !query.includes(sample) {
                    continue;
                }
                let s = &mut row.stats;
                let size = sample.size();
                if s.messages == 0 {
                    s.first_ms = time;
                    s.min_size = size;
                }
                s.last_ms = time;
                s.messages += count;
                s.bytes += size * count;
                s.max_size = s.max_size.max(size);
                s.min_size = s.min_size.min(size);
                s.qos[sample.qos() as usize] += count;
                s.retained += sample.retained() as u64 * count;
                if time >= recent {
                    s.rate += count as f64;
                    s.throughput += (count * size) as f64;
                }
                row.last_sequence = sequence - 1;
                row.spark[((time - self.start) * 12 / duration) as usize] += sample.count();
                if !post_filter {
                    series.record(sample, time);
                }
            }
        }
        for row in &mut rows {
            let stats = &mut row.stats;
            stats.rate /= rate_ms as f64 / 1000.;
            stats.throughput /= rate_ms as f64 / 1000.;
            stats.topics = 1;
            stats.active = u32::from(stats.rate > 0.);
        }
        rows.retain(|row| query.keeps(&row.stats));
        if query.top > 0 && rows.len() > query.top {
            rows.select_nth_unstable_by_key(query.top, |r| {
                (std::cmp::Reverse(r.stats.messages), r.id)
            });
            rows.truncate(query.top);
            rows.sort_unstable_by_key(|r| r.id);
        }
        let mut total = TrafficStats::default();
        for row in &rows {
            total.merge(&row.stats);
        }
        if post_filter {
            index.fill(usize::MAX);
            for row in &rows {
                index[row.id as usize] = 0;
            }
            for block in &self.blocks {
                for &sample in block.events.iter() {
                    let time = block.start + sample.delta();
                    if index.get(sample.id()).is_some_and(|&i| i != usize::MAX)
                        && time >= self.retained_from
                        && time <= self.end
                        && query.includes(sample)
                    {
                        series.record(sample, time);
                    }
                }
            }
        }
        let (series, selected_series) = series.finish(duration);
        TrafficSnapshot {
            rows,
            total,
            series,
            selected_series,
            start_ms: self.start,
            end_ms: self.end,
            truncated,
        }
    }
}

struct Series {
    start: u64,
    bin_ms: u64,
    last_bin: Vec<usize>,
    selected: Vec<bool>,
    all: Vec<TrafficPoint>,
    subset: Vec<TrafficPoint>,
}

impl Series {
    fn new(
        start: u64,
        duration: u64,
        len: usize,
        branch: Option<&str>,
        rows: &[TrafficRow],
    ) -> Self {
        let bin_ms = duration.div_ceil(120).max(1000);
        let all: Vec<_> = (0..duration.div_ceil(bin_ms))
            .map(|i| TrafficPoint {
                time_ms: start + i * bin_ms,
                ..Default::default()
            })
            .collect();
        let mut selected = vec![false; len];
        let subset = if let Some(prefix) = branch {
            for row in rows {
                selected[row.id as usize] = in_branch(&row.path, prefix);
            }
            all.clone()
        } else {
            Vec::new()
        };
        Self {
            start,
            bin_ms,
            last_bin: vec![usize::MAX; len],
            selected,
            all,
            subset,
        }
    }

    fn record(&mut self, sample: Sample, time: u64) {
        let bin = ((time - self.start) / self.bin_ms) as usize;
        let id = sample.id();
        let first = self.last_bin[id] != bin;
        self.last_bin[id] = bin;
        let add = |point: &mut TrafficPoint| {
            point.rate += sample.count() as f64;
            point.throughput += sample.size() as f64 * sample.count() as f64;
            point.active += first as u32;
        };
        add(&mut self.all[bin]);
        if self.selected[id] {
            add(&mut self.subset[bin]);
        }
    }

    fn finish(mut self, duration: u64) -> (Vec<TrafficPoint>, Vec<TrafficPoint>) {
        for p in self.all.iter_mut().chain(&mut self.subset) {
            let width = self.bin_ms.min(duration - (p.time_ms - self.start));
            p.average = p.throughput / p.rate.max(1.);
            p.rate *= 1000. / width as f64;
            p.throughput *= 1000. / width as f64;
        }
        (self.all, self.subset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::topics::TopicStore;
    use QoS::*;
    use bytes::Bytes;

    const NOW: u64 = 10_000_000;
    fn read(history: &TrafficHistory, query: &TrafficQuery) -> TrafficSnapshot {
        let paths = ["site", "site/a", "site/b", "site2/a", "$SYS/broker"]
            .into_iter()
            .enumerate()
            .map(|(i, p)| ((i + 1) as u32, Arc::from(p), NOW - 30_000))
            .collect();
        history.read_at(query, paths, NOW).analyze(query)
    }

    #[test]
    fn cleared_topics_leave_live_and_paused_traffic_even_with_filters() {
        let mut store = TopicStore::default();
        for path in ["a/b", "a"] {
            store.ingest(path, Bytes::from_static(b"42"), AtLeastOnce, true);
        }
        let mut q = TrafficQuery {
            window_secs: 60,
            selected: Some("a".into()),
            ..Default::default()
        };
        let before = store.traffic_read(&q).analyze(&q);
        assert_eq!(before.total.messages, 2);
        store.hide_cleared_topic("a");
        store.ingest("a", Bytes::new(), AtMostOnce, false);
        assert!(store.chart_samples("a", 0).is_empty());
        assert_eq!(store.chart_samples("a/b", 0).len(), 1);
        for end in [None, Some(before.end_ms)] {
            q.end_ms = end;
            for top in [0, 10] {
                q.top = top;
                let visible = store.traffic_read(&q).analyze(&q);
                assert_eq!(visible.rows.len(), 1);
                assert_eq!(visible.rows[0].path.as_ref(), "a/b");
                assert_eq!((visible.total.messages, visible.total.bytes), (1, 2));
                assert_eq!(visible.series.iter().map(|p| p.rate).sum::<f64>(), 1.);
                assert_eq!(
                    visible.selected_series.iter().map(|p| p.rate).sum::<f64>(),
                    1.
                );
            }
        }
        store.hide_cleared_topic("a/b");
        let empty = store.traffic_read(&q).analyze(&q);
        assert!(empty.rows.is_empty());
        assert_eq!(empty.total.messages, 0);
        assert!(empty.series.iter().all(|p| p.rate == 0.));
        store.ingest("a", Bytes::from_static(b"43"), AtMostOnce, false);
        q.end_ms = None;
        assert_eq!(store.traffic_read(&q).analyze(&q).total.topics, 1);
    }

    #[test]
    fn exact_event_filters_and_selection_apply_to_both_series() {
        let mut h = TrafficHistory::default();
        for (i, (id, size, qos, retain)) in [
            (1, 25, AtLeastOnce, true),
            (2, 25, AtLeastOnce, true),
            (2, 30, AtLeastOnce, true),
            (2, 30, AtLeastOnce, false),
            (2, 30, ExactlyOnce, true),
            (2, 20, AtLeastOnce, true),
            (3, 25, AtLeastOnce, true),
            (4, 25, AtLeastOnce, true),
            (5, 25, AtLeastOnce, true),
        ]
        .into_iter()
        .enumerate()
        {
            h.record(id, i as u64 + 1, NOW - 10, size, qos, retain);
        }
        let mut q = TrafficQuery {
            window_secs: 30,
            search: "site/#".into(),
            selected: Some("site/a".into()),
            retained: Some(true),
            qos: Some(1),
            min_size: 25,
            ..Default::default()
        };
        let s = read(&h, &q);
        assert_eq!(s.total.messages, 4);
        assert_eq!(s.total.qos, [0, 4, 0]);
        assert_eq!(s.total.retained, 4);
        assert_eq!(
            (s.total.min_size, s.total.max_size, s.total.bytes),
            (25, 30, 105)
        );
        assert_eq!(s.rows[1].last_sequence, 3);
        assert_eq!(s.rows[1].spark[11], 2);
        let point = s.series.last().unwrap();
        assert_eq!((point.rate, point.throughput, point.active), (4., 105., 3));
        let subset = s.selected_series.last().unwrap();
        assert_eq!((subset.rate, subset.average, subset.active), (2., 27.5, 1));

        q.search = "SiTe".into();
        q.focus = Some("site".into());
        q.exclude = "site/b".into();
        q.subscription = "$share/group/+/+".into();
        let s = read(&h, &q);
        assert_eq!(s.rows.len(), 1);
        assert_eq!(&*s.rows[0].path, "site/a");
        q.search = "site/#/bad".into();
        assert!(read(&h, &q).rows.is_empty());
    }

    #[test]
    fn post_filters_top_and_recent_activity_reconcile_with_graph() {
        let mut h = TrafficHistory::default();
        h.record(1, 1, NOW - 5000, 10, AtLeastOnce, false);
        h.record(2, 2, NOW - 4999, 0, AtMostOnce, false);
        h.record(3, 3, NOW - 1, 31, ExactlyOnce, true);
        h.record(3, 4, NOW, 32, ExactlyOnce, true);
        h.record(5, 5, NOW, 12, AtMostOnce, false);
        let mut q = TrafficQuery {
            window_secs: 30,
            search: "#".into(),
            active: Some(false),
            ..Default::default()
        };
        let s = read(&h, &q);
        assert_eq!(
            (s.total.topics, s.total.active, s.total.messages),
            (2, 0, 1)
        );
        assert_eq!(s.series.iter().map(|p| p.rate).sum::<f64>(), 1.);
        q.active = Some(true);
        q.min_rate = Some(0.2);
        q.max_rate = Some(0.4);
        q.top = 1;
        q.selected = Some("site".into());
        let s = read(&h, &q);
        assert_eq!(s.rows.len(), 1);
        assert_eq!(s.rows[0].id, 3);
        assert_eq!(
            (s.total.rate, s.total.throughput, s.total.retained),
            (0.4, 63.0 / 5.0, 2)
        );
        assert_eq!(s.series.last().unwrap().rate, 2.);
        assert_eq!(s.selected_series.last().unwrap().throughput, 63.);
    }

    #[test]
    fn paused_ranges_do_not_leak_future_topics_or_samples() {
        let mut h = TrafficHistory::default();
        h.record(1, 1, NOW - 2500, 1, AtMostOnce, false);
        h.record(1, 2, NOW - 2499, 2, AtMostOnce, false);
        h.record(1, 3, NOW - 1500, 3, AtMostOnce, false);
        h.record(2, 4, NOW - 1499, 4, AtMostOnce, false);
        let q = TrafficQuery {
            window_secs: 1,
            end_ms: Some(NOW - 1500),
            ..Default::default()
        };
        let paths = vec![
            (1, Arc::from("a"), NOW - 2500),
            (2, Arc::from("b"), NOW - 1499),
        ];
        let s = h.read_at(&q, paths, NOW).analyze(&q);
        assert_eq!(s.rows.len(), 1);
        assert_eq!((s.total.messages, s.total.bytes, s.total.rate), (2, 5, 2.));
        assert_eq!(s.total.first_ms, NOW - 2499);
        assert_eq!(s.total.last_ms, NOW - 1500);
        h.retention = 2;
        let s = read(&h, &q);
        assert!(s.truncated);
        assert_eq!(s.total.bytes, 3);
        h.retention = 1;
        assert_eq!(read(&h, &q).total.messages, 0);
    }

    #[test]
    fn repeated_samples_roll_over_without_losing_sequence_or_size() {
        let mut h = TrafficHistory::default();
        for sequence in 1..=600 {
            h.record(1, sequence, NOW - 200, 8 * 1024 * 1024, ExactlyOnce, true);
        }
        h.record(0, 601, NOW - 100, 1, AtMostOnce, false);
        h.record(2, 602, NOW, 0, AtMostOnce, false);
        assert_eq!(h.pending.len(), 5);
        let s = read(
            &h,
            &TrafficQuery {
                window_secs: 30,
                ..Default::default()
            },
        );
        assert_eq!(s.total.messages, 601);
        assert!(s.truncated);
        assert_eq!(s.total.retained, 600);
        assert_eq!(s.total.qos, [1, 0, 600]);
        assert_eq!(s.total.bytes, 600 * 8 * 1024 * 1024);
        assert_eq!((s.total.min_size, s.total.max_size), (0, 8 * 1024 * 1024));
        assert_eq!(s.rows[0].last_sequence, 600);
        assert_eq!(s.rows[1].last_sequence, 602);
        assert_eq!(s.series.last().unwrap().active, 2);
    }

    #[test]
    fn retention_trims_closed_blocks_and_clear_preserves_configuration() {
        let mut h = TrafficHistory {
            retention: 5,
            ..Default::default()
        };
        h.record(1, 1, NOW - 10_000, 20, AtMostOnce, false);
        h.record(1, 2, NOW - 5000, 25, AtMostOnce, false);
        h.record(1, 3, NOW, 30, AtMostOnce, false);
        assert!(h.blocks.is_empty());
        assert_eq!(h.entries, 0);
        let mut store = TopicStore::default();
        store.traffic.set_retention(60);
        store.ingest("a//b", Bytes::from_static(b"test"), AtLeastOnce, false);
        let chain = store.traffic_topic_chain("a//b").unwrap();
        assert_eq!(chain.len(), 3);
        assert_eq!(store.topic_path(chain[1]).as_deref(), Some("a/"));
        assert!(store.traffic_topic_chain("a/b").is_none());
        let q = TrafficQuery {
            window_secs: 60,
            ..Default::default()
        };
        let snapshot = store.traffic_read(&q).analyze(&q);
        assert_eq!(snapshot.rows[0].last_sequence, 1);
        assert_eq!(snapshot.rows[0].id, chain[2]);
        store.clear();
        assert!(store.traffic_read(&q).analyze(&q).rows.is_empty());
        assert_eq!(store.traffic.retention, 60);
    }

    #[test]
    fn longer_retention_does_not_restore_expired_tail() {
        let now = now_ms();
        let mut h = TrafficHistory::default();
        h.record(1, 1, now - 3000, 10, AtLeastOnce, false);
        h.record(1, 2, now, 42, AtMostOnce, false);
        h.set_retention(1);
        h.set_retention(60);
        let q = TrafficQuery {
            window_secs: 30,
            ..Default::default()
        };
        let result = h
            .read(&q, vec![(1, Arc::from("a"), now - 3000)])
            .analyze(&q);
        assert!(result.truncated);
        assert_eq!((result.total.messages, result.total.bytes), (1, 42));
        assert_eq!(result.rows[0].last_sequence, 2);
    }

    #[test]
    #[ignore = "release-mode performance probe"]
    fn traffic_snapshot_probe() {
        use std::time::Instant;
        let mut h = TrafficHistory::default();
        let paths: Vec<(u32, Arc<str>, u64)> = (1..=20_000)
            .map(|id| {
                (
                    id,
                    format!("site/{}/device/{id}/value", id % 100).into(),
                    NOW - 3_599_999,
                )
            })
            .collect();
        for i in 0..7_200_000u64 {
            h.record(
                (i % 20_000) as u32 + 1,
                i + 1,
                NOW - 3_599_999 + i / 2,
                256,
                AtMostOnce,
                false,
            );
        }
        for window_secs in [30, 300, 3600] {
            let q = TrafficQuery {
                window_secs,
                selected: Some("site/12".into()),
                ..Default::default()
            };
            let mut timings = Vec::new();
            for _ in 0..5 {
                let start = Instant::now();
                let snap = h.read_at(&q, paths.clone(), NOW).analyze(&q);
                timings.push(start.elapsed());
                assert_eq!(snap.total.messages, window_secs as u64 * 2000);
                assert_eq!(snap.rows.len(), 20_000);
                assert!(!snap.truncated);
            }
            timings.sort();
            println!("window={window_secs}s median={:?}", timings[2]);
        }
    }
}
