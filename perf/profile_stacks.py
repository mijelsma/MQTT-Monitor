"""Summarize mutually exclusive stack samples from the macOS sample utility."""

import argparse
from collections import Counter
from dataclasses import dataclass, field
import json
from pathlib import Path
import re


THREAD = re.compile(r"^    (\d+) (Thread_.*)")
FRAME = re.compile(r"^    ([+! :|]+)(\d+) (.+?)\s+\(in ")


@dataclass
class Frame:
    symbol: str
    count: int
    children: list = field(default_factory=list)


def threads(lines):
    root = None
    stack = []
    for line in lines:
        if line.startswith("Total number in stack"):
            break
        if match := THREAD.match(line):
            if root is not None:
                yield root
            root = Frame(match[2], int(match[1]))
            stack = [(-1, root)]
        elif root is not None and (match := FRAME.match(line)):
            depth = len(match[1])
            while stack[-1][0] >= depth:
                stack.pop()
            frame = Frame(match[3], int(match[2]))
            stack[-1][1].children.append(frame)
            stack.append((depth, frame))
    if root is not None:
        yield root


def category(path):
    leaf = path[-1]
    symbols = " ".join(path).lower()
    if "ulock_wait" in leaf or "mutex_wait" in leaf:
        return "lock wait"
    if leaf in (
        "mach_msg2_trap", "__workq_kernreturn", "__psynch_cvwait", "__psynch_mutexwait",
        "__semwait_signal", "kevent", "kevent64", "kevent_id", "__kevent", "__select",
        "semaphore_wait_trap", "semaphore_timedwait_trap", "semaphore_wait_signal_trap",
    ):
        return "idle / event wait"
    if leaf in ("__recvfrom", "__recvmsg", "__read_nocancel", "read") and (
        "tcp" in symbols or "internal/poll" in symbols
    ):
        return "socket receive"
    if leaf in ("__sendto", "__sendmsg", "__write_nocancel", "write") and (
        "tcp" in symbols or "internal/poll" in symbols
    ):
        return "socket send"
    if "taffy" in symbols or "6window4draw" in symbols or "metalrenderer" in symbols:
        return "UI layout / drawing / rendering"
    if "12topicbrowser" in symbols or ("matching" in symbols and "mqtt_monitor" in symbols):
        return "topic projection / search"
    if any(name in symbols for name in ("history_preview", "topic_message_stats", "10inspection")):
        return "inspector / history"
    if any(name in symbols for name in ("chart_samples", "12chartrequest", "14dashboard_view")):
        return "dashboard"
    if "topicstore" in symbols and any(name in symbols for name in ("6ingest", "7archive", "10topic_node")):
        return "topic store / retention"
    if "rumqttc" in symbols and ("realloc" in symbols or "reserve_inner" in symbols):
        return "MQTT receive buffer allocation"
    if "rumqttc" in symbols and any(name in symbols for name in ("framed", "mqttbytes", "state")):
        return "MQTT framing / protocol"
    if "main.receive" in symbols:
        return "reference framing / protocol"
    return "other"


def summarize(thread):
    categories = Counter()
    symbols = Counter()

    def visit(frame, path):
        path = (*path, frame.symbol)
        exclusive = max(0, frame.count - sum(child.count for child in frame.children))
        if exclusive:
            categories[category(path)] += exclusive
            symbols[frame.symbol] += exclusive
        for child in frame.children:
            visit(child, path)

    visit(thread, ())
    return {
        "thread": thread.symbol,
        "samples": thread.count,
        "classifiedSamples": categories.total(),
        "exclusiveCategories": dict(categories.most_common()),
        "topLeafSymbols": dict(symbols.most_common(12)),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", type=Path, nargs="+")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    profiles = {}
    for path in sorted(args.paths):
        values = [summarize(thread) for thread in threads(path.read_text().splitlines())]
        if not values:
            raise RuntimeError(f"No sampled threads in {path}")
        profiles[str(path)] = values
    args.output.write_text(json.dumps(profiles, indent=2) + "\n")


if __name__ == "__main__":
    main()
