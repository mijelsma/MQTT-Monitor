"""Measure MQTT 5/QoS 1 capacity of the desktop apps on an isolated loopback broker."""

import argparse
from dataclasses import dataclass
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import platform
import shutil
import socket
import subprocess
from tempfile import TemporaryDirectory
from threading import Condition, Event, Thread
import time
from uuid import uuid4

import psutil

from calibrate_publisher import broker_drops, connected_publisher, verify_received, wait_for_subscriber
from live_broker_publisher import cpu_seconds, wait_for_ack

HOST = "127.0.0.1"
ROOT = Path(__file__).resolve().parents[1]
PUBLISHER = ROOT / "target/release/examples/publish_probe"


@dataclass(frozen=True)
class Case:
    size: int
    rate: int
    topics: int
    seed: int = 0

    @property
    def label(self):
        return f"{self.size}x{self.rate}:{self.topics}:{self.seed}"


def case_from_arg(value):
    try:
        workload, topics, *seed = value.split(":")
        size, rate = workload.split("x")
        case = Case(int(size), int(rate), int(topics), int(seed[0]) if seed else 0)
        if min(case.size, case.rate, case.topics) < 1 or case.seed < 0 or len(seed) > 1:
            raise ValueError
        return case
    except ValueError as error:
        raise argparse.ArgumentTypeError("Use PAYLOAD_BYTESxRATE:TOPICS[:SEED_TOPICS]") from error


def publish(port, prefix, size, topics, count, rate):
    started = time.monotonic()
    publisher = [PUBLISHER, str(port), prefix, str(size), str(topics), str(count), str(rate)]
    timed = platform.system() == "Darwin"
    if timed:
        publisher = ["/usr/bin/time", "-p", *publisher]
    run = subprocess.run(
        publisher, check=True, text=True, capture_output=True,
        timeout=max(30, 2 * count / rate + 15),
    )
    ended = time.monotonic()
    report = json.loads(run.stdout)
    if timed:
        times = dict(line.split() for line in run.stderr.splitlines() if line.startswith(("user ", "sys ")))
        report["cpuSeconds"] = float(times["user"]) + float(times["sys"])
    return report, started, ended


class Telemetry:
    def __init__(self, process, log):
        self.process = process
        self.condition = Condition()
        self.rows = []
        self.eof = False
        self.thread = Thread(target=self._read, args=(log,), daemon=True)
        self.thread.start()

    def _read(self, log):
        with log.open("w") as debug:
            for line in self.process.stdout:
                try:
                    row = json.loads(line)
                    if isinstance(row, dict) and row.get("probe"):
                        with self.condition:
                            self.rows.append((time.monotonic(), row))
                            self.condition.notify_all()
                        continue
                except ValueError:
                    pass
                debug.write(line)
                debug.flush()
        with self.condition:
            self.eof = True
            self.condition.notify_all()

    def until(self, condition, timeout):
        with self.condition:
            self.condition.wait_for(
                lambda: self.eof or (self.rows and condition(self.rows[-1][1])),
                timeout=timeout,
            )
            if self.eof:
                raise RuntimeError(f"App stopped before expected telemetry (exit {self.process.poll()}).")
            return self.rows[-1][1] if self.rows else None

    def snapshot(self):
        with self.condition:
            return self.rows.copy()


def sample(process, samples, done):
    while not done.is_set():
        try:
            samples.append((time.monotonic(), cpu_seconds(process), process.memory_info().rss))
        except psutil.NoSuchProcess:
            return
        done.wait(0.05)



def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(3)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def percentile(samples, ratio):
    if not samples:
        return None
    samples = sorted(samples)
    return samples[round((len(samples) - 1) * ratio)]


def app_command(label, binary, port, query, seed, expanded, scroll):
    env = {
        "MQTT_MONITOR_CAPACITY_PORT": str(port),
        "MQTT_MONITOR_CAPACITY_QUERY": query,
        "MQTT_MONITOR_CAPACITY_SEED": str(seed),
        "MQTT_MONITOR_CAPACITY_EXPANDED": str(int(expanded)),
        "MQTT_MONITOR_CAPACITY_SCROLL": str(int(scroll)),
    }
    command = [binary, str(port), query] if label.startswith("dart") else [binary]
    return command, {**os.environ, **env}


def warmed(row, seed, expanded):
    return row["received"] >= seed and row.get("scenarioReady", True) and (
        not expanded or row.get("visibleRows") == row["topics"] + 2
    )


def replay(label, binary, case, seconds, port, drain, settle, directory, profile, broker,
           expanded, scroll):
    # The benchmark implementations read only isolated settings.
    seed = (case.seed or case.topics) if expanded else (case.seed or 1)
    query = "capacity" if case.seed and not expanded else ""
    command, env = app_command(label, binary, port, query, seed, expanded, scroll)
    with subprocess.Popen(command, env=env, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, text=True) as app:
        try:
            telemetry = Telemetry(app, directory / f"{label}-{uuid4().hex[:8]}.log")
            if not (telemetry.until(lambda row: row["connected"], 20) or {}).get("connected"):
                raise RuntimeError(f"{label} did not connect.")
            if expanded:
                publish(port, "capacity/live", 256, seed, seed, 6_000)
            elif case.seed:
                publish(port, "capacity/seed", 256, seed, seed, 6_000)
            else:
                publish(port, "capacity/warmup", 256, 1, 1, 1)
            base = telemetry.until(lambda row: warmed(row, seed, expanded), 15)
            if not base or base["received"] != seed or not warmed(base, seed, expanded):
                raise RuntimeError(f"{label} warm-up incomplete: {base}.")
            app_process = psutil.Process(app.pid)
            drops_before = broker_drops(HOST, port)
            time.sleep(0.5)
            idle_cpu = cpu_seconds(app_process)
            idle_rss = app_process.memory_info().rss
            idle_start = time.monotonic()
            time.sleep(0.75)
            idle_cpu_pct = (cpu_seconds(app_process) - idle_cpu) / (time.monotonic() - idle_start) * 100
            before_cpu = cpu_seconds(app_process)
            samples = []
            done = Event()
            sampler = Thread(target=sample, args=(app_process, samples, done), daemon=True)
            sampler.start()
            profiler = None
            try:
                if profile:
                    path = directory / f"{label}-{case.label.replace(':', '-')}.sample.txt"
                    profiler = Thread(target=take_profile, args=(app.pid, path), daemon=True)
                    profiler.start()
                count = case.rate * seconds
                broker_cpu_before = cpu_seconds(broker)
                sender, started, send_end = publish(port, "capacity/live", case.size, case.topics, count, case.rate)
                broker_cpu = cpu_seconds(broker) - broker_cpu_before
                result = telemetry.until(lambda row: row["received"] >= seed + count, drain)
                # $SYS counters are published once a second. Only the test
                # receiver subscribes to the workload on this broker.
                time.sleep(max(0, 1.15 - (time.monotonic() - send_end)))
                drops = broker_drops(HOST, port) - drops_before
                expected = seed + count - drops
                final = telemetry.until(lambda row: row["received"] >= expected, settle)
            finally:
                done.set()
                sampler.join()
                if profiler:
                    profiler.join(13)
            rows = telemetry.snapshot()
            during = [lag for stamp, row in rows if started <= stamp <= send_end for lag in row["lagUs"]]
            before_end = max((row["received"] for stamp, row in rows if stamp <= send_end), default=seed)
            steady = [(stamp, row["received"]) for stamp, row in rows
                      if started + 1 <= stamp <= send_end]
            steady_rate = ((steady[-1][1] - steady[0][1]) / (steady[-1][0] - steady[0][0])
                           if len(steady) >= 2 else None)
            active_samples = [(stamp, cpu, rss) for stamp, cpu, rss in samples if stamp <= send_end]
            cpu = max((cpu for _, cpu, _ in active_samples), default=before_cpu) - before_cpu
            total_cpu = max((cpu for _, cpu, _ in samples), default=before_cpu) - before_cpu
            received = final["received"] - seed
            first_complete = next((stamp for stamp, row in rows if row["received"] >= seed + count), None)
            first_accounted = next((stamp for stamp, row in rows if row["received"] >= expected), None)
            return {
                "target": label, "case": case.label, "payloadBytes": case.size,
                "requestedRate": case.rate, "requestedSeconds": seconds,
                "topics": case.topics, "seedTopics": seed if expanded else case.seed,
                "treeExpanded": expanded, "scrolled": scroll,
                "initialTreeRows": base.get("visibleRows"), "finalTreeRows": final.get("visibleRows"),
                "allBranchesExpandedAtEnd": not expanded or warmed(final, seed, expanded),
                "scrollJumps": max((row.get("scrollJumps", 0) for stamp, row in rows
                                    if stamp <= send_end), default=0),
                "sender": sender, "received": received, "latestAtSendEnd": before_end - seed,
                "receivedAfterDrainBudget": result["received"] - seed,
                "steadyProjectionRate": round(steady_rate, 1) if steady_rate is not None else None,
                "brokerDrops": drops, "unaccountedAtEnd": count - received - drops,
                "trackedTopics": final["topics"],
                "idleRssBytes": idle_rss, "idleCpuPercent": round(idle_cpu_pct, 1),
                "peakRssBytes": max((rss for _, _, rss in samples), default=idle_rss),
                "rssAtStartMidEndBytes": [min(active_samples, key=lambda point: abs(point[0] - phase))[2]
                                         for phase in (started, (started + send_end) / 2, send_end)]
                if active_samples else [],
                "brokerCpuPercentWhileSending": round(broker_cpu * 100 / (send_end - started), 1),
                "cpuSecondsWhileSending": round(cpu, 3),
                "cpuSecondsIncludingDrain": round(total_cpu, 3),
                "meanCpuPercentWhileSending": round(cpu * 100 / (send_end - started), 1),
                "heartbeatSamplesDuringSend": len(during),
                "heartbeatP95DelayUs": percentile(during, 0.95),
                "heartbeatMaxDelayUs": max(during, default=None),
                "drainToCompleteMs": round(max(0, first_complete - send_end) * 1_000, 1)
                if first_complete is not None else None,
                "drainToAccountedMs": round(max(0, first_accounted - send_end) * 1_000, 1)
                if first_accounted is not None else None,
            }
        finally:
            stop(app)


def take_profile(pid, path, interval_ms=1):
    time.sleep(0.75)
    with path.with_suffix(".log").open("w") as log:
        try:
            subprocess.run(
                ["sample", str(pid), "4", str(interval_ms), "-file", path],
                stdout=log, stderr=subprocess.STDOUT, timeout=12, check=False,
            )
        except subprocess.TimeoutExpired:
            log.write("The macOS sampler timed out before finishing the stack report.\n")


def calibrate(case, seconds, port, directory, broker):
    prefix = f"capacity/calibration/{uuid4().hex}"
    ready = f"{prefix}/ready"
    count = case.rate * seconds
    drops_before = broker_drops(HOST, port)
    path = directory / f"subscriber-{uuid4().hex[:8]}.txt"
    with connected_publisher(HOST, port) as control, path.open("wb") as target:
        wait_for_ack(control.publish(ready, b"ready", qos=1, retain=True))
        with subprocess.Popen([
            "mosquitto_sub", "-h", HOST, "-p", str(port), "-V", "mqttv5", "-q", "1",
            "--nodelay", "-t", f"{prefix}/#", "-F", "%t %l", "-C", str(count + 1), "-W", str(seconds * 2 + 20),
        ], stdout=target, stderr=subprocess.DEVNULL) as sub:
            try:
                with path.open() as reader:
                    wait_for_subscriber(sub, reader, ready)
                broker_before = cpu_seconds(broker)
                sender, started, ended = publish(port, prefix, case.size, case.topics, count, case.rate)
                broker_cpu = cpu_seconds(broker) - broker_before
                try:
                    sub.wait(4)
                except subprocess.TimeoutExpired:
                    pass
            finally:
                stop(sub)
        wait_for_ack(control.publish(ready, b"", qos=1, retain=True))
    with path.open() as reader:
        received, exact = verify_received(reader, prefix, ready, case.size, count, case.topics)
    time.sleep(1.15)
    return {
        "target": "reference", "case": case.label, "payloadBytes": case.size,
        "requestedRate": case.rate, "requestedSeconds": seconds,
        "topics": case.topics, "seedTopics": case.seed,
        "sender": sender, "received": received, "allTopicCountsAndLengths": exact,
        "brokerDrops": broker_drops(HOST, port) - drops_before,
        "brokerCpuPercentWhileSending": round(broker_cpu * 100 / (ended - started), 1),
    }


def start_broker(directory, port, inflight):
    executable = shutil.which("mosquitto") or "/opt/homebrew/sbin/mosquitto"
    # Match the established broker queue limits while isolating the live apps.
    config = directory / "mosquitto.conf"
    base = (ROOT / "dev/mosquitto-perf.conf").read_text().replace("listener 1884", f"listener {port}", 1)
    config.write_text(f"{base}max_inflight_messages {inflight}\n")
    with socket.socket() as test:
        test.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        test.bind((HOST, port))
    with (directory / "mosquitto.log").open("w") as log:
        broker = subprocess.Popen([executable, "-c", config], stdout=log, stderr=subprocess.STDOUT)
    for _ in range(50):
        if broker.poll() is not None:
            raise RuntimeError(f"Dedicated broker failed to start. See {directory / 'mosquitto.log'}")
        try:
            with socket.create_connection((HOST, port), timeout=0.1):
                return broker
        except OSError:
            time.sleep(0.1)
    stop(broker)
    raise RuntimeError("Dedicated broker did not open a loopback listener.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", action="append", default=[], metavar="NAME=BINARY")
    parser.add_argument("--reference", action="store_true", help="Run the independent libmosquitto subscriber")
    parser.add_argument("--case", type=case_from_arg, action="append", required=True)
    parser.add_argument("--seconds", type=int, default=8)
    parser.add_argument("--runs", type=int, default=1)
    parser.add_argument("--drain", type=float, default=4.0)
    parser.add_argument("--settle", type=float, default=18.0, help="Extra allowance to drain retained broker traffic")
    parser.add_argument("--port", type=int, default=1886)
    parser.add_argument("--broker-inflight", type=int, default=20)
    parser.add_argument("--expanded", action="store_true", help="Preload and expand the full tree before sending")
    parser.add_argument("--scroll", action="store_true", help="Jump across the expanded tree while receiving")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--profile", type=Path, help="Record a separate macOS sample run in this directory")
    args = parser.parse_args()
    targets = []
    for target in args.target:
        label, separator, binary = target.partition("=")
        if not (label and separator and binary):
            parser.error("--target requires NAME=BINARY.")
        targets.append((label, binary))
    if not targets and not args.reference:
        parser.error("Provide a target or the reference.")
    if min(args.seconds, args.runs, args.drain, args.settle, args.broker_inflight) <= 0:
        parser.error("Timing values and broker in-flight limit must be positive.")
    if args.scroll and not args.expanded:
        parser.error("--scroll requires --expanded.")
    for case in args.case:
        if case.topics > case.rate * args.seconds:
            parser.error("The run must contain at least one message per topic.")
    if not PUBLISHER.is_file():
        parser.error(f"Build the release publish_probe example first ({PUBLISHER}).")

    with TemporaryDirectory(prefix="mqtt-capacity-") as temp:
        directory = Path(temp)
        if args.profile:
            directory = args.profile
            directory.mkdir(parents=True, exist_ok=True)
        broker = start_broker(directory, args.port, args.broker_inflight)
        broker_process = psutil.Process(broker.pid)
        report = {
            "dateUtc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
            "host": platform.platform(), "qos": 1, "protocol": "MQTT 5",
            "publisher": "Rust publish_probe (rumqttc)", "profileRun": bool(args.profile),
            "brokerInflightMessages": args.broker_inflight, "drainBudgetSeconds": args.drain,
            "additionalSettleBudgetSeconds": args.settle,
            "runs": [],
        }
        try:
            for run in range(1, args.runs + 1):
                for case in args.case:
                    by_run = targets if run % 2 else targets[::-1]
                    for label, binary in ([("reference", None)] if args.reference else []) + by_run:
                        try:
                            if binary is None:
                                result = calibrate(case, args.seconds, args.port, directory, broker_process)
                            else:
                                result = replay(
                                    label, Path(binary).resolve(), case, args.seconds, args.port,
                                    args.drain, args.settle, directory, args.profile, broker_process,
                                    args.expanded, args.scroll,
                                )
                        except (RuntimeError, OSError, subprocess.SubprocessError) as error:
                            logs = {item.name: item.read_text()[-2000:] for item in directory.glob(f"{label}-*.log")}
                            result = {"target": label, "case": case.label, "error": str(error), "logs": logs}
                        result["run"] = run
                        report["runs"].append(result)
                        print(json.dumps(result), flush=True)
                        args.output.write_text(json.dumps(report, indent=2) + "\n")
        finally:
            stop(broker)
    return int(any("error" in row for row in report["runs"]))


if __name__ == "__main__":
    raise SystemExit(main())
