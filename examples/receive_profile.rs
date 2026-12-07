//! Matched receive-path controls for the capacity profiler.
use std::io::{self, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use mqtt_monitor::{BrokerProfile, ConnectionState, MonitorSession, OutlineRequest, Protocol, QoS};
use rumqttc::v5::mqttbytes::{QoS as WireQoS, v5::Packet};
use rumqttc::v5::{AsyncClient, Event, MqttOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("MQTT_MONITOR_CAPACITY_PORT")?.parse()?;
    let mode = std::env::var("MQTT_MONITOR_PROFILE_MODE")?;
    match mode.as_str() {
        "transport" => {
            let receive_buffer = std::env::var("MQTT_MONITOR_PROFILE_RECV_BUFFER_BYTES")
                .ok()
                .map(|value| value.parse())
                .transpose()?;
            transport(port, receive_buffer)
        }
        "core" => core(port),
        _ => Err("expected transport or core control".into()),
    }
}

fn transport(port: u16, receive_buffer: Option<u32>) -> Result<(), Box<dyn std::error::Error>> {
    let received = AtomicU64::new(0);
    let (ready, connected) = mpsc::sync_channel(0);
    thread::scope(|scope| {
        let received = &received;
        scope.spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("MQTT runtime");
            runtime.block_on(async move {
                let mut options = MqttOptions::new("profile-transport", "127.0.0.1", port);
                options.set_keep_alive(Duration::from_secs(15));
                options.set_max_packet_size(Some(8 * 1024 * 1024));
                if let Some(size) = receive_buffer {
                    let mut network = rumqttc::NetworkOptions::new();
                    network.set_tcp_recv_buffer_size(size);
                    options.set_network_options(network);
                }
                let (client, mut events) = AsyncClient::new(options, 8);
                client
                    .try_subscribe("capacity/#", WireQoS::AtLeastOnce)
                    .expect("subscribe");
                let mut count = 0;
                loop {
                    match events.poll().await {
                        Ok(Event::Incoming(Packet::SubAck(_))) => {
                            ready.send(()).expect("observer");
                        }
                        Ok(Event::Incoming(Packet::Publish(message))) => {
                            std::hint::black_box(
                                std::str::from_utf8(&message.topic).expect("topic"),
                            );
                            count += 1;
                            received.store(count, Ordering::Relaxed);
                        }
                        Ok(_) => {}
                        Err(error) => {
                            eprintln!("MQTT transport control ended: {error}");
                            std::process::exit(1);
                        }
                    }
                }
            });
        });
        connected.recv()?;
        loop {
            report(received.load(Ordering::Relaxed), 0, 0, true)?;
            thread::sleep(Duration::from_millis(250));
        }
    })
}

fn core(port: u16) -> Result<(), Box<dyn std::error::Error>> {
    let session = MonitorSession::connect(BrokerProfile {
        host: "127.0.0.1".into(),
        port,
        filter: "capacity/#".into(),
        protocol: Protocol::Mqtt5,
        qos: QoS::AtLeastOnce,
    })?;
    loop {
        let state = session
            .snapshot(OutlineRequest {
                query: String::new(),
                expanded: Vec::new(),
                offset: 0,
                limit: 0,
                since_revision: None,
            })
            .expect("unconditional snapshot");
        report(
            state.received,
            state.topics,
            state.untracked_messages,
            state.connection == ConnectionState::Connected,
        )?;
        thread::sleep(Duration::from_millis(250));
    }
}

fn report(received: u64, topics: u32, untracked: u64, connected: bool) -> io::Result<()> {
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "{{\"probe\":true,\"received\":{received},\"topics\":{topics},\"visibleRows\":0,\"scrollJumps\":0,\"lagUs\":[],\"untracked\":{untracked},\"connected\":{connected}}}"
    )?;
    out.flush()
}
