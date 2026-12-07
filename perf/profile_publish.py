"""Time the GPUI publish action while an isolated broker carries incoming traffic."""

import argparse
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from capacity_suite import HOST, Telemetry, percentile, publish, start_broker, stop
from calibrate_publisher import connected_publisher, wait_for_subscriber
from live_broker_publisher import wait_for_ack


def run_case(binary, port, size, directory):
    ready = "profile/ready"
    output = directory / f"subscriber-{size}.txt"
    env = {
        **os.environ,
        "MQTT_MONITOR_CAPACITY_PORT": str(port),
        "MQTT_MONITOR_PROFILE_PUBLISH_BYTES": str(size),
        "MQTT_MONITOR_CAPACITY_EXPANDED": "1",
    }
    with connected_publisher(HOST, port) as control, output.open("wb") as stream:
        wait_for_ack(control.publish(ready, b"ready", qos=1, retain=True))
        with subprocess.Popen([
            "mosquitto_sub", "-h", HOST, "-p", str(port), "-V", "mqttv5", "-q", "1",
            "-t", "profile/#", "-F", "%t %l", "-C", "17", "-W", "20",
        ], stdout=stream, stderr=subprocess.DEVNULL) as sub:
            try:
                with output.open() as reader:
                    wait_for_subscriber(sub, reader, ready)
                with subprocess.Popen([binary], env=env, stdout=subprocess.PIPE,
                                      stderr=subprocess.STDOUT, text=True) as app:
                    telemetry = Telemetry(app, directory / f"publish-{size}.log")
                    try:
                        connected = telemetry.until(lambda row: row["connected"], 8)
                        if not connected or not connected["connected"]:
                            raise RuntimeError("The GPUI probe did not connect")
                        sender, _, _ = publish(port, "capacity/live", 32768, 32, 10000, 2000)
                        sub.wait(timeout=8)
                        last = telemetry.until(lambda row: row["received"] >= 10000, 5)
                        readings = [row for _, row in telemetry.snapshot()]
                    finally:
                        stop(app)
            finally:
                stop(sub)
        wait_for_ack(control.publish(ready, b"", qos=1, retain=True))
    expected = [f"{ready} 5", *([f"profile/outbound {size}"] * 16)]
    if output.read_text().splitlines() != expected:
        raise RuntimeError(f"Incorrect deliveries for {size} B: {output.read_text()}")
    actions = [row for row in readings if row["publishUs"] is not None]
    if len(actions) != 16 or not all(row["publishQueued"] for row in actions):
        raise RuntimeError(f"Incorrect enqueue results for {size} B")
    durations = [row["publishUs"] for row in actions]
    return {
        "payloadBytes": size, "publishAttempts": len(actions), "delivered": 16,
        "draftUs": actions[0]["draftUs"], "actionUs": durations,
        "actionP50Us": percentile(durations, 0.5), "actionP95Us": percentile(durations, 0.95),
        "backgroundSender": sender, "backgroundReceived": last["received"],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", type=Path, required=True)
    parser.add_argument("--port", type=int, default=1886)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    report = []
    with TemporaryDirectory(prefix="mqtt-profile-publish-") as temp:
        directory = Path(temp)
        broker = start_broker(directory, args.port, 20)
        try:
            for size in (256, 32768, 1048576):
                row = run_case(args.target.resolve(), args.port, size, directory)
                report.append(row)
                print(json.dumps(row), flush=True)
                args.output.write_text(json.dumps(report, indent=2) + "\n")
        finally:
            stop(broker)


if __name__ == "__main__":
    main()
