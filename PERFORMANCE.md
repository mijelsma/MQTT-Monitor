# MQTT Monitor op macOS

De actuele vergelijking van de Rust- en Flutter-releasebuilds staat in [comparision.md](comparision.md). Hieronder staan de eerdere capaciteitsproeven.

**GPUI verwerkte 960.000 berichten in één minuut bij 16.000/s en haalde 28.312/s in een korte proef.** Dart verwerkte onder 32 KiB-overbelasting ongeveer 610–640/s. De metingen betreffen de monitor op dezelfde M1 Pro. Alle doorvoercijfers gebruiken het werkelijk bevestigde zendtempo.

De vervolgmeting met de volledig uitgeklapte topicboom vergelijkt Dart en Rust ook onder maximale belasting van de ontvangroute. [Rapport uitgeklapte boom](PERFORMANCE-EXPANDED.md)

## Samenvatting Dart en Rust

### 32 KiB bij 2.000 berichten per seconde

| Meetpunt | Dart / Flutter | Rust / GPUI |
|---|---:|---:|
| Verwerkt tot 4 s na de laatste bevestiging | 6.276 / 12.000 | 12.000 / 12.000 |
| Uiteindelijk verwerkt | 11.984 / 12.000 | 12.000 / 12.000 |
| Berichten verloren in de broker | 16 | 0 |
| CPU tijdens het publiceren | 110,7% | 8,4% |
| Piekgeheugen | 201,7 MiB | 130,8 MiB |
| P95-vertraging hoofdthreadtimer | 4,4 ms | 2,5 ms |

### 1 MiB bij 128 berichten per seconde

| Meetpunt | Dart / Flutter | Rust / GPUI |
|---|---:|---:|
| Verwerkt tot 4 s na de laatste bevestiging | 205 / 768 | 768 / 768 |
| Uiteindelijk verwerkt | 401 / 768 | 768 / 768 |
| Berichten verloren in de broker | 367 | 0 |
| CPU tijdens het publiceren | 106,0% | 7,5% |
| Piekgeheugen | 273,1 MiB | 134,5 MiB |
| P95-vertraging hoofdthreadtimer | 45,0 ms | 2,6 ms |

### Doorvoergrenzen in de testopstelling

| Scenario | Dart / Flutter | Rust / GPUI |
|---|---|---|
| 32 KiB met weinig uitloop | 600/s gedurende 8 s, 0,17 s uitloop | 16.000/s gedurende 60 s, 0,28 s uitloop |
| 32 KiB bij hoge belasting | Circa 610–640/s live verwerkt bij een hoger zendtempo | 28.312/s in een korte proef, alle 252.000 verwerkt |
| 1 MiB bij hoge belasting | Circa 21/s live verwerkt bij een hoger zendtempo | 1.529/s met ruimer brokerwindow, alle 9.216 verwerkt |

De proeven voor de doorvoergrenzen verschillen in duur of brokerinstelling. Bij de hoogste zendtempo’s begrensde de testopstelling de aangeboden stroom voor Rust. CPU van 100% staat voor één volledig bezette core. De P95-waarde betreft een hoofdthreadtimer.

## Meetopstelling

De metingen zijn uitgevoerd op een Apple M1 Pro met 8 performancecores, 2 efficiencycores en 16 GiB RAM. De machine draaide macOS 27.2.1. De originele Dart-app op commit `aad4d89` draait als Flutter-profielbuild met een venster van 800 × 600 punten. De Rust-app draait als geoptimaliseerde GPUI-releasebuild met een venster van 920 × 660 punten. Beide meetbuilds gebruiken hun gewone monitor en MQTT-keten met een lichte teller en timer voor telemetrie. Ze draaien afzonderlijk op een eigen Mosquitto 2.0.20-proces op loopback met MQTT 5 en QoS 1. De broker mag per client maximaal 32.768 berichten of 256 MiB in de wachtrij houden en standaard 20 publicaties tegelijk tussen verzenden en bevestigen. De normale brokerprofielen blijven buiten de proef.

De Rust-publisher houdt meerdere berichten onderweg en meet de daadwerkelijk bevestigde publicaties. De onafhankelijke referentieontvanger `mosquitto_sub` controleert aantallen en payloadlengtes. Alle berichten in een rij hebben dezelfde payloadlengte. Tenzij anders aangegeven is de boom ingeklapt en bevat 32 KiB-verkeer 32 vaste topics. Bij 1 MiB worden 8 vaste topics gebruikt. De Dart-history staat op 5 berichten per topic. GPUI gebruikt zijn bestaande gedeelde geheugengrens voor aangehouden payloads en historie.

- **Zendtempo** telt brokerbevestigingen per seconde. Bij een afwijking groter dan 2% is het doeltempo niet aangetoond.
- **Verwerkt** volgt de teller van de topicprojectie. De eerste wachtperiode na de laatste bevestiging is 4 s. Bij achterstand krijgt de app vervolgens maximaal 18 s om het verkeer af te handelen dat de broker nog vasthoudt. De tabel onderscheidt achterstand en geregistreerde broker-drops.
- **CPU** is het procesgebruik tijdens het publiceren. 100% staat voor één volledig bezette core. **RSS** is het hoogste gesamplede residente procesgeheugen. De nulmeting vóór het publiceren en het geheugenverloop staan apart.
- **P95 UI-vertraging** meet de extra wachttijd van een timer van 50 ms op de hoofdthread. Deze maat laat zien wanneer de eventloop ruimte krijgt. Invoer tot een getekend frame vraagt een afzonderlijke meting.
- De schattingen hangen samen met de MQTT-configuratie, de gebruikte payloads, de duur van de proef en het beschikbare vermogen. Deze sessie draaide op de accu.

## Capaciteit van de monitor

De snelste verliesvrije korte proef kwam uit op 29.368 bevestigingen per seconde met GPUI vóór. De geoptimaliseerde build haalde 28.312/s en verwerkte alle 252.000 publicaties van 32 KiB. Bij de hoogste gevraagde tempo’s liep de generator samen met de broker tegen de grens van deze opstelling. Bij de snelste proef met de geoptimaliseerde build gebruikte de broker 94,5% van één core en GPUI 61,4%. De gemeten doorvoer geeft daarmee een ondergrens voor de app.

Dart hield 600/s bij met ongeveer 0,17 s uitloop. Bij 700/s liep de uitloop op tot 0,67 s en bij 800/s tot 1,42 s. Tijdens zwaardere 32 KiB-overbelasting bleef de verwerking rond 610–640/s. De brokerwachtrij gaf Dart tijd om een deel van de achterstand alsnog te verwerken. Bij 2.000/s waren binnen 4 s na de laatste bevestiging 6.276 van 12.000 berichten verwerkt. Uiteindelijk waren het er 11.984, met 16 broker-drops. Bij 4.000/s raakte de wachtrij eerder vol en vielen er 12.205 berichten weg.

### Payload van 32 KiB

| App | Doel/s | Werkelijk/s | Verwerkt binnen 4 s | Uiteindelijk verwerkt | Broker-drops | CPU | Piek-RSS | P95 UI-timer |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Dart | 400 | 400 | 2.400 / 2.400 | 2.400 / 2.400 | 0 | 95,9% | 168,9 MiB | 1,5 ms |
| Dart | 600 | 600 | 4.800 / 4.800 | 4.800 / 4.800 | 0 | 97,7% | 212,6 MiB | 2,4 ms |
| Dart | 700 | 700 | 5.600 / 5.600 | 5.600 / 5.600 | 0 | 109,3% | 207,5 MiB | 4,3 ms |
| Dart | 800 | 800 | 4.800 / 4.800 | 4.800 / 4.800 | 0 | 109,4% | 196,2 MiB | 4,2 ms |
| Dart | 1.200 | 1.200 | 6.276 / 7.200 | 7.200 / 7.200 | 0 | 111,5% | 189,9 MiB | 4,2 ms |
| Dart | 2.000 | 2.000 | 6.276 / 12.000 | 11.984 / 12.000 | 16 | 110,7% | 201,7 MiB | 4,4 ms |
| Dart | 4.000 | 4.000 | 5.832 / 24.000 | 11.795 / 24.000 | 12.205 | 110,5% | 186,6 MiB | 5,7 ms |
| GPUI vóór | 8.000 | 7.999 | 48.000 / 48.000 | 48.000 / 48.000 | 0 | 21,3% | 118,8 MiB | 2,5 ms |
| GPUI vóór | 16.000 | 15.998 | 96.000 / 96.000 | 96.000 / 96.000 | 0 | 33,2% | 129,1 MiB | 2,5 ms |
| GPUI vóór | 32.000 | 29.368 | 192.000 / 192.000 | 192.000 / 192.000 | 0 | 56,9% | 137,2 MiB | 2,5 ms |
| GPUI vóór | 48.000 | 28.884 | 288.000 / 288.000 | 288.000 / 288.000 | 0 | 59,2% | 137,2 MiB | 2,6 ms |
| GPUI na | 2.000 | 2.000 | 12.000 / 12.000 | 12.000 / 12.000 | 0 | 8,4% | 130,8 MiB | 2,5 ms |
| GPUI na | 24.000 | 23.560 | 168.000 / 168.000 | 168.000 / 168.000 | 0 | 51,2% | 123,0 MiB | 8,2 ms |
| GPUI na | 28.000 | 17.149 | 196.000 / 196.000 | 196.000 / 196.000 | 0 | 43,0% | 116,6 MiB | 2,5 ms |
| GPUI na | 36.000 | 28.312 | 252.000 / 252.000 | 252.000 / 252.000 | 0 | 61,4% | 134,1 MiB | 6,3 ms |

### Nulmeting vóór de proef van 2.000/s

| App | Residente geheugen vóór de proef | CPU over 0,75 s vóór de proef |
|---|---:|---:|
| Dart | 159,2 MiB | 2,0% |
| GPUI na | 112,0 MiB | 1,1% |

### Payload van 1 MiB

Dart verwerkte bij verzadiging ongeveer 21/s en de P95-vertraging van de hoofdthreadtimer lag rond 45 ms. GPUI verwerkte in het ruimere brokerwindow alle 9.216 berichten bij 1.529/s, met een P95 van 2,6 ms.

| App | Doel/s | Werkelijk/s | Verwerkt binnen 4 s | Uiteindelijk verwerkt | Broker-drops | CPU | Piek-RSS | P95 UI-timer |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Dart | 32 | 32 | 192 / 192 | 192 / 192 | 0 | 106,1% | 286,6 MiB | 45,5 ms |
| Dart | 64 | 64 | 203 / 384 | 384 / 384 | 0 | 106,5% | 292,2 MiB | 44,2 ms |
| Dart | 128 | 128 | 205 / 768 | 401 / 768 | 367 | 106,0% | 273,1 MiB | 45,0 ms |
| GPUI vóór | 512 | 511 | 3.072 / 3.072 | 3.072 / 3.072 | 0 | 20,1% | 150,7 MiB | 2,6 ms |
| GPUI vóór | 1.024 | 1.024 | 6.144 / 6.144 | 6.144 / 6.144 | 0 | 29,8% | 155,4 MiB | 2,5 ms |
| GPUI na | 128 | 128 | 768 / 768 | 768 / 768 | 0 | 7,5% | 134,5 MiB | 2,6 ms |

### Ruimer MQTT-window

Deze twee aanvullende proeven gebruikten 128 in-flight berichten. De brokerwachtrij en de app-build bleven gelijk.

| Payload | Doel/s | Werkelijk/s | Verwerkt binnen 4 s | Uiteindelijk verwerkt | Broker-drops | CPU | Piek-RSS | P95 UI-timer |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 MiB | 1.536 | 1.529 | 9.216 / 9.216 | 9.216 / 9.216 | 0 | 41,6% | 142,6 MiB | 2,6 ms |
| 32 KiB | 40.000 | 23.050 | 240.000 / 240.000 | 240.000 / 240.000 | 0 | 49,7% | 138,6 MiB | 2,6 ms |

### Onafhankelijke kalibratie

| Payload | Broker in-flight | Doel/s | Bevestigd/s | Onafhankelijk verwerkt | Drops |
|---|---:|---:|---:|---:|---:|
| 32 KiB | 20 | 4.000 | 4.000 | 24.000 / 24.000 | 0 |
| 32 KiB | 20 | 8.000 | 7.994 | 45.177 / 48.000 | 2.823 |
| 32 KiB | 20 | 16.000 | 15.997 | 96.000 / 96.000 | 0 |
| 32 KiB | 20 | 32.000 | 28.384 | 192.000 / 192.000 | 0 |
| 32 KiB | 20 | 48.000 | 21.554 | 259.887 / 288.000 | 28.113 |
| 1 MiB | 20 | 512 | 512 | 3.072 / 3.072 | 0 |
| 1 MiB | 20 | 1.024 | 1.024 | 6.144 / 6.144 | 0 |
| 32 KiB | 20 | 24.000 | 23.996 | 168.000 / 168.000 | 0 |
| 32 KiB | 20 | 28.000 | 14.934 | 148.797 / 196.000 | 47.203 |
| 32 KiB | 20 | 36.000 | 24.198 | 224.819 / 252.000 | 27.181 |
| 32 KiB | 128 | 40.000 | 27.165 | 201.677 / 240.000 | 38.323 |
| 1 MiB | 128 | 1.536 | 1.536 | 9.216 / 9.216 | 0 |

De combinatie van publisher, localhost en broker bepaalt welk zendtempo in deze opstelling haalbaar is. Voor het hoogste belastingsniveau is daarom het bevestigde tempo leidend. De referentie kan zelf ook achterstand oplopen bij een korte piek. Dit is onder meer zichtbaar in de eerste kalibratie op 8.000/s.

## Profiel en optimalisatie van een actieve topicfilter

De oorspronkelijke versie bouwde na nieuwe berichten bij elke UI-verversing opnieuw de gefilterde structuur op. Bij 30.000 bestaande topics bevatte het vier seconden lange macOS-stackprofiel 48 samples in het omzetten van topicnamen naar kleine letters en 231 samples bovenaan de mutex-wachtfunctie. De Rust-kern hergebruikt de index van topicnamen zolang de selectiecriteria en topicstructuur gelijk blijven. Volledig passende takken lezen de teller van hun subtree. Voor gedeeltelijke matches wordt alleen de bijdrage van de passende kinderen bijgewerkt. Een payloadfilter volgt de actuele berichtrevisie, omdat een nieuwe payload de match kan veranderen.

De profielsamenvatting toont functies met minstens vijf samples bovenaan de stack. Na de wijziging bleven zowel het omzetten naar kleine letters als het wachten op de mutex onder die drempel. De A/B-cijfers hieronder gebruiken onafhankelijke runs zonder profiler, met telkens 30.000 vooraf gevulde topics en een actieve topicfilter. CPU, geheugen en P95 tonen de mediaan van twee runs per build. De aantallen tellen beide runs bij elkaar op. Eén kandidaat-run op 24.000/s miste het doeltempo met 3,4%. De herhaling op het doeltempo en de gepaarde proef op 8.000/s geven de sterkste vergelijking.

| Doel/s | Werkelijk/s vóór → na | CPU vóór → na | Piek-RSS vóór → na | P95 UI-timer vóór → na | Verwerkt vóór → na |
|---|---:|---:|---:|---:|---:|
| 8.000 | 7.998 → 7.998 | 26,1% → 22,1% | 144,0 MiB → 137,4 MiB | 2,6 ms → 2,6 ms | 96.000/96.000 → 96.000/96.000 |
| 24.000 | 23.994 → 23.587 | 56,6% → 48,0% | 150,4 MiB → 141,7 MiB | 2,5 ms → 2,5 ms | 288.000/288.000 → 288.000/288.000 |

## Duurproef

GPUI verwerkte 960.000/960.000 berichten van 32 KiB in een proef van 60 s bij 16.000/s. De broker meldde 0 drops.

| RSS aan begin, midden en eind | Piek-RSS | CPU app | CPU broker | P95 UI-timer | Maximale UI-timer |
|---|---:|---:|---:|---:|---:|
| 111,4 MiB → 127,5 MiB → 123,7 MiB | 135,8 MiB | 30,0% | 45,8% | 2,6 ms | 9,3 ms |

De kern- en desktoptests en de MQTT 3.1.1- en MQTT 5-integratietests slaagden. De meting dekt de actieve desktopmonitor op dezelfde Mac. Het dashboard, meerdere gelijktijdige brokers en fysieke iPad-hardware vragen eigen proefreeksen. [Ruwe resultaten](perf/capacity-macos-2026-12-06.json)

## Reproduceren

Bouw de meettools en voer dezelfde workload uit tegen een of beide desktopapps.

```sh
cargo build --locked --release --example publish_probe
CARGO_TARGET_DIR="$PWD/target/gpui" cargo build --locked --release \
  --features capacity-probe --manifest-path desktop/Cargo.toml
python -B perf/capacity_suite.py --reference \
  --target gpui=target/gpui/release/mqtt-monitor-desktop \
  --case 32768x16000:32 --seconds 8 --output /tmp/mqtt-capacity.json
```

Installeer de Python-dependencies uit `perf/requirements.txt` en zorg dat `mosquitto` en `mosquitto_sub` beschikbaar zijn. Gebruik voor Dart een kopie van de originele werkboom met een aparte macOS-bundle-ID. Kopieer `perf/capacity/dart_probe.dart` naar `lib/capacity_probe.dart` in die kopie en bouw met `flutter build macos --profile --target lib/capacity_probe.dart`. De suite start Dart via `--target dart=/pad/naar/app/Contents/MacOS/binair`. Geef voor een actieve topicfilter het aantal vooraf gevulde topics op, bijvoorbeeld `--case 32768x8000:32:30000`. Voeg voor een afzonderlijke macOS-stackmeting `--profile /tmp/mqtt-profiel` toe.
