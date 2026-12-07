"""Measure MQTT intake and inspector controls in the open macOS Rust app."""
import argparse
import json
import subprocess
import tempfile
import time
from pathlib import Path
from statistics import median, quantiles
from threading import Event, Thread
from uuid import uuid4

import psutil

from calibrate_publisher import broker_drops, connected_publisher
from live_broker_publisher import cpu_seconds, publish_workload
from rust_ingest_benchmark import WORKLOADS, sample

SCENARIOS = (
    WORKLOADS[0],
    {"name": "json128", "bytes": 128 * 1024, "count": 1000, "rate": 125, "topics": 8},
    WORKLOADS[1],
    WORKLOADS[2],
)


def replay(probe, process, port, publisher, scenario):
    def ui(action, value):
        command = [probe, str(process.pid), action, value]
        return subprocess.check_output(command, text=True, timeout=5).strip()

    host = "127.0.0.1"
    endpoint = f"mqtt://{host}:{port}"
    before = int(ui("count", endpoint))
    drops_before = broker_drops(host, port)
    prefix = f"mqtt-monitor-workspace/{uuid4().hex}/{scenario['name']}"
    baseline_cpu = cpu_seconds(process)
    samples = []
    done = Event()
    sampler = Thread(target=sample, args=(process, samples, done))
    sender_result = {}
    sender_errors = []

    def send():
        try:
            sender_result.update(publish_workload(publisher, prefix, scenario))
        except Exception as error:
            sender_errors.append(error)

    sender = Thread(target=send)
    sampler.start()
    sender.start()
    timings = []
    try:
        time.sleep(0.5)
        for index in range(12):
            if not sender.is_alive():
                break
            section = "History" if index % 4 < 2 else "Shortcuts"
            timings.append(float(ui("toggle", section)))
            time.sleep(0.25)
    finally:
        sender.join()
        time.sleep(0.25)
        done.set()
        sampler.join()
    if sender_errors:
        raise sender_errors[0]

    after = int(ui("count", endpoint))
    time.sleep(1.0)
    return {
        "name": scenario["name"],
        "payloadBytes": scenario["bytes"],
        "publisher": sender_result,
        "appCountDelta": after - before,
        "brokerDrops": broker_drops(host, port) - drops_before,
        "peakSampledRssBytes": max(rss for _, rss in samples),
        "sampledCpuSeconds": round(max(cpu for cpu, _ in samples) - baseline_cpu, 3),
        "inspectorPanelToggle": {
            "method": "AXPress to confirmed accessibility state within one Swift process",
            "samplesMs": [round(value, 1) for value in timings],
            "medianMs": round(median(timings), 1),
            "p95Ms": round(quantiles(timings, n=20, method="inclusive")[-1], 1),
            "maximumMs": round(max(timings), 1),
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pid", type=int, required=True, help="PID of the open Rust app with a topic selected")
    parser.add_argument("--port", type=int, default=1884)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    reports = []
    source = Path(__file__).with_name("macos_workspace_probe.swift")
    with tempfile.TemporaryDirectory(prefix="mqtt-monitor-probe-") as directory:
        probe = Path(directory) / "probe"
        subprocess.run(["swiftc", source, "-o", probe], check=True)
        process = psutil.Process(args.pid)
        with connected_publisher("127.0.0.1", args.port) as client:
            for scenario in SCENARIOS:
                report = replay(probe, process, args.port, client, scenario)
                reports.append(report)
                print(json.dumps(report), flush=True)
                if args.output:
                    args.output.write_text(json.dumps(reports, indent=2) + "\n")

    if any(report["appCountDelta"] != report["publisher"]["sent"] for report in reports):
        raise SystemExit("The app did not surface every message count.")


if __name__ == "__main__":
    main()
