"""Send paced MQTT benchmark traffic from a process outside the app."""

import argparse
from collections import deque
import json
from queue import Empty, Queue
import socket
from threading import Event, Thread
import time

from paho.mqtt import client as mqtt
import psutil


MAX_INFLIGHT_MESSAGES = 512
MAX_INFLIGHT_PAYLOAD_BYTES = 32 * 1024 ** 2


def wait_for_ack(publication):
    publication.wait_for_publish(timeout=10)
    if not publication.is_published():
        raise TimeoutError("Broker did not acknowledge a publication")


def sample_process(process, stop, rss_samples):
    while not stop.is_set():
        rss_samples.append(process.memory_info().rss)
        stop.wait(0.1)


def cpu_seconds(process):
    times = process.cpu_times()
    return times.user + times.system


def publish_workload(client, topic_prefix, request):
    size = request["bytes"]
    count = request["count"]
    rate = request["rate"]
    topic_count = request["topics"]
    dwell = request.get("idleSeconds", 0)
    binary = request.get("binary", False)
    if binary:
        padding = b"\x00\xff\xfe\x80" * ((size + 3) // 4)
        suffix = b""
    else:
        padding = b"x" * size
        suffix = b'"}'
    padding = memoryview(padding)
    window = min(MAX_INFLIGHT_MESSAGES, max(1, MAX_INFLIGHT_PAYLOAD_BYTES // max(1, size)))
    pending = deque()
    max_schedule_lag = 0.0
    started = time.monotonic()
    for sequence in range(count):
        if rate:
            deadline = started + sequence / rate
            delay = deadline - time.monotonic()
            if delay > 0:
                time.sleep(delay)
            max_schedule_lag = max(max_schedule_lag, time.monotonic() - deadline)
        sent_us = time.time_ns() // 1000
        device = sequence % topic_count
        if binary:
            header = f"{sequence},{sent_us}\n".encode("ascii")
            marker = b""
        else:
            header = f'{{"seq":{sequence},"sentUs":{sent_us},"value":{sequence},"body":"'.encode("ascii")
            marker = f'payloadprobe-{request["name"]}'.encode("ascii") if device == 0 else b""
        payload = b"".join((header, marker, padding[:size - len(header) - len(marker) - len(suffix)], suffix))
        topic = f"{topic_prefix}/device-{device:04}"
        pending.append(client.publish(topic, payload, qos=1))
        if len(pending) >= window:
            wait_for_ack(pending.popleft())
    for publication in pending:
        wait_for_ack(publication)
    if dwell:
        time.sleep(dwell)
    elapsed = time.monotonic() - started
    result = {
        "sent": count,
        "sendWindowMs": round(elapsed * 1000, 3),
        "acknowledgedMessagesPerSecond": round(count / elapsed, 2),
        "acknowledgedMiBPerSecond": round(count * size / elapsed / (1024 ** 2), 2),
    }
    if rate:
        result["targetMessagesPerSecond"] = rate
        result["maximumScheduleLagMs"] = round(max_schedule_lag * 1000, 3)
    return result


def run_workload(client, root, request, measure_process):
    name = request["name"]
    prefix = f"{root}/data/{name}"
    process = psutil.Process(request["pid"]) if measure_process else None
    stop_sampling = Event()
    rss_samples = []
    if process:
        cpu_before = cpu_seconds(process)
        sampler = Thread(target=sample_process, args=(process, stop_sampling, rss_samples))
        sampler.start()
    try:
        result = publish_workload(client, prefix, request)
    finally:
        stop_sampling.set()
        if process:
            sampler.join()
    if process:
        rss_samples.append(process.memory_info().rss)
        result.update(
            appCpuSeconds=round(cpu_seconds(process) - cpu_before, 3),
            peakSampledAppRssBytes=max(rss_samples),
            appRssSamples=len(rss_samples),
        )
    report = (f"{prefix}/done", json.dumps(result))
    send_report(client, report)
    print(f"{root}/{name} {json.dumps(result)}", flush=True)
    return report


def send_report(client, report):
    topic, payload = report
    wait_for_ack(client.publish(topic, payload, qos=1))


def publisher_client():
    client = mqtt.Client(mqtt.CallbackAPIVersion.VERSION2, protocol=mqtt.MQTTv311)
    client.max_inflight_messages_set(MAX_INFLIGHT_MESSAGES)
    client.max_queued_messages_set(MAX_INFLIGHT_MESSAGES * 2)

    def on_socket_open(connection, userdata, network_socket):
        network_socket.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

    client.on_socket_open = on_socket_open
    return client


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run-id", required=True, help="Same unique ID as MQTT_BENCHMARK_RUN_ID in the app")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=1883)
    parser.add_argument("--no-process-metrics", action="store_true", help="Use when the app runs on a separate device")
    args = parser.parse_args()
    root = f"mqtt-monitor-bench/{args.run_id}"
    requests = Queue()
    ready = Event()
    client = publisher_client()

    def on_connect(connection, userdata, flags, reason, properties):
        if not reason.is_failure:
            connection.subscribe(f"{root}/+/request", qos=1)

    def on_subscribe(connection, userdata, mid, reasons, properties):
        if all(not reason.is_failure for reason in reasons):
            ready.set()

    def on_message(connection, userdata, message):
        requests.put(message)

    client.on_connect = on_connect
    client.on_subscribe = on_subscribe
    client.on_message = on_message
    client.connect(args.host, args.port)
    client.loop_start()
    try:
        if not ready.wait(5):
            raise TimeoutError("No SUBACK from the benchmark broker")
        print(f"Ready on {args.host}:{args.port} for {root}", flush=True)
        report = None
        report_retries = 0
        while True:
            try:
                message = requests.get(timeout=3 if report_retries else None)
            except Empty:
                # The subscriber's queue can also drop the completion marker.
                send_report(client, report)
                report_retries -= 1
                continue
            request = json.loads(message.payload)
            report = run_workload(client, message.topic.removesuffix("/request"), request, not args.no_process_metrics)
            report_retries = 15
    except KeyboardInterrupt:
        return
    finally:
        client.disconnect()
        client.loop_stop()


if __name__ == "__main__":
    main()
