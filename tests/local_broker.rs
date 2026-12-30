use std::io::Write;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use mqtt_monitor::{
    BrokerConnection, BrokerProfile, BrowserOptions, ConnectionState, MatchMode, MonitorSession,
    OutlineRequest, Protocol, QoS, SearchScope, Subscription,
};

#[test]
#[ignore = "requires Mosquitto on 127.0.0.1:1884"]
fn repeated_messages_appear_in_history_and_open_with_their_original_payload() {
    let prefix = format!("mqtt-monitor-history-test/{}", std::process::id());
    let topic = format!("{prefix}/value");
    let session = MonitorSession::connect_with(BrokerConnection {
        host: "127.0.0.1".into(),
        port: 1884,
        protocol: Protocol::Mqtt5,
        client_id: None,
        random_client_id_suffix: true,
        username: None,
        password: None,
        tls: None,
        subscriptions: vec![Subscription {
            filter: format!("{prefix}/#"),
            qos: QoS::AtLeastOnce,
            history_limit: Some(10),
        }],
    })
    .unwrap();
    wait_until(|| session.connection_state() == ConnectionState::Connected);
    for (index, payload) in ["first", "second", "third"].iter().enumerate() {
        session
            .publish(
                topic.clone(),
                payload.as_bytes().to_vec(),
                QoS::AtLeastOnce,
                false,
            )
            .unwrap();
        wait_until(|| {
            session
                .snapshot(outline(&prefix))
                .is_some_and(|view| view.received == index as u64 + 1)
        });
    }
    let row = session
        .snapshot(outline(&topic))
        .unwrap()
        .rows
        .pop()
        .unwrap();
    let history = session.history_preview(row.id, None).unwrap();
    assert_eq!(history.entries.len(), 3);
    for (entry, (expected, number)) in
        history
            .entries
            .iter()
            .zip([("third", 3), ("second", 2), ("first", 1)])
    {
        assert_eq!(entry.preview.as_deref(), Some(expected));
        assert_eq!(entry.message.topic_sequence, number);
        assert_eq!(
            session
                .payload(row.id, entry.message.sequence)
                .unwrap()
                .as_slice(),
            expected.as_bytes()
        );
    }
    session.disconnect();
    wait_until(|| session.connection_state() == ConnectionState::Disconnected);
    assert_eq!(
        session.history_preview(row.id, None).unwrap().entries.len(),
        3
    );
}

#[test]
#[ignore = "requires Mosquitto on 127.0.0.1:1884 and the mosquitto_pub CLI"]
fn mqtt5_preserves_large_payloads() {
    round_trip(Protocol::Mqtt5, "mqttv5");
}

#[test]
#[ignore = "requires Mosquitto on 127.0.0.1:1884 and the mosquitto_pub CLI"]
fn mqtt311_preserves_large_payloads() {
    round_trip(Protocol::Mqtt311, "mqttv311");
}

#[test]
#[ignore = "requires Mosquitto on 127.0.0.1:1883 and :1884"]
fn two_brokers_keep_independent_history_when_one_disconnects() {
    let prefix = format!("mqtt-monitor-multi-test/{}", std::process::id());
    let start = |port| {
        MonitorSession::connect(BrokerProfile {
            host: "127.0.0.1".to_owned(),
            port,
            protocol: Protocol::Mqtt5,
            filter: format!("{prefix}/#"),
            qos: QoS::AtLeastOnce,
        })
        .unwrap()
    };
    let first = start(1883);
    let second = start(1884);
    wait_until(|| first.connection_state() == ConnectionState::Connected);
    wait_until(|| second.connection_state() == ConnectionState::Connected);

    first
        .publish(
            format!("{prefix}/first"),
            b"one".to_vec(),
            QoS::AtLeastOnce,
            false,
        )
        .unwrap();
    second
        .publish(
            format!("{prefix}/second"),
            b"two".to_vec(),
            QoS::AtLeastOnce,
            false,
        )
        .unwrap();
    wait_until(|| first.snapshot(outline("")).unwrap().received == 1);
    wait_until(|| second.snapshot(outline("")).unwrap().received == 1);

    let first_id = first
        .snapshot(outline("first"))
        .unwrap()
        .rows
        .last()
        .unwrap()
        .id;
    first.disconnect();
    wait_until(|| first.connection_state() == ConnectionState::Disconnected);
    second
        .publish(
            format!("{prefix}/second"),
            b"three".to_vec(),
            QoS::AtLeastOnce,
            false,
        )
        .unwrap();
    wait_until(|| second.snapshot(outline("")).unwrap().received == 2);
    assert_eq!(first.snapshot(outline("")).unwrap().received, 1);
    assert_eq!(first.history(first_id, None).unwrap().entries.len(), 1);
    second.disconnect();
}

fn round_trip(protocol: Protocol, publisher_protocol: &str) {
    let prefix = format!(
        "mqtt-monitor-test/{}/{publisher_protocol}",
        std::process::id()
    );
    let session = MonitorSession::connect(BrokerProfile {
        host: "127.0.0.1".to_owned(),
        port: 1884,
        protocol,
        filter: format!("{prefix}/#"),
        qos: QoS::AtLeastOnce,
    })
    .expect("start local MQTT worker");
    wait_until(|| {
        session
            .snapshot(outline(&prefix))
            .is_some_and(|view| view.connection == ConnectionState::Connected)
    });

    for (index, size) in [32 * 1024, 128 * 1024, 1024 * 1024].into_iter().enumerate() {
        let topic = format!("{prefix}/device-{index}");
        let mut bytes = vec![b'a'; size];
        if index == 2 {
            bytes[0] = 0xff;
            bytes[size - 1] = 0;
        }
        publish(publisher_protocol, &topic, &bytes);
        wait_until(|| {
            session
                .snapshot(outline(&topic))
                .is_some_and(|view| view.received == index as u64 + 1)
        });
        let view = session.snapshot(outline(&topic)).unwrap();
        let row = view.rows.last().unwrap();
        let detail = session.detail(row.id, None).unwrap();
        assert!(session.detail(row.id, Some(detail.revision)).is_none());
        assert_eq!(detail.topic, topic);
        assert_eq!(detail.payload_size, size as u64);
        assert_eq!(detail.qos, QoS::AtLeastOnce);
        assert_eq!(detail.binary, index == 2);
        assert!(detail.truncated);
        assert_eq!(session.payload(row.id, detail.sequence).unwrap(), bytes);
    }

    let topic = format!("{prefix}/sensor/reading");
    let mut large_json = b"{\"temperature\":23.7}".to_vec();
    large_json.resize(32 * 1024, b' ');
    session
        .publish(topic.clone(), large_json.clone(), QoS::AtLeastOnce, false)
        .expect("enqueue publish on the monitored connection");
    wait_until(|| session.snapshot(outline("")).unwrap().received == 4);
    let results = session
        .browse(
            outline("SENSOR 23.7"),
            BrowserOptions {
                scope: SearchScope::Both,
                match_mode: MatchMode::AllWords,
                expand_all: false,
            },
        )
        .unwrap();
    let row = results.rows.last().unwrap();
    assert_eq!(row.label, "reading");
    let id = row.id;
    let original = session.detail(id, None).unwrap();
    session
        .publish(topic.clone(), b"42".to_vec(), QoS::AtLeastOnce, false)
        .unwrap();
    wait_until(|| session.snapshot(outline("")).unwrap().received == 5);
    let history = session.history(id, None).unwrap();
    assert_eq!(history.entries.len(), 2);
    assert_eq!(history.entries[1].sequence, original.sequence);
    assert_eq!(
        session.detail_at(id, original.sequence).unwrap().topic,
        topic
    );
    assert_eq!(session.payload(id, original.sequence).unwrap(), large_json);
    assert_eq!(
        session.chart_samples(topic.clone(), 0)[1]
            .payload
            .as_deref(),
        Some(b"42".as_slice())
    );
    session.clear_topics();
    assert!(session.snapshot(outline("")).unwrap().rows.is_empty());
    session
        .publish(topic.clone(), b"43".to_vec(), QoS::AtLeastOnce, false)
        .unwrap();
    wait_until(|| session.snapshot(outline("")).unwrap().received == 1);
    let new_id = session
        .snapshot(outline(&topic))
        .unwrap()
        .rows
        .last()
        .unwrap()
        .id;
    assert!(session.detail(new_id, None).unwrap().sequence > original.sequence);

    session.disconnect();
    wait_until(|| {
        session
            .snapshot(outline(&prefix))
            .is_some_and(|view| view.connection == ConnectionState::Disconnected)
    });
}

#[test]
#[ignore = "requires Mosquitto on 127.0.0.1:1884"]
fn clearing_retained_notifies_listeners_and_stops_replay() {
    for (protocol, name) in [(Protocol::Mqtt311, "311"), (Protocol::Mqtt5, "5")] {
        let topic = format!("retained-{name}-{}", std::process::id());
        let connect = || {
            let client = MonitorSession::connect(BrokerProfile {
                host: "127.0.0.1".into(),
                port: 1884,
                protocol,
                filter: topic.clone(),
                qos: QoS::AtLeastOnce,
            })
            .unwrap();
            wait_until(|| client.connection_state() == ConnectionState::Connected);
            client
        };
        let publisher = connect();
        publisher
            .publish(topic.clone(), b"old".to_vec(), QoS::AtLeastOnce, true)
            .unwrap();
        wait_until(|| publisher.snapshot(outline("")).unwrap().received == 1);
        let listener = connect();
        wait_until(|| listener.snapshot(outline("")).unwrap().received == 1);
        let id = listener.snapshot(outline("")).unwrap().rows[0].id;
        let message = listener.detail(id, None).unwrap();
        assert!(message.retained);
        assert!(
            !listener
                .clear_retained_if_current(topic.clone(), id, message.sequence + 1)
                .unwrap()
        );
        assert_eq!(listener.snapshot(outline("")).unwrap().topics, 1);
        assert!(
            listener
                .clear_retained_if_current(topic.clone(), id, message.sequence)
                .unwrap()
        );
        assert!(listener.snapshot(outline("")).unwrap().rows.is_empty());
        wait_until(|| listener.snapshot(outline("")).unwrap().received == 2);
        assert!(listener.detail(id, None).is_none());
        assert!(listener.snapshot(outline(&topic)).unwrap().rows.is_empty());
        wait_until(|| publisher.snapshot(outline("")).unwrap().received == 2);
        let other_id = publisher.snapshot(outline("")).unwrap().rows[0].id;
        assert_eq!(publisher.detail(other_id, None).unwrap().payload_size, 0);
        let fresh = connect();
        publisher
            .publish(topic.clone(), b"live".to_vec(), QoS::AtLeastOnce, false)
            .unwrap();
        wait_until(|| fresh.snapshot(outline("")).unwrap().received > 0);
        wait_until(|| listener.snapshot(outline("")).unwrap().topics == 1);
        assert_eq!(
            listener.detail(id, None).unwrap().preview.as_deref(),
            Some("live")
        );
        let snapshot = fresh.snapshot(outline("")).unwrap();
        assert_eq!(snapshot.received, 1);
        assert_eq!(
            fresh
                .detail(snapshot.rows[0].id, None)
                .unwrap()
                .preview
                .as_deref(),
            Some("live")
        );
        fresh.disconnect();
        listener.disconnect();
        publisher.disconnect();
    }
}

fn outline(query: &str) -> OutlineRequest {
    OutlineRequest {
        query: query.to_owned(),
        expanded: vec![],
        offset: 0,
        limit: 32,
        since_revision: None,
    }
}

fn wait_until(mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "local broker did not reach the expected state"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn publish(protocol: &str, topic: &str, bytes: &[u8]) {
    let mut child = Command::new("mosquitto_pub")
        .args([
            "-h",
            "127.0.0.1",
            "-p",
            "1884",
            "-V",
            protocol,
            "-q",
            "1",
            "-t",
            topic,
            "-s",
        ])
        .stdin(Stdio::piped())
        .spawn()
        .expect("start mosquitto_pub");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(bytes)
        .expect("send test payload");
    assert!(child.wait().unwrap().success());
}
