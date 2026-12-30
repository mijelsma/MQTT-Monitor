# Development

For quick type checks, run `cargo check --locked --manifest-path desktop/Cargo.toml`. For a macOS app bundle, choose a profile below. The default is now `dev`.

| Command | Use | Bundle under `target/` |
| --- | --- | --- |
| `dev/build-desktop.sh` | Incremental development | `debug/macos/MQTT Monitor GPUI.app` |
| `dev/build-desktop.sh performance` | Release optimizations with source line information for profiling | `performance/macos/MQTT Monitor GPUI.app` |
| `dev/build-desktop.sh release` | Release with Cargo’s standard optimizations | `gpui/macos/MQTT Monitor GPUI.app` |

For the executable alone, use `cargo build --locked --manifest-path desktop/Cargo.toml --profile performance` or replace `--profile performance` with `--release`. The app bundle requires macOS 15 or later. Other desktop platforms have received less testing.

Run Cargo from this repository so it reads `.cargo/config.toml`. The core, desktop app and Xcode use the same `target/` directory. Cargo stores separate artifacts per profile and platform, so the first build of each will still compile dependencies. Development builds retain file and line information for the app and MQTT core. To debug a dependency, override the dependency in Cargo’s profile settings.

The default limit is six parallel jobs. Override it for one invocation with `CARGO_BUILD_JOBS=4 dev/build-desktop.sh`. To inspect build times, add `--timings` to a Cargo build and open `target/cargo-timings/cargo-timing.html`.

## Local broker tests

Start two Mosquitto instances in separate terminals using `mosquitto -c dev/mosquitto.conf` and `mosquitto -c dev/mosquitto-perf.conf`. Use disposable local brokers on ports 1883 and 1884. The tests publish messages.

```sh
cargo test --locked --test local_broker -- --ignored --test-threads=1
cargo test --locked --manifest-path desktop/Cargo.toml -- --ignored --test-threads=1
```

## Performance

An earlier Rust/GPUI measurement build processed the following message rates on an Apple M1 Pro with 16 GiB RAM:

| Payload size | Live messages processed per second |
| --- | ---: |
| 256 B | 1,466,485 |
| 32 KiB | 120,791 |
| 1 MiB | 4,244 |

These are medians of two short runs per payload size, using MQTT 5 with QoS 1 over a direct local TCP connection. The real monitor window was open with 2,050 topic-tree rows expanded. All frames sent in these runs were acknowledged and processed. The source, connection, payload size, history settings, and hardware affect the result. These measurements predate later changes to broker connections and history, so they are not a benchmark of the current release.
