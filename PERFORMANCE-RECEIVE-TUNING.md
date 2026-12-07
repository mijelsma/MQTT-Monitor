# Herhaling van de Rust-doorvoerproef met uitgeklapte topicboom

De drie workloads gebruiken dezelfde directe MQTT 5-testbron, QoS 1, loopback en 2.050 uitgeklapte rijen als de eerdere Dart–Rust-vergelijking. De app toont het echte monitorvenster. Dart is voor deze ronde niet opnieuw gedraaid. De Dart-referentiewaarden uit de oorspronkelijke reeks gebruiken 28.828,4/s, 663,0/s en 21,3/s als noemer. [Oorspronkelijke metingen](PERFORMANCE-EXPANDED.md)

## Profiel vóór de wijziging

| Payload | Steekproeven op de MQTT-worker | Socket lezen | Allocatie of verplaatsing in de MQTT-ontvangbuffer | Topicstore en retentie |
| --- | ---: | ---: | ---: | ---: |
| 256 B | 2.310 | 11,0% | < 0,1% | 19,9% |
| 32 KiB | 2.096 | 70,0% | 5,6% | 4,1% |
| 1 MiB | 2.048 | 75,0% | 0,8% | 0,6% |

Bij 256 B vielen 233 van de 2.310 stacksamples direct in het verwijderen en toevoegen van sleutels aan de gesorteerde payloadvolgorde. Tijdens regelmatige updates op dezelfde topics kostte elke vervanging twee boomoperaties. De nieuwe code houdt dezelfde ouderdomsvolgorde bij via de stabiele topic-ID's. Verplaatsen van een payload en het verwijderen van de oudste payload kosten een vast aantal bewerkingen. De payloadbudgetten en het gedrag van de historie zijn gelijk. Een regressietest controleert de volgorde bij vervanging en evictie.

De referentievariant leest de wire-frames in grotere blokken en stuurt PUBACKs gebundeld terug. Hij valideert de topicvorm en pakket-ID-volgorde en bevestigt een frame pas nadat de volledige payload is gelezen. Deze ontvanger houdt geen monitor- of topicstaat bij. De bestaande referentie is ook apart gemeten.

De percentages zijn exclusieve stackwaarnemingen, inclusief wachttijd. macOS `sample` beïnvloedt de doorvoer. De snelheden voor de vergelijking komen uit runs zonder stackprofiler.

## Nieuwe vergelijking met de eerder gemeten Dart-build

| Payload | Dart / Flutter, eerdere meting | Rust / GPUI, nieuwe meting | Rust sneller |
| --- | ---: | ---: | ---: |
| 256 B | 28.828/s | **1.466.485/s** | **50,9×** |
| 32 KiB | 663/s | **120.791/s** | **182,2×** |
| 1 MiB | 21/s | **4.244/s** | **199,3×** |

De tabel gebruikt de mediaan van twee runs per grootte. Zoals in de eerdere tabel gebruikt Rust de live app-teller tijdens het zendvenster. De ontvangstcontrole vergelijkt daarnaast het werkelijk geschreven aantal frames met de PUBACKs en de eindteller van de app.

## A/B op dezelfde machine

| Payload | Rust vóór → na | Verschil in live doorvoer | Gemiddelde CPU vóór → na | Piek-RSS vóór → na |
| --- | ---: | ---: | ---: | ---: |
| 256 B | 1.274.736 → 1.466.485/s | **+15,0%** | 101,9% → 102,4% | 116,4 → 116,2 MiB |
| 32 KiB | 121.769 → 120.791/s | −0,8% | 98,7% → 98,3% | 151,2 → 149,6 MiB |
| 1 MiB | 4.348 → 4.244/s | −2,4% | 90,9% → 92,0% | 164,2 → 159,0 MiB |

De eerste reeks liep in de volgorde oude en nieuwe build. De tweede draaide de volgorde om. De zendvensters waren 6 s voor 256 B en 1 MiB en 8 s voor 32 KiB. 100% CPU komt overeen met één core.

De winst zit bij kleine payloads. Bij 32 KiB liggen de live snelheden dicht bij elkaar. De 1 MiB-runs hebben overlappende uitkomsten. De oudere tabel haalde 4.644/s en deze herhaling kwam lager uit, ook met de ongewijzigde Rust-build. De hogere belasting van de ontvangende socket blijft zichtbaar in de profielen.

De afzonderlijke proef met `TCP_NODELAY` leverde met de nieuwe opslag bij 256 B 761.222/s op. Bij 32 KiB haalde die variant 111.262/s. De bovenstaande nieuwe build gebruikt de normale TCP-instellingen.

## Onafhankelijke ontvangers

| Payload | Bestaande referentie | Gebundelde referentie |
| --- | ---: | ---: |
| 256 B | 1.922.292/s | **3.984.321/s** |
| 32 KiB | **125.866/s** | 86.149/s |
| 1 MiB | **4.095/s** | 3.893/s |

De gebundelde ontvanger haalt bij 256 B **2,07×** de doorvoer van de bestaande referentie. Bij grotere payloads leest de bestaande ontvanger sneller. De referentiecijfers meten door de testbron gevalideerde MQTT-bevestigingen per seconde. Ze laten per grootte zien wat de lokale opstelling met een onafhankelijke ontvanger kan leveren. Bij 1 MiB haalde de monitor meer dan beide referenties. Dat begrenst de conclusie die uit deze referentieruns over de maximale beschikbare zendstroom kan worden getrokken.

## Profiel na de wijziging

| Payload | Waarnemingen direct in de oude payloadvolgorde vóór | Waarnemingen direct in de oude payloadvolgorde na |
| --- | ---: | ---: |
| 256 B | 90 / 907 | 0 / 847 |
| 32 KiB | 28 / 2.096 | 0 / 1.815 |
| 1 MiB | 1 / 2.048 | 0 / 1.759 |

Voor 256 B zijn beide profielen herhaald met een interval van 3 ms, nadat de eerste na-opname met 1 ms tegen de profiler-timeout liep. De metingen voor 32 KiB en 1 MiB gebruiken 1 ms. Socketlezen vormde na de wijziging bij die twee groottes respectievelijk 67,5% en 68,7% van de workerwaarnemingen. De verandering in de payloadvolgorde haalde werk uit de topicstore. Het grootste tijdsaandeel bij grote pakketten zat nog op de ontvangsocket.

Bij een gelijk werkelijk tempo van ongeveer 600.000 berichten/s van 256 B daalde de mediane CPU van 68,4% naar 62,8%. Dat komt neer op **1,14 naar 1,05 ms CPU per 1.000 berichten**, een daling van 8,2%. De hoogste zendtempos zijn apart herhaald met beide builds en beide referentieontvangers. Alle volledige Rust-proeven sloten met **geschreven frames = PUBACKs = verwerkt** en 2.050 uitgeklapte rijen.

## Herhalen

```sh
mkdir -p target/capacity
go build -o target/capacity/wire-probe perf/capacity/wire/{main,receiver}.go
CARGO_TARGET_DIR="$PWD/target/gpui" cargo build --locked --release \
  --features capacity-probe --manifest-path desktop/Cargo.toml

python -B perf/capacity_wire_suite.py --reference --reference-fast \
  --target gpui=target/gpui/release/mqtt-monitor-desktop \
  --case 256x0:32:2048 --case 1048576x0:8:2048 --seconds 6 --runs 2 \
  --output /tmp/mqtt-receive-sizes.json

python -B perf/capacity_wire_suite.py --reference --reference-fast \
  --target gpui=target/gpui/release/mqtt-monitor-desktop \
  --case 32768x0:32:2048 --seconds 8 --runs 2 --output /tmp/mqtt-receive-32k.json
```

Voor een afzonderlijke stackopname krijgt de suite `--profile PAD`. Het sample-interval is instelbaar met `--sample-interval-ms`. [Ruwe runs en uitsplitsing per thread](perf/receive-tuning-macos-2026-12-06.json) · [Originele stackopnamen](target/receive-tuning)
