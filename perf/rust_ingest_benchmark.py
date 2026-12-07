"""Replay the existing MQTT generator against the Rust session without a UI."""

import argparse
import json
from pathlib import Path
import subprocess
from threading import Event, Thread
import time
from uuid import uuid4

import psutil

from calibrate_publisher import broker_drops, connected_publisher
from live_broker_publisher import cpu_seconds, publish_workload

WORKLOADS = (
    {"name": "json32", "bytes": 32 * 1024, "count": 16000, "rate": 2000, "topics": 32},
    {"name": "json1024", "bytes": 1024 * 1024, "count": 512, "rate": 64, "topics": 8},
    {"name": "unique", "bytes": 256, "count": 20000, "rate": 2000, "topics": 20000},
)


def sample(process, samples, done):
    while not done.is_set():
        try:
            samples.append((cpu_seconds(process), process.memory_info().rss))
        except psutil.NoSuchProcess:
            return
        done.wait(0.05)


def replay(executable, publisher, port, workload):
    prefix = f"mqtt-monitor-rust-bench/{uuid4().hex}/{workload['name']}"
    drops_before = broker_drops("127.0.0.1", port)
    with subprocess.Popen(
        [str(executable), str(port), f"{prefix}/#", str(workload["count"])],
        stdout=subprocess.PIPE, text=True,
    ) as probe:
        try:
            if probe.stdout.readline().strip() != "ready":
                raise RuntimeError("The Rust session did not subscribe")
            process = psutil.Process(probe.pid)
            before_cpu = cpu_seconds(process)
            samples = []
            done = Event()
            sampler = Thread(target=sample, args=(process, samples, done))
            sampler.start()
            try:
                sender = publish_workload(publisher, prefix, workload)
                report_line = probe.stdout.readline()
                returncode = probe.wait(timeout=30)
            finally:
                done.set()
                sampler.join()
        finally:
            if probe.poll() is None:
                probe.terminate()
    time.sleep(1.1)
    result = {
        "name": workload["name"],
        "payloadBytes": workload["bytes"],
        "intendedTopics": workload["topics"],
        "publisher": sender,
        "session": json.loads(report_line) if report_line else None,
        "brokerDrops": broker_drops("127.0.0.1", port) - drops_before,
        "peakSampledRssBytes": max((rss for _, rss in samples), default=0),
        "sampledCpuSeconds": round(max((cpu for cpu, _ in samples), default=before_cpu) - before_cpu, 3),
        "exitCode": returncode,
    }
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=1884)
    parser.add_argument("--probe", type=Path, default=Path("target/release/examples/ingest_probe"))
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    results = []
    with connected_publisher("127.0.0.1", args.port) as client:
        for workload in WORKLOADS:
            result = replay(args.probe, client, args.port, workload)
            results.append(result)
            print(json.dumps(result), flush=True)
    if args.output:
        report = {"mode": "release, headless Rust session", "results": results}
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return 0 if all(
        item["exitCode"] == 0 and item["brokerDrops"] == 0
        and item["session"]["received"] == item["publisher"]["sent"]
        and item["session"]["topics"] == item["intendedTopics"]
        and item["publisher"]["acknowledgedMessagesPerSecond"] >= 0.98 * item["publisher"]["targetMessagesPerSecond"]
        and item["publisher"]["maximumScheduleLagMs"] <= 100
        for item in results
    ) else 1


if __name__ == "__main__":
    raise SystemExit(main())
