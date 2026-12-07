# Hoeveel ruimte heeft de MQTT-ontvangst nog?

De meting op 65.000 berichten/s legt de CPU-kosten bij één bepaald tempo vast. De bovengrens is apart getest met een langere GPUI-run en met een bron die stuurt zodra de TCP-verbinding ruimte heeft. Alle proeven hieronder draaien op de M1 Pro met 32 KiB per bericht, MQTT 5 en QoS 1, via één lokale TCP-verbinding. Bij 100.000 berichten/s gaat er ruim 3 GiB/s aan payload door die verbinding.

## Transport zonder topicstore of GPUI

De vorige proeven veranderden de grootte van de TCP-socketbuffer. Deze ronde verandert twee instellingen in een tijdelijke kopie van rumqttc 0.25.1. De MQTT-decoder kon bij een onvolledig frame extra vrije ruimte reserveren in zijn leesbuffer. Ook kon de eventloop langer inkomende pakketten afhandelen voordat hij de ACK-buffer leegschrijft. De standaardlus verwerkt maximaal negen pakketten per beurt. De ruimere variant kan er maximaal 32 verwerken. De overige protocolcode bleef hetzelfde.

Elke instelling is per tempo twee keer zes seconden gemeten, met de tweede serie in omgekeerde volgorde. De vaste proeven gebruiken het werkelijke zendtempo als noemer voor CPU-tijd per 1.000 berichten. De onbeperkte proeven meten de gezamenlijke snelheid van zender, TCP-stack en ontvanger.

| Transportvariant | CPU per 1.000 bij 65.000/s | Piek-RSS bij 65.000/s | Werkelijk/s zonder tempolimiet |
| --- | ---: | ---: | ---: |
| Standaard | 7,38 ms | 17,48 MiB | 105.252 |
| Minimaal 64 KiB vrije leesruimte | 7,42 ms | 18,12 MiB | 99.513 |
| Minimaal 128 KiB vrije leesruimte | 7,82 ms | 18,45 MiB | 96.547 |
| Tot 32 pakketten per leesbeurt | 7,60 ms | 20,49 MiB | 107.531 |
| Minimaal 64 KiB vrije leesruimte en tot 32 pakketten per beurt | 7,45 ms | 20,96 MiB | 101.048 |

De waarden zijn medianen uit twee proeven. De ruimere leesbeurt won ongeveer 2,2% doorvoer zonder tempolimiet en kostte bij gelijk zendtempo circa 3 MiB extra piekgeheugen. Bij maximale druk daalde de CPU-tijd per 1.000 berichten minder dan 1%. De extra leesruimte leverde minder doorvoer. De productiebuild gebruikt de standaardinstellingen. Alle twintig proeven eindigden met hetzelfde aantal verzonden, bevestigde en getelde berichten.

## Proef met de volledige GPUI-app

De release-meetbuild gebruikt de bestaande ontvangstcode, retentie en UI. De monitor toont 2.050 uitgeklapte rijen en ontvangt berichten verdeeld over 32 actieve topics. Elke proef duurt 16 seconden. De timer op de hoofdthread meet extra wachttijd ten opzichte van een interval van 50 ms.

| Proef | Werkelijk/s aan de bron, twee runs | CPU per 1.000, mediaan | Piek-RSS per run | Extra timervertraging P95 |
| --- | ---: | ---: | ---: | ---: |
| Vast op 100.000/s | 99.999 en 100.000 | 8,39 ms | 147,05–149,81 MiB | 2,53–2,56 ms |
| Zonder tempolimiet | 121.279 en 115.830 | 8,08 ms | 147,05–150,39 MiB | 2,47–2,56 ms |

Alle vier runs eindigden met dezelfde aantallen op de bron, in de MQTT-bevestigingen en in de app. In totaal verwerkte de app 6.993.783 live berichten. Het aantal zichtbare boomrijen bleef 2.050. Bij maximale druk zat de bron in elke run 15,99 seconden in socketwrites, van een zendvenster van 16 seconden. De uitkomst van circa 116.000 tot 121.000 berichten/s is daarmee een gemeten grens van deze lokale combinatie, inclusief de bron en TCP-stack. De transportserie en desktopserie gebruikten aparte binaries, zendvensters en meetmomenten. Hun cijfers zonder tempolimiet vormen geen rangorde van de afzonderlijke softwarelagen.

De eerdere stackopname wijst socketontvangst aan als grootste kostenpost bij deze pakketgrootte. De twee nieuwe transportinstellingen leveren geen gunstige combinatie van CPU, geheugen en doorvoer. Een ander ontvangstpad zou onder dezelfde protocol- en retentie-eisen opnieuw op alle drie moeten worden gemeten. [Profiel bij 65.000 berichten/s](PERFORMANCE-FIXED-RATE.md)

## Herhalen

```sh
mkdir -p target/capacity
go build -o target/capacity/wire-probe perf/capacity/wire/{main,receiver}.go
CARGO_TARGET_DIR="$PWD/target/gpui" cargo build --locked --release \
  --manifest-path desktop/Cargo.toml --features capacity-probe
python -B perf/capacity_wire_suite.py \
  --target gpui=target/gpui/release/mqtt-monitor-desktop \
  --case 32768x100000:32:2048 --case 32768x0:32:2048 \
  --seconds 16 --runs 2 --output /tmp/mqtt-desktop-headroom.json
```

De transportsuite gebruikt `receive_profile` als controle. De tijdelijke leesbufferproef verandert `src.reserve(b)` in `src.reserve(b.max(profile_read_ahead))` in de v5-decoder van rumqttc. De grotere leesbeurt verandert `max_readb_count` van 10 naar 33. De meetdata bevatten beide series met tellers per run. [Ruwe meetdata](perf/transport-headroom-macos-2026-12-06.json)
