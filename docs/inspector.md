# Message inspector

## Inspect and compare messages

In **Message**, hover over a level in the topic path to highlight it. Click once to copy just that level. For example, clicking `gateway` in `studio/gateway/logs` copies `gateway` without the slashes. To copy a custom selection, drag across the text and press **Cmd+C** or **Ctrl+C**. The copy button copies the entire topic.

Click anywhere on **Retained** and confirm with **Delete** to publish an empty retained message to that topic. Select **Don’t ask again** to skip confirmation next time. You can change this anytime under **Settings → Inspector → Retained messages**. Once the request is queued, the topic disappears from the tree until it receives a new nonempty message. Traffic excludes the cleared topic, and Dashboard hides its graphs until new data arrives. Subtopics, graph settings and local history are preserved. The badge reflects the received MQTT flag, which brokers may omit for live deliveries.

**Bytes** shows the buffered payload with hexadecimal offsets and an ASCII column. Narrow panes show eight bytes per row instead of sixteen.

For a complete JSON preview in **Message** or **History → Payload**, use **Minify** to collapse it to one line and **Prettify** to restore indentation. Both views use **Settings → Inspector → Payload reader → Prettify JSON** when you select a topic. The toolbar changes the format for the current topic only. Copy still uses the original payload.

Set **Max items per inline array** in the same panel to a value from 1 to 10 (default 1). At 3, Pretty JSON shows `[0, 0, 0]` on one line and splits four values across lines. Arrays containing objects or other arrays always expand. This also applies to Pretty JSON in the terminal.

In **History**, click a row or use the up and down buttons to browse messages without leaving the list. Each selection is compared with the immediately preceding message on the same topic. Choose **Payload** to read the selected message, **Diff** for inline changes, or **Split** for synchronized columns. The default layout adapts to the pane width. When the preceding message is unavailable, the selected payload appears instead.

Pin a row to compare several messages against the same baseline. Unpin it to resume comparing with the previous message. Red marks removals and green marks additions. Use the swap button to reverse the comparison. JSON is formatted by field when possible. Choose **RAW** to compare the original content. Binary payloads are compared in hexadecimal. Comparison requires both payloads to be available and supports up to 1 MiB per message.

## Topic terminal

Select a topic in the tree and open **Terminal** next to **Message** and **History**. The terminal starts with available messages and follows new ones. It renders ANSI colors from devices such as ESPHome. Scroll up to read older output, use **Latest** to resume following, or clear the screen without deleting topic history. Copy exports plain text.

Choose **Wrap lines** and **Default JSON format** in **Settings → Inspector → Terminal**. New installations start with wrapping enabled and JSON as received. Switch it off to scroll sideways through long lines. Vertical scrolling and live following still work. In the **JSON** menu, choose **Original** (default), **Prettify JSON** or **Minify JSON**. Formatting applies to complete JSON objects and arrays in the terminal, including messages already on screen. Logs, command input and copied text are unchanged. Toolbar changes last until you close the terminal. Opening it again restores your defaults.

**Settings → Inspector → Open topic history** extends the selected topic’s history to 5,000 messages by default, even for a subscription with history disabled. Drag the slider or type a value from 1 to 10,000. Turn off **Open topic history** to keep the normal limits. In **Edit broker → Subscriptions**, edit a filter to set its own limit from 1 to 1,000 in the same way. Switching topics or brokers restores the previous limit. Earlier discarded messages cannot be recovered. Archived payloads share an 8 MiB buffer. Terminal output is limited to 8 MiB and 16 KiB per message.

**Send to** initially matches the listening topic. Change it to a command topic to keep receiving logs while sending commands. Press **Enter** or **Send** to publish the literal text with the default QoS and retain off. Up and Down recall recent commands during the terminal session. The input sends MQTT messages only. It never runs local shell commands.
