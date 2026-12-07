//! High-throughput, bounded MQTT 5 publisher for the loopback capacity suite.
use std::io;
use std::time::Duration;

use bytes::Bytes;
use rumqttc::NetworkOptions;
use rumqttc::v5::mqttbytes::QoS;
use rumqttc::v5::mqttbytes::v5::{Packet, PubAckReason};
use rumqttc::v5::{AsyncClient, Event, MqttOptions};
use tokio::time::{Instant, sleep_until};

const INFLIGHT_BYTES: usize = 32 * 1024 * 1024;
const MAX_REQUESTS: usize = 512;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [port, prefix, bytes, topics, count, rate] = args.as_slice() else {
        return Err("Usage: publish_probe PORT PREFIX PAYLOAD_BYTES TOPICS COUNT RATE".into());
    };
    let port = port.parse()?;
    let size: usize = bytes.parse()?;
    let topics: u64 = topics.parse()?;
    let count: u64 = count.parse()?;
    let rate: u64 = rate.parse()?;
    let header = b"{\"value\":21.5,\"reading\":\"";
    let tail = b"\"}";
    if !(header.len() + tail.len()..=4 * 1024 * 1024).contains(&size) || topics == 0 || count == 0 {
        return Err("Invalid message size, topic count or message count.".into());
    }
    let mut payload = vec![b'x'; size];
    payload[..header.len()].copy_from_slice(header);
    payload[size - tail.len()..].copy_from_slice(tail);
    let payload = Bytes::from(payload);

    let mut network = NetworkOptions::new();
    network.set_tcp_nodelay(true);
    let mut options = MqttOptions::new(
        format!("capacity-publisher-{}", std::process::id()),
        "127.0.0.1",
        port,
    );
    options.set_network_options(network);
    options.set_keep_alive(Duration::from_secs(15));
    let pending = (INFLIGHT_BYTES / size).clamp(1, MAX_REQUESTS);
    let (client, mut events) = AsyncClient::new(options, pending);
    if !matches!(events.poll().await?, Event::Incoming(Packet::ConnAck(_))) {
        return Err("Expected MQTT CONNACK from loopback broker.".into());
    }

    let start = Instant::now();
    let prefix = prefix.clone();
    let producer = tokio::spawn(async move {
        let mut max_lag = Duration::ZERO;
        // Tokio's timer batches messages at sub-millisecond spacing. Absolute
        // deadlines keep that batching from lowering the target average rate.
        for index in 0..count {
            let topic = format!("{prefix}/device-{:05}", index % topics);
            if rate > 0 {
                let deadline = start + Duration::from_secs_f64(index as f64 / rate as f64);
                if Instant::now() < deadline {
                    sleep_until(deadline).await;
                }
                max_lag = max_lag.max(Instant::now().saturating_duration_since(deadline));
            }
            client
                .publish_bytes(topic, QoS::AtLeastOnce, false, payload.clone())
                .await?;
        }
        Ok::<_, rumqttc::v5::ClientError>(max_lag)
    });
    let mut acknowledged = 0;
    while acknowledged < count {
        if let Event::Incoming(Packet::PubAck(ack)) = events.poll().await? {
            if !matches!(
                ack.reason,
                PubAckReason::Success | PubAckReason::NoMatchingSubscribers
            ) {
                return Err(io::Error::other(format!("PUBACK rejected: {:?}", ack.reason)).into());
            }
            acknowledged += 1;
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    let max_lag = producer.await??.as_secs_f64() * 1_000.0;
    let rate = acknowledged as f64 / elapsed;
    let mb_s = rate * size as f64 / (1024.0 * 1024.0);
    println!(
        "{{\"sent\":{acknowledged},\"sendWindowMs\":{:.3},\"acknowledgedMessagesPerSecond\":{rate:.2},\"acknowledgedMiBPerSecond\":{mb_s:.2},\"maximumScheduleLagMs\":{max_lag:.3}}}",
        elapsed * 1_000.0,
    );
    Ok(())
}
