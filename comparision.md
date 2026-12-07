# MQTT Monitor op macOS · Flutter versus Rust

Meting van 6 december 2026 op een Apple M1 Pro met 16 GiB RAM en macOS 27.2.1. De originele app is gebouwd vanaf commit `aad4d89` met Flutter 3.41.4 en Dart 3.11.1. De huidige Rust-app gebruikt GPUI 0.2.2. Beide zijn macOS-releasebuilds met meettelemetrie in het echte monitorvenster.

Sinds deze vergelijking ververst de Rust-build scrollresultaten, zoekresultaten en berichtdetails direct na de handeling. De aparte A/B-meting bevat de reactietijden, doorvoercontrole en de geheugenproef met 1 MiB. [Reactietijd onder belasting](PERFORMANCE-RESPONSIVENESS.md)

## Maximale live doorvoer via directe MQTT-verbinding

De bron stuurt zonder ingestelde tempolimiet naar elke app. Beide apps ontvingen en bevestigden alle werkelijk verzonden frames. De uitkomst geldt voor deze combinatie van bron, TCP-stack en ontvanger. In de resourcekolommen staat **Flutter / Rust**.

| Payload | Flutter live/s | Rust live/s | Rust / Flutter | App-CPU | Piek-RSS | Timer P95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 256 B | 28.665 | 1.369.146 | **47,8×** | 105,6% / 99,2% | 160,0 / 116,7 MiB | 4,70 / 2,56 ms |
| 32 KiB | 658 | 111.341 | **169,2×** | 109,8% / 96,6% | 188,3 / 149,0 MiB | 3,91 / 8,76 ms |
| 1 MiB | 21,5 | 4.335 | **202,1×** | 106,5% / 90,9% | 262,6 / 161,7 MiB | 43,26 / 2,57 ms |

Bij 32 KiB verwerkte Rust in de twee runs **108.857 en 113.825 berichten/s**, tegenover **656 en 660/s** bij Flutter. Gedeeld door de live snelheid komt het proces-CPU-gebruik in dit scenario neer op ongeveer **8,7 ms CPU per 1.000 berichten** voor Rust en **1,67 s** voor Flutter. De Rust-timer varieerde bij deze maximale belasting van **2,81 tot 14,72 ms op P95**, tegenover 3,59 tot 4,24 ms voor Flutter. Bij het vaste tempo van 100.000/s bleef de Rust-timer rond 2,5 ms op P95.

### Scrollen door 30.002 uitgeklapte rijen

| Meetpunt, 32 KiB zonder tempolimiet | Flutter | Rust |
| --- | ---: | ---: |
| Live verwerkt per seconde | 648 | 118.467 |
| Verzonden en volledig verwerkt | 5.312 | 938.560 |
| App-CPU | 115,0% | 97,8% |
| Piek-RSS | 247,8 MiB | 169,1 MiB |
| Timer P95 | 4,08 ms | 2,56 ms |
| Uitgevoerde scrollsprongen | 28 | 31 |

In deze afzonderlijke proef van één run per app was de live doorvoer van Rust **182,7×** die van Flutter.

## Gelijk zendtempo via Mosquitto

De bron hield in beide apps het aangegeven tempo. Getallen met een schuine streep staan in de volgorde **Flutter / Rust**. Aantallen zijn opgeteld over twee zendvensters van 6 seconden per app.

| Workload | Live verwerkt/s | Verzonden per app | Verwerkt binnen 4 s na de zending | Uiteindelijk verwerkt | Broker-drops |
| --- | ---: | ---: | ---: | ---: | ---: |
| 256 B · 8.000/s | 8.005 / 7.972 | 96.000 | 96.000 / 96.000 | 96.000 / 96.000 | 0 / 0 |
| 32 KiB · 400/s | 400 / 396 | 4.800 | 4.800 / 4.800 | 4.800 / 4.800 | 0 / 0 |
| 32 KiB · 2.000/s | 646 / 1.979 | 24.000 | 12.823 / 24.000 | 24.000 / 24.000 | 0 / 0 |
| 1 MiB · 128/s | 21,1 / 128,0 | 1.536 | 409 / 1.536 | 803 / 1.536 | 733 / 0 |

Bij 32 KiB en 2.000/s verwerkte Rust tijdens het zenden **3,1× zoveel berichten per seconde**. Na de laatste brokerbevestiging was de eindstand zichtbaar na mediaan **12,38 s bij Flutter en 0,17 s bij Rust**. Beide apps verwerkten uiteindelijk alles. Bij 1 MiB en 128/s was de live verhouding **6,1×**. In die proef vulde de wachtrij van Mosquitto voor Flutter zich en registreerde de broker alle 733 ontbrekende publicaties als drops.

### Procesresources bij hetzelfde tempo

| Workload | Flutter CPU | Rust CPU | Flutter piek-RSS | Rust piek-RSS | Flutter timer P95 | Rust timer P95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 256 B · 8.000/s | 63,3% | 8,6% | 155,7 MiB | 116,0 MiB | 0,42 ms | 2,57 ms |
| 32 KiB · 400/s | 84,3% | 5,3% | 172,4 MiB | 127,4 MiB | 0,70 ms | 2,61 ms |
| 32 KiB · 2.000/s | 109,3% | 9,6% | 186,3 MiB | 134,9 MiB | 4,25 ms | 2,80 ms |
| 1 MiB · 128/s | 105,5% | 8,3% | 257,7 MiB | 125,3 MiB | 43,36 ms | 2,57 ms |

Bij 32 KiB en 2.000/s gebruikte Rust **91% minder app-CPU en 28% minder piekgeheugen**. Bij 1 MiB en 128/s was dat respectievelijk **92% en 51%**. In de twee lichtere proeven had de Flutter-timer een lagere P95. Bij 1 MiB was de P95-timervertraging voor Flutter circa 17× die van Rust.

In rust, met de gevulde boom en zonder testverkeer, was het mediane RSS **138,3 MiB bij Flutter** en **115,4 MiB bij Rust**. In de korte rustmetingen gebruikten beide apps rond 1% van één core.

## Langere Rust-proef en opslaggrenzen

Dezelfde Rust-meetbuild hield **100.000 berichten/s bij 32 KiB** in twee proeven van 16 seconden vol. Alle 3.199.991 publicaties werden verwerkt. De app gebruikte 82,1–85,7% CPU, piekte op 147,1–149,8 MiB en hield de P95-timervertraging op 2,53–2,56 ms. Zonder tempolimiet bereikte de lokale keten in deze langere proeven 115.830 en 121.279/s. De zender zat daar vrijwel het hele zendvenster in socketwrites. De runs meten één TCP-verbinding en leggen de snelheid van de gezamenlijke testopstelling vast. [Langere Rust-proef en gegevens per run](PERFORMANCE-TRANSPORT-HEADROOM.md)

| Grens of instelling | Flutter | Rust |
| --- | --- | --- |
| Historie tijdens de meting | Laatste 5 berichten per topic | Gedeeld archief van maximaal 2.048 eerdere berichten en 8 MiB aan payloads |
| Nieuwste payloads | De gewone topicstore van de app | 64 MiB gedeeld budget |
| Omvang topicboom | In de scrollproef zijn 30.000 topics gevolgd | 100.000 knopen en 16 MiB budget voor topicnamen. In de unieke-topicproef waren 99.997 knopen concrete topics |
| Ontvangen bij grote pakketten | 1 MiB getest via MQTT 5 | 1 MiB getest via MQTT 5. De client configureert een ontvangstgrens van 8 MiB per MQTT-pakket |
| Dashboard per bron | Buiten deze gepaarde doorvoertest | Maximaal 80 nieuwe records per leesopdracht. Payloads boven 64 KiB leveren geen waarde voor de grafiek |

Als Rust een boomgrens bereikt, telt de sessie nieuwe berichten verder mee en meldt de monitor voor hoeveel berichten een eigen topicrij ontbreekt. Als het payloadbudget vol is, kan het systeem oudere payloads verwijderen terwijl de metadata blijft staan. De ruwe geheugenwaarden gelden voor de geteste retentie-instellingen. [Topicstore](src/topics.rs) · [MQTT-sessie](src/session.rs) · [Unieke-topicproef](PERFORMANCE-OPTIMIZATION.md)

## Meetmethode

- **Gelijk zendtempo.** Mosquitto 2.0.20 op loopback met MQTT 5, QoS 1, 20 in-flight berichten en een wachtrij van maximaal 32.768 berichten of 256 MiB per subscriber. De publisher telt brokerbevestigingen. De app-teller wordt vier seconden na het zendvenster gelezen en nogmaals na het inlopen van de achterstand binnen het meetbudget. De broker registreert zijn eigen drops.
- **Maximale belasting.** Een directe MQTT 5-testbron stuurt QoS 1-frames via één lokale TCP-verbinding, zo snel als de ontvanger kan volgen. De ingestelde zendduur is acht seconden. De bron controleert elk PUBACK-pakket-ID. Live doorvoer komt uit de periodieke app-teller tijdens het zendvenster. Bij maximale belasting bepaalt ook de testbron hoeveel verkeer de app aangeboden krijgt.
- **Resources.** CPU is gemiddeld procesgebruik tijdens het zenden. 100% is één volledig gebruikte core. Piek-RSS is het hoogst bemonsterde residente procesgeheugen tijdens zenden en afhandelen. De rustmeting volgt na het vullen van de boom, vóór het zenden. De P95-waarde meet extra wachttijd op een hoofdthreadtimer van 50 ms. De timer geeft een indicatie van eventloopvertraging. Klik-tot-frame, GPU-verbruik en energie vragen hun eigen metingen.
- **Scherm en herhaling.** Beide monitorvensters tonen een uitgeklapte boom met 2.050 logische rijen, met uitzondering van de afzonderlijke scrollproef. Flutter draait op 800 × 600 punten, GPUI op 920 × 660. Per standaardscenario zijn er twee runs per app in wisselende volgorde. Tabellen tonen medianen, behalve waar aantallen worden opgeteld of een bereik wordt vermeld. Snelheidsfactoren zijn berekend met de ongeronde medianen. De vergelijking geldt voor macOS. Voor fysieke iPads, Windows en Linux zijn er nog geen gepaarde releasecijfers.

De directe vergelijking meet twee volledige MQTT-monitoren met hun eigen implementatie en bewaarbeleid. Beide uitvoerbare bestanden draaiden als arm64. De Flutter-meetbundel gebruikt 51,4 MiB op schijf en bevat ook een Intel-build. De lokale arm64-GPUI-bundel gebruikt 19,7 MiB.

## Meetbestanden en herhalen

De JSON bevat de tellingen, tijdvensters, grondwaarden en buildhashes per run. Dezelfde meettools staan in de repository. [Ruwe meetdata](perf/comparison-macos-2026-12-06.json) · [Mosquitto-runner](perf/capacity_suite.py) · [Directe MQTT-runner](perf/capacity_wire_suite.py)

Bouw de Flutter-meetapp in een aparte kopie van de originele repository. Gebruik `perf/capacity/dart_probe.dart` als `lib/capacity_probe.dart` en bouw met `flutter build macos --release --target lib/capacity_probe.dart`. Stel `DART_APP` in op het uitvoerbare bestand in de meetbundel. Installeer de Python-dependencies uit `perf/requirements.txt`.

```sh
cargo build --locked --release --example publish_probe
CARGO_TARGET_DIR="$PWD/target/gpui" cargo build --locked --release \
  --manifest-path desktop/Cargo.toml --features capacity-probe
mkdir -p target/capacity
go build -o target/capacity/wire-probe perf/capacity/wire/{main,receiver}.go

python -B perf/capacity_suite.py --expanded --seconds 6 --runs 2 \
  --target "dart=$DART_APP" --target gpui=target/gpui/release/mqtt-monitor-desktop \
  --case 256x8000:32:2048 --case 32768x400:32:2048 \
  --case 32768x2000:32:2048 --case 1048576x128:8:2048 \
  --output /tmp/mqtt-comparison-broker.json

python -B perf/capacity_wire_suite.py --seconds 8 --drain 10 --runs 2 \
  --target "dart=$DART_APP" --target gpui=target/gpui/release/mqtt-monitor-desktop \
  --case 256x0:32:2048 --case 32768x0:32:2048 --case 1048576x0:8:2048 \
  --output /tmp/mqtt-comparison-direct.json

python -B perf/capacity_wire_suite.py --seconds 8 --drain 10 --scroll \
  --target "dart=$DART_APP" --target gpui=target/gpui/release/mqtt-monitor-desktop \
  --case 32768x0:32:30000 --output /tmp/mqtt-comparison-scroll.json
```
