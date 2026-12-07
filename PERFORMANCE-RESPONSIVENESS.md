# Reactietijd van de Rust-monitor onder belasting

De metingen gebruiken de GPUI-releasebuild op de M1 Pro. De lokale testbron levert MQTT 5-frames met QoS 1 aan het echte monitorvenster. De proef meet de tijd tussen een actie en het begin van de eerste render waarin de bijbehorende rijgegevens, zoekresultaten of berichtdetails beschikbaar zijn. De hoofdthreadtimer van 50 ms blijft een afzonderlijke maat voor eventloopvertraging.

## Verversen na een handeling

Voorheen wachtten scrollen naar een ander deel van de boom, een gewijzigde zoekopdracht en een nieuwe selectie op een periodieke verversing van 100 ms. De werkruimte geeft die wijzigingen nu rechtstreeks door aan de bestaande achtergrondtaak. Een lopende verversing kan maximaal één wachtend signaal krijgen. De oude periodieke verversing blijft de gewone berichtupdates verzorgen. De boom haalt pas extra rijgegevens op als de zichtbare rijen buiten het geladen venster vallen.

De scrollproef springt tussen twee ver uit elkaar liggende delen van de boom. De zoekproef wisselt tussen twee termen die elk alle vooraf gevulde topics vinden. De detailproef selecteert afwisselend twee actieve topics. Alle drie proeven gebruiken 30.002 boomrijen, 32 actieve topics en 32 KiB per bericht.

## Meting bij gelijk zendtempo

Bij 32.000 berichten/s waren de werkelijke tempo's 31.897–31.998/s. Elk scenario is per build twee keer uitgevoerd in wisselende volgorde, met 44 gemeten handelingen per build. Alle werkelijk verzonden frames kwamen in de app terecht.

| Actie | Mediaan vóór → na | P95 vóór → na | CPU per 1.000 berichten vóór → na | Piek-RSS vóór → na |
| --- | ---: | ---: | ---: | ---: |
| Scrollen naar een ander deel van de boom | 74,2 → 24,9 ms | 112,7 → 33,2 ms | 12,07 → 12,39 ms | 166,8 → 164,9 MiB |
| Zoeken op topicnaam | 64,1 → 12,8 ms | 114,9 → 20,0 ms | 12,13 → 12,02 ms | 170,0 → 167,0 MiB |
| Een ander berichtdetail openen | 73,7 → 8,3 ms | 112,1 → 15,6 ms | 12,25 → 11,91 ms | 167,2 → 168,3 MiB |

De CPU- en RSS-waarden zijn medianen uit twee proeven. Sneller verversen bij scrollen kostte in deze serie circa 2,7% meer CPU per 1.000 berichten, of circa 1,1 procentpunt van één core. Tijdens zoeken en selecteren lag de CPU-tijd iets lager.

## Meting bij wisselende piekbelasting

De bron was ingesteld op 65.000/s en leverde daadwerkelijk 47.163 tot 62.101/s. Tijdens deze serie draaiden andere builds op dezelfde Mac. Elke cel voor reactietijd vat 66 handelingen samen, verdeeld over drie runs per build. Alle verzonden berichten zijn verwerkt.

| Actie | Mediaan vóór → na | P95 vóór → na | CPU per 1.000 berichten vóór → na |
| --- | ---: | ---: | ---: |
| Scrollen naar een ander deel van de boom | 76,5 → 26,7 ms | 114,3 → 32,5 ms | 11,30 → 11,43 ms |
| Zoeken op topicnaam | 65,7 → 14,9 ms | 113,0 → 22,5 ms | 11,31 → 11,41 ms |
| Een ander berichtdetail openen | 68,5 → 8,7 ms | 111,4 → 15,8 ms | 11,01 → 10,98 ms |

De CPU-waarden zijn genormaliseerd naar het werkelijke zendtempo. De wisselende aanvoer begrenst de vergelijking van CPU en geheugen in deze serie.

## Gewone live monitor

Bij 32 KiB en 100.000 berichten/s verwerkten beide builds alle verzonden frames in twee runs van acht seconden per build. De CPU-tijd per 1.000 berichten was **8,22 → 8,23 ms**. Het piek-RSS per run was **146,6–149,1 MiB vóór** en **147,6–157,2 MiB na**. De timer op de hoofdthread haalde 2,55 ms op P95 in de ene run met de nieuwe build en 15,36 ms in de andere. Ook zonder gebruikershandelingen kan de eventloop onder deze belasting dus een langere vertraging meten.

Zonder tempolimiet leverde de bron 116.721 en 122.520 berichten/s aan de startbuild, en 116.918 en 120.907/s aan de nieuwe build. De bereiken overlappen. Ook in deze runs kwam ieder verzonden bericht aan.

## Geheugen van berichten van 1 MiB

Rumqttc geeft payloads door als verwijzingen naar netwerkbuffers. De proefvariant kopieerde elke payload vanaf 512 KiB vóór opslag naar een zelfstandige buffer. Een kopie kan het oorspronkelijke ontvangstgeheugen eerder vrijgeven en vraagt zelf een extra allocatie. De tabellen houden het bewaarbeleid gelijk.

| 1 MiB, 700/s | Nieuwste payloads in de topicstore | Piek-RSS zonder → met kopie | App-CPU zonder → met kopie |
| --- | ---: | ---: | ---: |
| 8 actieve topics | 8,5 MiB | 142,4 → 164,6 MiB | 29,1% → 29,6% |
| 64 actieve topics | 64,0 MiB | 229,4 → 241,1 MiB | 29,2% → 27,8% |

De metingen zijn medianen uit twee proeven per variant. Het archief kan daarnaast maximaal 8 MiB aan eerdere payloads bewaren. De kopie verhoogde het piekgeheugen in beide scenario's. Zonder tempolimiet overlapten de twee doorvoerreeksen. De proefvariant haalde 4.520 en 4.638/s, de huidige ontvangstcode 4.098 en 4.640/s. De productiebuild geeft de ontvangen bytes door aan de topicstore. Alle twaalf geheugenproeven verwerkten elk verzonden frame.

Een aparte macOS-geheugenopname toont waar de toename terechtkomt. Bij acht actieve topics groeide de fysieke footprint van 57,2 naar 89,8 MiB en groeiden de residente malloc-zones van 32,3 naar 58,7 MiB. Bij 64 topics groeiden die respectievelijk van 58,0 naar 148,0 MiB en van 33,1 naar 123,1 MiB. De app rapporteerde bij de laatste proef 64 MiB aan nieuwste payloads. De allocatorwaarden omvatten ook buffers, metadata en fragmentatie. De kern blijft het bestaande payload- en historiebudget gebruiken.

## Meetbestanden en herhalen

De ruwe meetdata bevatten de afzonderlijke handelingen, de werkelijk aangeboden aantallen, CPU en RSS, de geheugenopnamen en de hashes van de meetbuilds. [Ruwe meetdata](perf/responsiveness-macos-2026-12-06.json)

De elf kerntests, twee MQTT-integratietests en negen desktoptests slaagden. Clippy slaagde met waarschuwingen als fouten. De zoekproef is ook opnieuw gedraaid met de definitieve meetbuild. De normale macOS-release is lokaal gebouwd en de codehandtekening is gecontroleerd.

```sh
CARGO_TARGET_DIR="$PWD/target/gpui" cargo build --locked --release \
  --manifest-path desktop/Cargo.toml --features capacity-probe
mkdir -p target/capacity
go build -o target/capacity/wire-probe perf/capacity/wire/{main,receiver}.go
python -B perf/capacity_wire_suite.py \
  --target gpui-interaction-scroll=target/gpui/release/mqtt-monitor-desktop \
  --target gpui-interaction-search=target/gpui/release/mqtt-monitor-desktop \
  --target gpui-interaction-detail=target/gpui/release/mqtt-monitor-desktop \
  --case 32768x32000:32:30000 --seconds 6 --runs 2 \
  --output /tmp/mqtt-responsiveness.json
```
