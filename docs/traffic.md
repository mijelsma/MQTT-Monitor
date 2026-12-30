# Traffic

Open **Traffic** with the network icon next to **Dashboard**. Choose a connected broker in the toolbar. Each connection has its own history. Traffic counts the messages MQTT Monitor receives through its subscriptions. The branches follow topic names. MQTT messages alone cannot tell you which other clients received a publication.

## Find the source of a spike

1. Drag across the spike in the time chart. The display pauses at that interval while the connection keeps receiving messages.
2. In **Flow**, hover over a branch to trace its path. Select it to compare its chart with the filtered total. Double-click to focus on that branch. Use the breadcrumb to go back up.
3. Switch to **Heatmap** and choose **B/s**. Large tiles with a low message rate often point to unusually large payloads. Tile intensity reflects recent message activity.
4. Open **Statistics** to sort individual topics. Drag a column edge to resize it. Export to CSV to keep a copy of the filtered table in its current sort order.
5. Choose **Open in Monitor** to inspect the topic. This clears the Monitor search and expands the path. **Live** returns the time chart to the latest data.

Use the mouse wheel or pinch to zoom in Flow. Drag the background or use two fingers on a trackpad to pan. **Fit to view** restores the automatic layout. Small branches are grouped under **Other**. Click it to explore the parent branch in Statistics.

## Read the numbers

- **Messages/s**, **Throughput** and **Active topics** use the final five seconds of the selected interval, or the whole interval if shorter. Throughput counts payload bytes only.
- **Messages** and **Data received** cover the full interval. **Total topics** includes known topics that have gone quiet. With a payload, QoS or retained filter, a topic needs a matching message in the interval.
- **Top** ranks topics by message count across the interval. **Depth** limits the visible hierarchy. The table still lists the matching full paths.
- The retained count is the number of messages received with the retain flag set. It cannot tell you how many retained messages the broker currently stores.

Search for a word anywhere in a path, enter a full MQTT filter such as `site/+/status`, or exclude a subtree such as `$SYS/#`. The subscription filter matches topic paths against the selected subscription.

## History and performance

**Settings → Traffic** controls the opening view, time window, node limit, packet animation, history length and refresh interval. Each connection keeps up to one hour of message metadata in memory, with a 64 MiB sample budget. At high rates the oldest samples may expire sooner. A partial history notice indicates incomplete coverage. Previews use existing message history, so a payload can expire while its statistics remain available.

The following local release-build measurements compare the topic store on `b5dad96` with Traffic recording enabled. Each value is the median of ten runs with shared, preallocated payloads. These measurements exclude the network, MQTT parsing and rendering.

| Topics | Payload | Before (messages/s) | With Traffic (messages/s) | Change |
| ---: | ---: | ---: | ---: | ---: |
| 2,000 | 256 B | 1,822,815 | 1,755,713 | −3.7% |
| 20,000 | 256 B | 1,442,196 | 1,462,064 | +1.4% |
| 2,000 | 32 KiB | 2,354,821 | 2,222,848 | −5.6% |

A separate query benchmark simulated 2,000 messages/s across 20,000 topics for one hour. Median times over five runs including a selected branch comparison were 1.24 ms for 30 seconds, 4.76 ms for five minutes and 43.21 ms for one hour.

Run the probes from the repository root. Each invocation measures five samples per workload.

```sh
cargo test --release --lib traffic_ingest_probe -- --ignored --nocapture
cargo test --release --lib traffic_snapshot_probe -- --ignored --nocapture
```
