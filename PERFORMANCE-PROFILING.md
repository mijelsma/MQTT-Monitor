# Profiel van de MQTT-ontvangst op macOS

De optimalisatieronde erna lost de History-crash op en vergelijkt de kosten van History en payloadzoeken met deze versie. [Optimalisatieresultaten](PERFORMANCE-OPTIMIZATION.md)

De herhaling bij gelijk zendtempo vergelijkt de CPU- en geheugenkosten opnieuw, inclusief proeven met gegroepeerde verwerking en socketbuffers. [Nieuwe meting per 1.000 berichten](PERFORMANCE-FIXED-RATE.md)

De metingen gebruiken de Rust/GPUI-releasecode op de M1 Pro. De profielruns gebruiken afzonderlijke meetbuilds, testdata en een loopbackbroker.

## Doorvoer en berichttelling

De directe testbron schrijft MQTT 5-publicaties met QoS 1 op een loopbackverbinding. Hij controleert de volgorde van de PUBACK-pakket-ID's. De app rapporteert daarnaast het aantal berichten dat de topicstore verwerkt. De referentie leest geldige frames, slaat de payloadinhoud over en bevestigt de pakket-ID's. De volle app bewaart recente payloads, werkt topic- en berichttellers bij en projecteert de boom naar het venster.

| Doeltempo, 32 KiB | Referentie werkelijk verzonden/s | Rust werkelijk verzonden/s | Rust verzonden = bevestigd = verwerkt |
| --- | ---: | ---: | ---: |
| 100.000/s, run 1 | 99.992 | 99.999 | 599.994 |
| 100.000/s, run 2 | 99.993 | 99.994 | 599.984 |
| 155.000/s, run 1 | 125.216 | 100.671 | 604.096 |
| 155.000/s, run 2 | 124.880 | 114.317 | 685.952 |

Bij 155.000/s lag de mediaan op **125.048/s voor de referentie en 107.494/s voor GPUI**. De referentie haalde 1,16× het tempo van GPUI. De bron bracht in beide gevallen vrijwel alle zes seconden door in socketwrites. Voor deze workload was de applicatiezijdige in-flight-limiet geen beperkende factor. De beoogde publicaties boven het werkelijk geschreven aantal bleven vóór de ontvanger. In de vier Rust-runs kwam ieder verzonden bericht in de topicstore terecht.

De metingen zijn twee gepaarde herhalingen per tempo, zonder stackprofiler en met 2.050 uitgeklapte rijen. De spreiding 100.671–114.317/s is onderdeel van de uitkomst. Ze begrenst de precisie van elk opgegeven maximum.

Een tweede serie op 155.000/s gaf medianen van **125.836/s voor de referentie, 108.934/s voor de transportcontrole, 118.868/s voor de kern en 116.253/s voor GPUI**. De twee referentieruns spreidden van 114.248 tot 137.425/s. In één gepaarde run lag de volledige GPUI-app voor op de referentie. De volgorde van de losse controles onder maximale druk is gevoelig voor de gezamenlijke belasting van bron en ontvanger. Gebruik de vergelijking bij gelijk tempo om extra CPU-kosten per laag te schatten. In een aanvullende verzadigingsrun met 1 MiB kwamen referentie en GPUI op respectievelijk 4.485 en 4.047/s uit, met alle daadwerkelijk verzonden frames bevestigd.

## Kosten per laag bij hetzelfde tempo

| 32 KiB, circa 65.000 berichten/s | Gemiddeld proces-CPU | CPU-tijd per 1.000 berichten | Piek-RSS |
| --- | ---: | ---: | ---: |
| Onafhankelijke Go-ontvanger | 51,4% | 7,91 ms | 4,6 MiB |
| Rust met dezelfde rumqttc-client, zonder topicstore | 48,5% | 7,46 ms | 17,5 MiB |
| Rust-kern met boom en retentie, zonder venster | 55,6% | 8,56 ms | 51,3 MiB |
| Volledige GPUI-app, boom open | 64,3% | 9,89 ms | 141,3 MiB |

Het verschil tussen de opeenvolgende Rust-controles komt in deze run neer op circa 1,10 ms CPU per 1.000 berichten voor topicstore en retentie, en 1,33 ms voor de extra werkzaamheden van de volledige app. Het zijn verschillen tussen processen bij hetzelfde tempo. De tijden omvatten geen wachttijd en zijn geen per-berichtlatenties.

Bij 256 B op gelijke maximale druk haalde de referentie 1,80 miljoen/s, de transportcontrole 1,68 miljoen/s, de kern 1,28 miljoen/s en GPUI 1,26 miljoen/s. Daar is de domeinverwerking een groter deel van de keten. Bij 1 MiB en 700/s bereikten de vier processen hetzelfde tempo. GPUI gebruikte 30,7% CPU en 149,1 MiB piek-RSS in die run.

## Waar de MQTT-worker tijd doorbrengt

| Door macOS `sample` waargenomen op de GPUI-MQTT-worker | 32 KiB, overbelasting | 256 B, overbelasting |
| --- | ---: | ---: |
| Socket lezen | 70,4% | 10,1% |
| MQTT-framing en protocolwerk | 11,5% | 47,3% |
| Ontvangbuffer uitbreiden, alloceren of verplaatsen | 6,1% | 0,0% |
| Topicstore en retentie | 3,6% | 18,7% |
| Eventwacht en overige stacks | 8,3% | 23,9% |

De 2.005 en 2.268 waarnemingen zijn exclusief ingedeeld per stack. Ze geven een verdeling van de waargenomen tijd op de worker, inclusief wachttijd. Het profilerproces beïnvloedde de doorvoer. De snelheden en CPU-kosten hierboven komen uit afzonderlijke runs zonder stackprofiler.

Bij 32 KiB ligt het zwaartepunt in `recvfrom` onder Tokio en de MQTT-framing. De stacks laten ook `BytesMut::reserve_inner`, `realloc` en `memmove` zien. De onafhankelijke ontvanger leest met een herbruikbare buffer van 256 KiB en groepeert ACKs. De proef onderbouwt waar te meten bij een volgende wijziging. Het afzonderlijke effect van buffergrootte en ACK-batching is nog niet gemeten.

## Kosten van actieve schermen

| Scherm of functie, 32 KiB, 30.002 uitgeklapte rijen | Werkelijk/s | CPU | Piek-RSS | P95 extra hoofdthreadtimer |
| --- | ---: | ---: | ---: | ---: |
| Monitor, geen geselecteerd topic | 64.809 | 67,6% | 167,3 MiB | 2,56 ms |
| Berichtdetail, één live topic | 62.621 | 70,2% | 155,2 MiB | 2,63 ms |
| Dashboard, één grafiek | 64.996 | 65,2% | 152,2 MiB | 2,51 ms |
| Dashboard, twintig grafieken | 64.992 | 65,5% | 156,0 MiB | 2,55 ms |
| Zoeken op topic | 65.000 | 64,6% | 144,5 MiB | 2,58 ms |
| Zoeken in payloadpreviews | 64.809 | 86,7% | 160,4 MiB | 2,57 ms |
| History, één live topic | Afgebroken door crash | | | |

De payloadzoekopdracht kostte bij vrijwel hetzelfde tempo 19,1 procentpunt meer CPU dan de monitor zonder filter, circa 2,95 ms CPU per 1.000 berichten. De huidige payloadzoekopdracht scant bij een gewijzigde berichtrevisie opnieuw de previews van de topics. De topiczoekopdracht kan haar projectie langer hergebruiken. Op het dashboard wordt de topicboom niet getekend. Vergelijk de twee dashboardrijen onderling om de meerkosten van de grafieken te beoordelen.

Een herhaling bij 50.000/s gaf voor twee runs per scherm een mediaan van **50,3% CPU voor de monitor, 50,6% met berichtdetail en 69,9% voor payloadzoeken**. Alle verzonden berichten kwamen aan. In de stackopname voor payloadzoeken kwamen honderden samples uit het opbouwen en vergelijken van previews, met onder meer `topic_preview`, UTF-8-validatie en allocaties. De Rust-kern voert die projectie uit terwijl de sessiemutex vastgehouden wordt.

De 32 KiB-berichten gaan in de inspector via de begrensde tekstpreview. Een afgekorte JSON-preview wordt niet opnieuw geparseerd en ingekleurd. De timerwaarden meten eventloopvertraging met een interval van 50 ms. Ze meten geen muisactie tot getekend frame.

## Gereproduceerde uitval in History

Met History open crasht GPUI op macOS wanneer de afgekorte payloadpreview een beletselteken bevat en de tekstlay-out een UTF-8-grens verkeerd berekent. De stack eindigt in `gpui::platform::mac::text_system::layout_line` met `end byte index 98 is not a char boundary`. De TCP-schrijfkant ziet daarna een verbroken verbinding.

| Geschiedenis open, 32 KiB | Doel in 5 s | Volledige PUBLISH-frames geschreven tot disconnect | PUBACKs waargenomen tot disconnect |
| --- | ---: | ---: | ---: |
| 2.000/s, run 1 | 10.000 | 269 | 226 |
| 2.000/s, run 2 | 10.000 | 212 | 169 |
| 65.000/s, run 1 | 325.000 | 5.205 | 5.116 |
| 65.000/s, run 2 | 325.000 | 3.748 | 3.661 |

De crash treedt ook bij 2.000/s op. Hij vereist dus geen verzadigde ontvangroute. Een PUBACK in deze tabel betekent dat rumqttc het frame heeft bevestigd. De periodieke projectieteller loopt bij een procescrash achter en levert geen exacte eindstand. De app is in deze fase alleen gemeten. De crash blijft reproduceerbaar.

Met ASCII-payloads van 80 B, die binnen de previewgrens vallen, bleef History bij 65.000/s wel draaien. Alle 389.961 berichten kwamen binnen. Het proces ging van **11,8% naar 25,4% CPU**. De P95 van de hoofdthreadtimer ging van **2,58 naar 10,99 ms**. Deze vergelijking is bij hetzelfde tempo uitgevoerd met History dicht en open.

De aparte stackopname van die 80 B-proef bevatte 716 samples in UI-layout of tekenen en drie in herkenbaar inspector- of historiewerk buiten die layout. Samen met de timervertraging wijst dat naar het tekenen van de geschiedenisrijen als eerste onderzoekspunt.

## Brokerachterstand en de limiet van de topicboom

| Mosquitto, MQTT 5 en QoS 1 | Aan broker bevestigd | Verwerkt tot 4 s na de zendpiek | Uiteindelijk verwerkt | Broker-drops |
| --- | ---: | ---: | ---: | ---: |
| Rust, 32 KiB, 2.000/s | 10.000 | 10.000 | 10.000 | 0 |
| Dart, 32 KiB, 2.000/s | 10.000 | 5.023 | 10.000 | 0 |
| Rust, 1 MiB, 128/s | 640 | 640 | 640 | 0 |
| Dart, 1 MiB, 128/s | 640 | 176 | 367 | 273 |

Bij 32 KiB had Dart een achterstand die later volledig inliep. Bij 1 MiB verklaarde de broker de volledige eindafwijking. Zijn wachtrij van 256 MiB voor de subscriber liep vol. Een bevestiging van Mosquitto aan de publisher toont dat de broker het bericht heeft geaccepteerd. De broker bevestigt daarmee geen aflevering aan een subscriber.

Er is een afzonderlijke limiet voor zichtbare topics. Bij een Rust-proef met 124.988 publicaties naar unieke topics werden alle publicaties bevestigd en geteld. De boom stopte op **99.997 concrete topics**. De interne limiet is 100.000 knopen, inclusief de root en twee padsegmenten. Van de live publicaties werden er 24.991 meegeteld in de sessie zonder een eigen topicrij te krijgen. Dit verklaart een verschil tussen de sessieteller en het aantal vindbare topics bij snel groeiende topicnamen.

De grafiekadapter heeft ook een eigen grens. Per bron leest hij per verversing maximaal 80 recente records. Een payload groter dan 64 KiB levert een leeg grafiekpunt op. Dit volgt uit de huidige broncode en staat los van de ontvangsttelling.

## Publiceren terwijl berichten binnenkomen

| Uitgaande JSON, QoS 1 | Draft in editor laden | Publiceeractie P50 | P95 | Maximum | Door subscriber ontvangen |
| --- | ---: | ---: | ---: | ---: | ---: |
| 256 B | 0,25 ms | 0,021 ms | 0,026 ms | 0,040 ms | 16/16 |
| 32 KiB | 0,42 ms | 0,052 ms | 0,081 ms | 0,088 ms | 16/16 |
| 1 MiB | 10,30 ms | 0,674 ms | 0,982 ms | 1,299 ms | 16/16 |

De actie meet de code op de hoofdthread van draft uitlezen, interpoleren, JSON valideren tot het MQTT-verzoek in de wachtrij zetten. De draftmeting stopt nadat de editor zijn input heeft ontvangen. Ze omvat geen latere tekstlayout. Een onafhankelijke Mosquitto-subscriber controleerde pakketbezorging en payloadlengte, zonder meting van de afleveringstijd. Tegelijk ontving GPUI bij iedere run de 10.000 achtergrondberichten van 32 KiB bij circa 2.000/s.

## Meetbestanden en herhalen

De proeven gebruiken één MQTT-verbinding per ontvanger, MQTT 5, QoS 1 en loopback zonder TLS. De resultatentabellen gelden voor macOS op deze M1 Pro. De releaseapp, broker en onafhankelijke ontvanger worden in afzonderlijke processen gemeten. In de CPU-tabellen is 100% één core.

```sh
mkdir -p target/capacity
go build -o target/capacity/wire-probe perf/capacity/wire/{main,receiver}.go
cargo build --locked --release --example receive_profile --example publish_probe
CARGO_TARGET_DIR="$PWD/target/gpui" cargo build --locked --release \
  --manifest-path desktop/Cargo.toml --features capacity-probe

python -B perf/capacity_wire_suite.py --reference \
  --target transport=target/release/examples/receive_profile \
  --target core=target/release/examples/receive_profile \
  --target gpui=target/gpui/release/mqtt-monitor-desktop \
  --case 32768x65000:32:2048 --seconds 5 --output /tmp/mqtt-profile-comparison.json

python -B perf/capacity_wire_suite.py \
  --target gpui-history=target/gpui/release/mqtt-monitor-desktop \
  --case 32768x2000:32:2048 --seed-bytes 80 --runs 2 --seconds 5 \
  --output /tmp/mqtt-profile-history.json

python -B perf/profile_publish.py --target target/gpui/release/mqtt-monitor-desktop \
  --output /tmp/mqtt-profile-publish.json
```

De History-reproducer retourneert een foutstatus als het venster crasht. Voor stackopnamen krijgt de wire-suite `--profile PAD`. `perf/profile_stacks.py` maakt de uitsplitsing per thread. [Ruwe meetresultaten](perf/profile-macos-2026-12-06.json) · [Stacks en losse runs](target/profile-runs)
