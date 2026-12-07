# MQTT Monitor met volledig uitgeklapte topicboom

De herhaling met de bijgewerkte Rust-build bevat nieuwe profielen en een gebundelde onafhankelijke ontvanger. De Dart-metingen op deze pagina vormen de vaste referentie. [Nieuwe Rust-resultaten](PERFORMANCE-RECEIVE-TUNING.md)

**Met 2.050 uitgeklapte rijen lag de gemeten Rust-grens voor 32 KiB rond 117.000–121.000 berichten/s.** Dart verwerkte circa 663/s. De mediane live verwerking was daarmee **179,7× zo hoog in Rust**. Beide apps gebruikten dezelfde directe MQTT-testbron, met 32 actieve topics binnen de uitgeklapte boom.

## Verwerkingssnelheid onder maximale belasting

| Payload | Dart / Flutter | Rust / GPUI | Rust t.o.v. Dart | Onafhankelijke referentieontvanger |
| --- | ---: | ---: | ---: | ---: |
| 256 B | 28.828/s | 1.273.714/s | 44,2× | 1.947.033/s |
| 32 KiB | 663/s | 119.124/s | 179,7× | 128.829/s |
| 1 MiB | 21/s | 4.644/s | 218,0× | 4.302/s |

Per rij staat de live verwerking tijdens het zendvenster. De referentie leest de wire-frames en bevestigt de pakket-ID’s. Beide apps waren volledig uitgeklapt tot 2.050 logische rijen. Ze tonen door virtualisatie alleen het zichtbare deel. De proeven van 32 KiB zijn tweemaal uitgevoerd per app en per referentie. De andere payloadgroottes zijn eenmaal uitgevoerd. De 1 MiB-waarde voor Rust is een ondergrens. De onafhankelijke ontvanger haalde daar 4.302/s.

## Waar Rust in deze opstelling verzadigt

| Gevraagd zendtempo | Referentie kon ontvangen | Rust kon ontvangen | Rust verwerkt | Rust-CPU |
| --- | ---: | ---: | ---: | ---: |
| 100.000/s | 99.990/s | 99.994/s | 699.962 | 86,4% |
| 130.000/s | 126.708/s | 120.711/s | 844.992 | 98,5% |

Bij het doeltempo van 130.000/s groeide het verschil tussen gepland en verzonden verkeer richting Rust van 15.154 berichten na 1 s naar 60.146 na 6 s. De verzonden berichten werden allemaal bevestigd en verwerkt. De onafhankelijke ontvanger verwerkte bij hetzelfde doeltempo 886.976 publicaties. De overmaat bleef vóór de app door de begrenzing van de TCP-stroom. Dat geeft de praktische bovengrens van één MQTT-verbinding met QoS 1 voor deze 32 KiB-workload.

Het macOS-profiel toont netwerklezen en pakketverwerking op de MQTT-worker bij deze belasting. De softwarematige wachttijd van de hoofdthreadtimer was in de grensproef 8,3 ms op P95. De stackmeting liep in een afzonderlijke ronde.

## Gelijk zendtempo via Mosquitto

### 32 KiB bij 2.000 berichten/s

| Meetpunt | Dart / Flutter | Rust / GPUI |
| --- | ---: | ---: |
| Live verwerking | 635/s | 2.022/s |
| Verwerkt tot 4 s na de zendpiek | 6.307 / 12.000 | 12.000 / 12.000 |
| Uiteindelijk verwerkt | 12.000 / 12.000 | 12.000 / 12.000 |
| Broker-drops | 0 | 0 |
| Gemiddeld app-CPU | 113,3% | 15,1% |
| Piekgeheugen | 222,0 MiB | 141,3 MiB |
| Hoofdthreadtimer P95 | 4,6 ms | 2,6 ms |

Bij gelijk aangeboden tempo was de live verwerking 3,2× zo hoog in Rust. Dart gebruikte 7,5× zoveel app-CPU.

### 1 MiB bij 128 berichten/s

| Meetpunt | Dart / Flutter | Rust / GPUI |
| --- | ---: | ---: |
| Live verwerking | 21/s | 129/s |
| Verwerkt tot 4 s na de zendpiek | 209 / 768 | 768 / 768 |
| Uiteindelijk verwerkt | 403 / 768 | 768 / 768 |
| Broker-drops | 365 | 0 |
| Gemiddeld app-CPU | 108,1% | 8,6% |
| Piekgeheugen | 292,0 MiB | 143,1 MiB |
| Hoofdthreadtimer P95 | 43,2 ms | 2,5 ms |

Bij gelijk aangeboden tempo was de live verwerking 6,1× zo hoog in Rust. Dart gebruikte 12,6× zoveel app-CPU.

## Grote boom, scrollen en duurproef

| Scenario | Dart / Flutter | Rust / GPUI |
| --- | --- | --- |
| 32 KiB met 30.002 rijen, scrollend onder maximale belasting | 652/s, 28 scrollsprongen, 276,7 MiB | 124.146/s, 31 scrollsprongen, 171,5 MiB |
| 32 KiB via Mosquitto bij 2.000/s, scrollend door 2.050 rijen | 12.000 verwerkt, 22 scrollsprongen | 12.000 verwerkt, 23 scrollsprongen |
| 256 B via Mosquitto bij 8.000/s, scrollend tijdens topicgroei | 48.000 verwerkt, 48.002 rijen, 0 broker-drops | 48.000 verwerkt, 48.002 rijen, 0 broker-drops |
| 32 KiB gedurende 35 s met 30.002 rijen | Geen overeenkomstige duurproef | 100.000/s, 3.499.996 verwerkt, 169,0 MiB piek |

Bij scrollen door 30.002 rijen was Rust 190,6× zo snel in live verwerking. De duurproef bleef op 83,7% app-CPU, met een P95 van 2,6 ms voor de hoofdthreadtimer. Rust verwerkte alle 3.499.996 verzonden berichten.

## Meetopstelling en herhalen

Apple M1 Pro met 16 GiB RAM en macOS 27.2.1. Dart draaide als Flutter-profielbuild. Rust draaide als GPUI-releasebuild. Beide builds tonen de echte monitor. Een meetoptie zet de boom open en telt de uitgeklapte rijen. Voor scrollen springt de meetbuild ongeveer viermaal per seconde naar een andere positie zodra er meetverkeer binnenkomt.

De directe fixture draait alleen op loopback en stuurt MQTT 5-pakketten met QoS 1 over dezelfde ontvangroute als de normale app. Hiermee meten we de ontvangende app los van de routering en extra socket van Mosquitto. De snelheidsfactor is de verhouding tussen de twee live verwerkingssnelheden. 100% CPU komt overeen met één volledig bezette core. P95 betreft extra wachttijd op een hoofdthreadtimer, gemeten met een interval van 50 ms.

```sh
mkdir -p target/capacity
go build -o target/capacity/wire-probe perf/capacity/wire/{main,receiver}.go
CARGO_TARGET_DIR="$PWD/target/gpui" cargo build --locked --release \
  --features capacity-probe --manifest-path desktop/Cargo.toml
python -B perf/capacity_wire_suite.py --reference \
  --target gpui=target/gpui/release/mqtt-monitor-desktop \
  --case 32768x130000:32:2048 --seconds 7 --output /tmp/mqtt-expanded-wire.json
```

De volledige JSON bevat bevestigde aantallen, rijaantallen, scrollsprongen, geheugen, CPU en de losse tijdstappen van de grensproef. [Ruwe meetdata](perf/expanded-capacity-macos-2026-12-06.json) · [Eerdere Mosquitto-metingen en bouwinstructies voor Dart](PERFORMANCE.md)
