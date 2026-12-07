# CPU en geheugen bij gelijk MQTT-zendtempo

Dit is een vervolg op de 32 KiB-proef bij ongeveer 65.000 berichten/s. Een directe loopbackbron stuurt MQTT 5 met QoS 1 naar telkens één ontvanger. In GPUI zijn 2.050 rijen uitgeklapt en blijft de monitor zichtbaar. De berekening gebruikt proces-CPU gedurende het zendvenster, gedeeld door het werkelijke zendtempo. De uitkomst is CPU-tijd per 1.000 berichten. De P95-waarde betreft de extra wachttijd van een timer van 50 ms op de hoofdthread.

De volgende ronde test de volledige app op 100.000 berichten/s en zonder tempolimiet en meet twee aanpassingen in de MQTT-ontvangst. [Transportproef en bovengrens van de lokale opstelling](PERFORMANCE-TRANSPORT-HEADROOM.md)

## Nieuw profiel van de startbuild

Op de MQTT-worker kwamen 411 van 891 stackwaarnemingen uit socketlezen. Er waren 331 waarnemingen in het wachten op netwerkgebeurtenissen, 82 in MQTT-framing en protocolwerk en 27 in allocaties of kopieën voor de ontvangbuffer. De topicstore leverde 16 waarnemingen. De hoofdthread bracht 864 van 891 steekproeven wachtend op gebeurtenissen door en 25 in layout of tekenen. De stackopname is apart uitgevoerd vanwege meetoverhead.

De ruwe ontvanger kan de inhoud na het controleren van het frame overslaan. De app bewaart payloads en historie, werkt tellers bij en tekent het venster. Een verschil tussen de vier processen omvat dus zowel toepassingswerk als verschillen in de verwerking en het afleveren van netwerkdata.

## Proef met batches in de topicstore

Een proefversie nam de al gedecodeerde MQTT-berichten in groepen van maximaal zestien onder één lock op. Bij 32 KiB leverde dat voor de hele app een mediaan CPU van 62,0% op, tegenover 60,8% voor de bestaande build. In de headless proef haalden twee runs met batches het doeltempo onvoldoende. De meetbuild en resultaten blijven beschikbaar als experiment. De werkende app gebruikt de bestaande per-berichtverwerking.

## Controles per laag op 65.000 berichten/s

| Ontvanger, 32 KiB | CPU-tijd per 1.000 berichten | Piek-RSS | Runs binnen 2% van het doel |
| --- | ---: | ---: | ---: |
| Onafhankelijke ontvanger | 7,75 ms | 4,65 MiB | 2 van 2 |
| Rust MQTT-client zonder topicstore | 7,37 ms | 17,45 MiB | 1 van 2 |
| Rust-kern met topicstore en retentie | 8,48 ms | 53,47 MiB | 2 van 2 |
| Volledige GPUI-startbuild | 9,42 ms | 146,09 MiB | 2 van 2 |

De tabel gebruikt alleen de runs die het doeltempo haalden. De valide transportcontrole heeft één datapunt. Twee latere controles met de standaard socketbuffer kwamen beide op 7,79 ms uit. Een buffer van 256 KiB kwam op 7,46 en 8,14 ms uit, waarbij één run slechts 56.883/s haalde. Een buffer van 512 KiB kostte 9,17 en 8,90 ms per 1.000 berichten. De huidige app gebruikt de standaardinstelling.

## A/B met de aangepaste preview

De tekstpreview gebruikt een geleende UTF-8-prefix totdat de uitvoerstring gevormd moet worden. Gewone leesbare ASCII hoeft daarbij niet per karakter opnieuw opgebouwd te worden. De bestaande omzetting voor binaire data, Unicode, controlesymbolen en afgekorte berichten is regressiegetest.

| Scenario, beide 32 KiB | CPU-tijd per 1.000 vóór → na | Piek-RSS vóór → na | P95 hoofdthreadtimer vóór → na |
| --- | ---: | ---: | ---: |
| Monitor, 65.000/s, 32 actieve topics | 10,39 → 10,29 ms | 137,7 → 140,0 MiB | 2,54 → 2,55 ms |
| Payloadzoeken, 50.000/s, 2.048 actieve topics | 11,30 → 10,80 ms | 302,0 → 299,7 MiB | 2,55 → 2,55 ms |

De tabel toont medianen uit drie runs per build. Alle twaalf runs bereikten het doeltempo en alle daadwerkelijk verzonden frames werden bevestigd en verwerkt. De verbetering van **4,4% bij payloadzoeken** is in alle drie gepaarde runs zichtbaar. De verschillen van 0,10 ms CPU en 2,3 MiB bij de gewone monitor zijn klein vergeleken met de spreiding. De laagmeting en deze A/B-serie liepen op verschillende momenten. De verschillen tussen die twee series zijn geen effectmeting.

De nieuwe profielopname bevatte 535 socketwaarnemingen op 808 samples van de MQTT-worker. Beide stackruns bereikten circa 65.000/s. De allocatievermindering zit in de previewroute, terwijl het grootste tijdsaandeel in deze proef bij netwerkontvangst blijft. In een afzonderlijke detailproef met 1 MiB bij 700/s verwerkte de app 3.500 van 3.500 berichten, met 152,3 MiB piek-RSS en 2,61 ms P95 voor de hoofdthreadtimer.

De kern-, MQTT-integratie- en desktoptests slaagden, evenals Clippy. De vernieuwde macOS-release is lokaal geopend. [Ruwe runs en profielcategorieën](perf/fixed-rate-macos-2026-12-06.json) · [Originele stackopnamen](target/fixed-rate-tuning)
