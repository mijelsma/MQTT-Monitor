"""Measure MQTT intake in the visible GPUI workspace on macOS."""
import argparse
import json
import re
import subprocess
import tempfile
import time
from pathlib import Path
from threading import Event, Thread
from uuid import uuid4

import psutil

from calibrate_publisher import broker_drops, connected_publisher
from live_broker_publisher import cpu_seconds, publish_workload
from rust_ingest_benchmark import WORKLOADS, sample


def visible_counter(window, directory):
    capture = directory / "window.png"
    footer = directory / "counter.png"
    subprocess.run(["screencapture", "-x", "-o", "-l", str(window), capture], check=True)
    subprocess.run(
        ["magick", capture, "-gravity", "southeast", "-crop", "360x52+0+0",
         "+repage", "-resize", "300%", footer], check=True,
    )
    text = subprocess.check_output(
        ["tesseract", footer, "stdout", "--psm", "7"], text=True, timeout=5,
        stderr=subprocess.DEVNULL,
    )
    match = re.search(r"\b([0-9][0-9,. ]*|[Oo])\s+msgs\b", text)
    if not match:
        raise RuntimeError(f"Could not read the app's message counter: {text.strip()!r}")
    count = match.group(1)
    return 0 if count in {"O", "o"} else int(re.sub(r"\D", "", count))


def replay(process, window, directory, publisher, port, scenario):
    before = visible_counter(window, directory)
    drops_before = broker_drops("127.0.0.1", port)
    prefix = f"mqtt-monitor-gpui/{uuid4().hex}/{scenario['name']}"
    baseline_cpu = cpu_seconds(process)
    samples = []
    done = Event()
    sampler = Thread(target=sample, args=(process, samples, done))
    sampler.start()
    try:
        sent = publish_workload(publisher, prefix, scenario)
        time.sleep(0.35)
    finally:
        done.set()
        sampler.join()
    received = visible_counter(window, directory) - before
    reactivated = received != sent["sent"]
    if reactivated:
        # GPUI can keep the last rendered frame while its window is occluded.
        app_bundle = Path(process.exe()).parents[2]
        subprocess.run(["open", "-a", app_bundle], check=True)
        time.sleep(0.35)
        received = visible_counter(window, directory) - before
    elapsed = time.monotonic() + 2.0
    while received < sent["sent"] and time.monotonic() < elapsed:
        time.sleep(0.1)
        received = visible_counter(window, directory) - before
    time.sleep(1.0)
    return {
        "name": scenario["name"],
        "payloadBytes": scenario["bytes"],
        "publisher": sent,
        "visibleCountDelta": received,
        "reactivatedForFinalCount": reactivated,
        "brokerDrops": broker_drops("127.0.0.1", port) - drops_before,
        "peakSampledRssBytes": max(rss for _, rss in samples),
        "sampledCpuSeconds": round(max(cpu for cpu, _ in samples) - baseline_cpu, 3),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pid", type=int, required=True)
    parser.add_argument("--window", type=int, required=True, help="macOS window number of the GPUI workspace")
    parser.add_argument("--port", type=int, default=1884)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    process = psutil.Process(args.pid)
    if process.name() != "MQTT Monitor GPUI":
        raise SystemExit("Select the running MQTT Monitor GPUI build.")
    reports = []
    with tempfile.TemporaryDirectory(prefix="mqtt-monitor-gpui-bench-") as target:
        directory = Path(target)
        with connected_publisher("127.0.0.1", args.port) as client:
            for scenario in WORKLOADS:
                report = replay(process, args.window, directory, client, args.port, scenario)
                reports.append(report)
                print(json.dumps(report), flush=True)
                if args.output:
                    args.output.write_text(json.dumps(reports, indent=2) + "\n")
    if any(report["visibleCountDelta"] != report["publisher"]["sent"] for report in reports):
        raise SystemExit("The workspace counter did not account for every sent message.")


if __name__ == "__main__":
    main()
