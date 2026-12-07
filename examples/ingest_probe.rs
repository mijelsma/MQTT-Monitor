//! Headless entry point for the same Rust session used by the Apple interface.
use std::io::{self, Write};
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use mqtt_monitor::{BrokerProfile, ConnectionState, MonitorSession, OutlineRequest, Protocol, QoS};

fn main() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [port, filter, count] = args.as_slice() else {
        return Err("Usage: ingest_probe PORT TOPIC_FILTER EXPECTED_MESSAGES".into());
    };
    let expected: u64 = count.parse()?;
    let session = MonitorSession::connect(BrokerProfile {
        host: "127.0.0.1".to_owned(),
        port: port.parse()?,
        protocol: Protocol::Mqtt5,
        filter: filter.to_owned(),
        qos: QoS::AtLeastOnce,
    })?;
    let started = Instant::now();
    let mut connected_at = None;
    let mut revision = None;
    let mut received = 0;
    while started.elapsed() < Duration::from_secs(30) {
        if let Some(view) = session.snapshot(OutlineRequest {
            query: String::new(),
            expanded: Vec::new(),
            offset: 0,
            limit: 500,
            since_revision: revision,
        }) {
            revision = Some(view.revision);
            received = view.received;
            if view.connection == ConnectionState::Connected && connected_at.is_none() {
                connected_at = Some(Instant::now());
                println!("ready");
                io::stdout().flush()?;
            }
            if let Some(connected_at) = connected_at
                && received >= expected
            {
                println!(
                    "{{\"received\":{},\"topics\":{},\"bufferedBytes\":{},\"untrackedMessages\":{},\"elapsedMs\":{}}}",
                    received,
                    view.topics,
                    view.buffered_bytes,
                    view.untracked_messages,
                    connected_at.elapsed().as_millis()
                );
                return Ok(ExitCode::SUCCESS);
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
    eprintln!("Received {received} of {expected} messages before deadline.");
    Ok(ExitCode::FAILURE)
}
