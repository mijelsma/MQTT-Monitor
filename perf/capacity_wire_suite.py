"""Measure the app receive path with a calibrated single-stream MQTT 5 fixture."""

import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import platform
from queue import Empty, Queue
import subprocess
from tempfile import TemporaryDirectory
from threading import Event, Thread
import time

import psutil

from capacity_suite import (
    Case, ROOT, Telemetry, app_command, cpu_seconds, percentile, sample, stop, take_profile, warmed,
)

WIRE = ROOT / "target/capacity/wire-probe"


class Fixture:
    def __init__(self, process, log):
        self.process = process
        self.log = log
        self.events = Queue()
        Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in self.process.stdout:
            self.events.put((time.monotonic(), json.loads(line)))
        self.events.put((time.monotonic(), None))

    def phase(self, phase, seconds, *, on_disconnect=False):
        try:
            stamp, event = self.events.get(timeout=seconds)
        except Empty as error:
            raise TimeoutError(f"Fixture timed out waiting for {phase}.") from error
        if not event or (event["phase"] != phase and not (
            on_disconnect and event["phase"] == "disconnected"
        )):
            diagnostic = self.log.read_text().strip()
            raise RuntimeError(f"Expected {phase} from the fixture, got {event}. {diagnostic}")
        return stamp, event


def load_case(value):
    try:
        workload, topics, seed = value.split(":")
        size, rate = workload.split("x")
        case = Case(int(size), int(rate), int(topics), int(seed))
        if min(case.size, case.topics, case.seed) <= 0 or case.rate < 0:
            raise ValueError
        return case
    except ValueError as error:
        raise argparse.ArgumentTypeError("Use PAYLOAD_BYTESxRATE:TOPICS:SEED with zero rate for maximum pressure") from error


def thread_times(process):
    try:
        return {thread.id: thread.user_time + thread.system_time for thread in process.threads()}
    except psutil.Error:
        return {}


def run_case(label, binary, case, seconds, drain, expanded, scroll, path, profile, seed_bytes,
             sample_interval_ms):
    control_mode = label.partition("-")[0]
    control = control_mode in ("core", "transport")
    expanded = expanded and not control
    scroll = scroll and not control
    row = {
        "target": label, "case": case.label, "requestedSeconds": seconds, "requestedRate": case.rate,
        "payloadBytes": case.size, "liveTopics": case.topics, "seedTopics": case.seed,
        "treeExpanded": expanded if binary else None, "scrolled": scroll if binary else None,
    }
    source_cmd = [
        WIRE, "-seed", str(case.seed), "-seed-size", str(seed_bytes),
        "-topics", str(case.topics), "-size", str(case.size),
        "-rate", str(case.rate), "-duration", f"{seconds}s",
    ]
    error_log = path / "source.log"
    with error_log.open("w") as stderr, subprocess.Popen(
        source_cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=stderr, text=True,
    ) as source:
        fixture = Fixture(source, error_log)
        _, ready = fixture.phase("listening", 5)
        port = ready["port"]
        command, env = (
            app_command(label, binary, port, "", case.seed, expanded, scroll)
            if binary else (
                [WIRE, "-sink", str(port), *(["-fast-sink"] if label == "reference-fast" else [])],
                None,
            )
        )
        if env is not None:
            scene = label.removeprefix("gpui-").partition("@")[0]
            env["MQTT_MONITOR_PROFILE_MODE"] = control_mode if control else scene
        with subprocess.Popen(command, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True) as app:
            telemetry = Telemetry(app, path / "receiver.log") if binary else None
            try:
                fixture.phase("seeded", 30)
                if telemetry:
                    base = telemetry.until(lambda sample: warmed(sample, case.seed, expanded), 15)
                    if not base or base["received"] != case.seed or not warmed(base, case.seed, expanded):
                        raise RuntimeError(f"Seeded tree is not ready for measurement: {base}.")
                    row["initialTreeRows"] = base["visibleRows"]
                    row["initialTopicCount"] = base["topics"]
                receiver_process = psutil.Process(app.pid)
                row["warmReceiverRssBytes"] = receiver_process.memory_info().rss
                source_process = psutil.Process(source.pid)
                before_cpu = cpu_seconds(receiver_process)
                before_source = cpu_seconds(source_process)
                first_threads = thread_times(receiver_process)
                done = Event()
                samples = []
                sampler = Thread(target=sample, args=(receiver_process, samples, done), daemon=True)
                sampler.start()
                task = None
                try:
                    source.stdin.write("s")
                    source.stdin.flush()
                    started, _ = fixture.phase("started", 5)
                    if profile:
                        task = Thread(
                            target=take_profile,
                            args=(app.pid, path / "cpu.sample.txt", sample_interval_ms),
                            daemon=True,
                        )
                        task.start()
                    _, sent = fixture.phase("finished", seconds + 12, on_disconnect=True)
                    if sent["phase"] == "disconnected":
                        latest = telemetry.snapshot()[-1][1] if telemetry else {}
                        return {
                            **row, "error": sent["error"], "sender": sent,
                            "lastObservedReceived": latest.get("received", case.seed) - case.seed,
                            "logs": {item.name: item.read_text()[-2500:] for item in path.glob("*.log")},
                        }
                    send_end = started + sent["sendWindowSeconds"]
                    after_threads = thread_times(receiver_process)
                    result = None
                    if telemetry:
                        wanted = case.seed + sent["sent"]
                        result = telemetry.until(
                            lambda state: state["received"] >= wanted and warmed(state, case.seed, expanded),
                            drain,
                        )
                finally:
                    done.set()
                    sampler.join()
                    if task:
                        task.join(13)
                        row["profileCaptured"] = (path / "cpu.sample.txt").is_file()
                active = [(cpu, rss) for stamp, cpu, rss in samples if stamp <= send_end]
                if not active:
                    raise RuntimeError("No process resource samples during send window")
                hottest = max((cpu - first_threads.get(tid, 0) for tid, cpu in after_threads.items()), default=None)
                row.update({
                    "sender": sent,
                    "measuredReceiverCpuPercent": round((active[-1][0] - before_cpu) * 100 / sent["sendWindowSeconds"], 1),
                    "hottestReceiverThreadCpuPercent": round(hottest * 100 / sent["sendWindowSeconds"], 1)
                    if hottest else None,
                    "sourceCpuPercent": round((cpu_seconds(source_process) - before_source) * 100 / sent["sendWindowSeconds"], 1),
                    "peakReceiverRssBytes": max(rss for _, _, rss in samples),
                })
                if not telemetry:
                    row["received"] = sent["acknowledged"]
                    return row
                rows = telemetry.snapshot()
                active_rows = [(stamp, state) for stamp, state in rows if started <= stamp <= send_end]
                steady = [(stamp, state["received"]) for stamp, state in active_rows if stamp >= started + 1]
                steady_rate = ((steady[-1][1] - steady[0][1]) / (steady[-1][0] - steady[0][0])
                               if len(steady) >= 2 else None)
                received = result["received"] - case.seed
                ready_at = next((stamp for stamp, state in rows if state["received"] >= wanted), None)
                delays = [delay for _, state in active_rows for delay in state["lagUs"]]
                interactions = [elapsed for _, state in active_rows for elapsed in state.get("interactionUs", [])]
                row.update({
                    "received": received, "finalTopics": result["topics"], "finalTreeRows": result["visibleRows"],
                    "untracked": result.get("untracked"),
                    "scene": result.get("profileScene"),
                    "allBranchesExpandedAtEnd": expanded and warmed(result, case.seed, expanded),
                    "fullyExpandedSamples": sum(warmed(state, case.seed, True) for _, state in active_rows),
                    "activeTelemetrySamples": len(active_rows),
                    "scrollJumps": max((state["scrollJumps"] for _, state in active_rows), default=0),
                    "steadyProjectionRate": round(steady_rate, 1) if steady_rate is not None else None,
                    "drainToCompleteMs": round(max(0, ready_at - send_end) * 1000, 1) if ready_at else None,
                    "heartbeatP95DelayUs": percentile(delays, 0.95),
                    "heartbeatMaxDelayUs": max(delays, default=None),
                    "interactionSamplesUs": interactions,
                    "interactionAttempts": max((state.get("interactionAttempts", 0) for _, state in active_rows), default=0),
                    "peakBufferedPayloadBytes": max((state.get("bufferedBytes", 0) for _, state in active_rows), default=0),
                })
                return row
            finally:
                stop(app)
                stop(source)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", action="append", default=[], metavar="NAME=BINARY")
    parser.add_argument("--reference", action="store_true")
    parser.add_argument("--reference-fast", action="store_true")
    parser.add_argument("--case", type=load_case, action="append", required=True)
    parser.add_argument("--seconds", type=int, default=8)
    parser.add_argument("--drain", type=float, default=5)
    parser.add_argument("--runs", type=int, default=1)
    parser.add_argument("--seed-bytes", type=int, default=256)
    parser.add_argument("--collapsed", action="store_true", help="Control run without expanding the tree")
    parser.add_argument("--scroll", action="store_true")
    parser.add_argument("--profile", type=Path, help="Record a separate macOS sample run in this directory")
    parser.add_argument("--sample-interval-ms", type=int, default=1)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    targets = [("reference", None)] if args.reference else []
    if args.reference_fast:
        targets.append(("reference-fast", None))
    for value in args.target:
        label, separator, path = value.partition("=")
        if not (label and separator and path):
            parser.error("--target requires NAME=BINARY.")
        targets.append((label, Path(path).resolve()))
    if not targets or not WIRE.is_file() or min(args.seconds, args.runs, args.drain, args.sample_interval_ms) <= 0:
        parser.error("Build target/capacity/wire-probe, provide a target, and use positive timing values.")
    if not 64 <= args.seed_bytes <= 2048:
        parser.error("--seed-bytes must be between 64 and 2048.")
    if args.scroll and args.collapsed:
        parser.error("--scroll requires the expanded tree.")
    report = {
        "dateUtc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "host": platform.platform(), "qos": 1, "protocol": "MQTT 5",
        "source": "Direct loopback MQTT fixture with verified packet acknowledgements",
        "profileRun": bool(args.profile), "sampleIntervalMs": args.sample_interval_ms if args.profile else None,
        "seedPayloadBytes": args.seed_bytes, "runs": [],
    }
    with TemporaryDirectory(prefix="mqtt-wire-capacity-") as directory:
        for index in range(1, args.runs + 1):
            order = targets if index % 2 else targets[::-1]
            for case in args.case:
                for label, binary in order:
                    path = (args.profile or Path(directory)) / f"{index}-{label}-{case.label.replace(':', '-')}"
                    path.mkdir(parents=True, exist_ok=True)
                    try:
                        row = run_case(label, binary, case, args.seconds, args.drain,
                                       not args.collapsed, args.scroll, path, args.profile, args.seed_bytes,
                                       args.sample_interval_ms)
                    except (OSError, RuntimeError) as error:
                        logs = {item.name: item.read_text()[-2500:] for item in path.glob("*.log")}
                        row = {"target": label, "case": case.label, "error": str(error), "logs": logs}
                    row["run"] = index
                    report["runs"].append(row)
                    print(json.dumps(row), flush=True)
                    args.output.write_text(json.dumps(report, indent=2) + "\n")
    return int(any("error" in row for row in report["runs"]))


if __name__ == "__main__":
    raise SystemExit(main())
