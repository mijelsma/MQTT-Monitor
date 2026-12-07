"""Measure the real benchmark publisher against an independent MQTT subscriber."""

import argparse
from collections import Counter
from contextlib import contextmanager
from datetime import datetime, timezone
from importlib.metadata import version
import json
from pathlib import Path
import platform
import subprocess
from tempfile import TemporaryDirectory
from threading import Event
import time
from uuid import uuid4

from live_broker_publisher import MAX_INFLIGHT_MESSAGES, MAX_INFLIGHT_PAYLOAD_BYTES, publish_workload, publisher_client, wait_for_ack


# name, payload bytes, number of topics (0 means one per message), target rate, burst size
CASES = (
    ("small", 256, 1000, 10_000, 250_000),
    ("unique", 256, 0, 10_000, 200_000),
    ("json32", 32 * 1024, 32, 4_000, 16_000),
    ("json128", 128 * 1024, 20, 1_000, 4_000),
    ("json1024", 1024 * 1024, 8, 128, 512),
)


@contextmanager
def connected_publisher(host, port):
    connected = Event()
    client = publisher_client()

    def on_connect(connection, userdata, flags, reason, properties):
        if not reason.is_failure:
            connected.set()

    client.on_connect = on_connect
    client.connect(host, port)
    client.loop_start()
    try:
        if not connected.wait(5):
            raise TimeoutError("Benchmark publisher did not connect")
        yield client
    finally:
        client.disconnect()
        client.loop_stop()


def broker_drops(host, port):
    return int(subprocess.check_output([
        "mosquitto_sub", "-h", host, "-p", str(port),
        "-t", "$SYS/broker/publish/messages/dropped", "-C", "1", "-W", "5",
    ], text=True, timeout=7))


def wait_for_subscriber(subscriber, output, ready_topic):
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        if subscriber.poll() is not None:
            raise RuntimeError(f"Subscriber stopped before receiving the readiness marker ({subscriber.returncode})")
        if output.read() == f"{ready_topic} 5\n":
            return
        output.seek(0)
        time.sleep(0.01)
    raise TimeoutError("Independent subscriber did not receive the readiness marker")


def verify_received(output, prefix, ready_topic, size, count, topics):
    devices = Counter()
    invalid = 0
    for line in output:
        topic, _, length = line.rstrip().rpartition(" ")
        if topic == ready_topic and length == "5":
            continue
        suffix = topic.removeprefix(f"{prefix}/device-")
        if length != str(size) or suffix == topic or not suffix.isascii() or not suffix.isdecimal():
            invalid += 1
            continue
        devices[int(suffix)] += 1
    expected_repeats, extra = divmod(count, topics)
    exact = len(devices) == topics and all(devices[index] == expected_repeats + (index < extra) for index in range(topics))
    return sum(devices.values()), exact and not invalid


def measure(host, port, client, case, mode, seconds):
    name, size, topics, target_rate, burst_count = case
    count = target_rate * seconds if mode == "paced" else burst_count
    topics = topics or count
    prefix = f"mqtt-monitor-calibration/{uuid4().hex}/{name}"
    ready_topic = f"{prefix}/ready"
    request = {"name": name, "bytes": size, "count": count, "rate": target_rate if mode == "paced" else 0, "topics": topics}
    drops_before = broker_drops(host, port)
    with TemporaryDirectory(prefix="mqtt-monitor-calibration-") as temp:
        output_path = Path(temp) / "received.txt"
        wait_for_ack(client.publish(ready_topic, b"ready", qos=1, retain=True))
        try:
            with output_path.open("wb") as writer, subprocess.Popen([
                "mosquitto_sub", "-h", host, "-p", str(port), "-V", "mqttv5", "-q", "1", "--nodelay",
                "-t", f"{prefix}/#", "-F", "%t %l", "-C", str(count + 1), "-W", str(seconds + 40),
            ], stdout=writer, stderr=subprocess.DEVNULL) as subscriber:
                try:
                    with output_path.open(encoding="utf-8") as reader:
                        wait_for_subscriber(subscriber, reader, ready_topic)
                    before_cpu = time.process_time()
                    start = time.monotonic()
                    publisher = publish_workload(client, prefix, request)
                    publisher_cpu = time.process_time() - before_cpu
                    try:
                        receiver_finished = subscriber.wait(timeout=5) == 0
                    except subprocess.TimeoutExpired:
                        receiver_finished = False
                    elapsed = time.monotonic() - start
                finally:
                    if subscriber.poll() is None:
                        subscriber.terminate()
            with output_path.open(encoding="utf-8") as reader:
                received, exact = verify_received(reader, prefix, ready_topic, size, count, topics)
        finally:
            wait_for_ack(client.publish(ready_topic, b"", qos=1, retain=True))
    # The performance broker publishes changed $SYS values every second.
    time.sleep(1.1)
    drops = broker_drops(host, port) - drops_before
    pacing_met = mode == "ceiling" or (
        publisher["acknowledgedMessagesPerSecond"] >= target_rate * 0.98
        and publisher["maximumScheduleLagMs"] <= 100
    )
    return {
        "scenario": name, "mode": mode, "qos": 1, "payloadBytes": size,
        "topics": topics, **publisher, "received": received,
        "publisherCpuSeconds": round(publisher_cpu, 3),
        "brokerDrops": drops, "expectedTopicCountsAndLengths": exact,
        "publishAndReceiveMs": round(elapsed * 1000, 3),
        "receivedMessagesPerSecond": round(received / elapsed, 2),
        "receivedMiBPerSecond": round(received * size / elapsed / (1024 ** 2), 2),
        "passed": pacing_met and receiver_finished and exact and received == count and drops == 0,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", default=1884, type=int)
    parser.add_argument("--mode", choices=("paced", "ceiling", "both"), default="both")
    parser.add_argument("--seconds", type=int, default=10, help="Duration of each paced scenario")
    parser.add_argument("--runs", type=int, default=1)
    parser.add_argument("--case", action="append", choices=tuple(case[0] for case in CASES), help="Run only the selected scenario(s)")
    parser.add_argument("--rate", type=int, help="Override the paced rate for one selected scenario")
    parser.add_argument("--output", type=Path, help="Save the results as JSON")
    args = parser.parse_args()
    if args.seconds < 1 or args.runs < 1:
        parser.error("--seconds and --runs must be positive")
    if args.rate is not None and (args.rate < 1 or len(args.case or []) != 1 or args.mode == "ceiling"):
        parser.error("--rate requires a positive rate, one --case and a paced run")
    cases = [case for case in CASES if args.case is None or case[0] in args.case]
    if args.rate is not None:
        name, size, topics, _, burst_count = cases[0]
        cases = [(name, size, topics, args.rate, burst_count)]
    modes = ("paced", "ceiling") if args.mode == "both" else (args.mode,)
    help_text = subprocess.run(["mosquitto_sub", "--help"], capture_output=True, text=True, timeout=5).stdout
    subscriber_version = next((line for line in help_text.splitlines() if line.startswith("mosquitto_sub version")), "mosquitto_sub")
    report = {
        "dateUtc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "platform": platform.platform(), "brokerHost": args.host, "brokerPort": args.port,
        "subscriber": subscriber_version,
        "publisher": f"Paho MQTT {version('paho-mqtt')}",
        "publisherInflightMessages": MAX_INFLIGHT_MESSAGES,
        "publisherInflightPayloadBytes": MAX_INFLIGHT_PAYLOAD_BYTES,
        "pacedSeconds": args.seconds, "results": [],
    }
    with connected_publisher(args.host, args.port) as client:
        for run in range(1, args.runs + 1):
            for mode in modes:
                for case in cases:
                    try:
                        result = measure(args.host, args.port, client, case, mode, args.seconds)
                    except (TimeoutError, subprocess.SubprocessError, RuntimeError) as error:
                        result = {"scenario": case[0], "mode": mode, "passed": False, "error": str(error)}
                    result["run"] = run
                    report["results"].append(result)
                    print(json.dumps(result), flush=True)
    if args.output:
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return 0 if all(case["passed"] for case in report["results"]) else 1


if __name__ == "__main__":
    raise SystemExit(main())
