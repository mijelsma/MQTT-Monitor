# MQTT Monitor in Rust

We bouwen de Dart-app opnieuw met een gedeelde Rust-kern. De bestaande monitor blijft herkenbaar. Het dashboard krijgt een korter pad van MQTT-waarde naar bruikbare grafiek. De eerste productversie richt zich op macOS. De kern en de Apple-interface worden vanaf de eerste werkende verbinding op iPadOS getest. Windows en Linux horen bij de uiteindelijke desktoppariteit.

## Product en UX

### Monitor en inspector

- Behoud de live topicboom links, de verstelbare inspector rechts en de brokerkiezer, zoekbalk en verbindingsstatus op hun vertrouwde plek. Behoud scrollpositie, uitgevouwen takken en selectie waar dat logisch is bij filteren en navigeren.
- Geef zoeken een herkenbare sneltoets, een zichtbare scope voor topic, payload of beide en direct terug te zetten filters. Toon meteen bestaande resultaten en werk payloadresultaten bij zodra de zoekopdracht klaar is. Annuleer werk voor een achterhaalde zoekopdracht.
- Zet topicpad, kopiëren en relevante acties bovenaan de inspector. Houd QoS, retain, grootte en ontvangsttijd in een compact blok. Maak details, historie, publiceren en shortcuts bereikbaar met muis, toetsenbord en aanraking. Bij het teruggaan uit historie opent de huidige payload op dezelfde plek.
- Toon een direct beschikbare preview voor grote payloads. Laat gebruikers het hele bericht als tekst of bytes bekijken, selecteren en kopiëren. Verwerk opmaak en vergelijkingen op de achtergrond. Houd het gekozen historische bericht stabiel als nieuwe data binnenkomt.
- Laat de iPad-indeling meeschalen met oriëntatie en Split View. Houd touchdoelen, toetsenbordfocus, VoiceOver, tekstvergroting en verminderde beweging onderdeel van de UX-tests.

### Dashboard

- Open direct het laatst gekozen dashboard voor de broker. Geef een leeg dashboard één primaire actie, **Grafiek toevoegen**. Een numeriek topic of JSON-veld krijgt vanuit de inspector **Pin aan dashboard**. Toon vooraf de bron, recentste waarde en een preview, ook voor geneste JSON-velden.
- Geef het scherm een compacte werkbalk met de dashboardnaam en broker, het tijdvenster, **Live/Pauze** en **Bewerk**. Toon de variabelenregel alleen voor een dashboard dat variabelen gebruikt. Gebruik een adaptief kaartrooster met één kolom in een smalle iPad-indeling en een brede kaart voor een grafiek die extra ruimte nodig heeft.
- Scheid kijken en bewerken via een expliciete bewerkstand. De Dart-kaart is over haar hele oppervlak sleepbaar. Bij een testswipe over een kaart bewoog de dashboardscroll niet. In de Rust-versie blijft de kaart in de kijkstand geschikt om te scrollen en data te inspecteren. Verplaatsen en vergroten krijgen herkenbare grepen in de bewerkstand, met gelijkwaardige toetsenbord- en touchbediening. Bied **Ongedaan maken** en behoud opgeslagen lay-outs en scopes.
- Zet per kaart titel, laatste waarde en eenheid bij elkaar. Ondersteun lijngrafieken, staafgrafieken, interpolatie, kleuren, assen en puntlimieten uit Dart. Voeg een gedeeld tijdvenster en een pauze voor inspectie toe. Maak zichtbaar of een kaart live data, oude data, een verbindingsonderbreking of een ongeldige waarde toont. Teken een gat als er geen meting is.
- Gebruik een aanwijzer of touch voor de exacte waarde en tijd. Beperk zichtbare grafiekpunten op basis van de breedte en bewaar lokale minima en maxima. De oorspronkelijke samples blijven beschikbaar binnen de ingestelde retentie. Meet kaartupdates met 1, 20 en 100 kaarten, met het dashboard open én gesloten.
- Doorloop van begin tot eind drie belangrijke taken. Pin een geneste waarde, maak en heropen een gepersonaliseerd dashboard en onderzoek een piek tijdens live verkeer. Controleer het aantal handelingen, foutmeldingen, herstel en zichtbare vertraging in desktop- en iPad-indeling.

## Volledige functiepariteit

| Onderdeel | Wat de port moet dekken |
| --- | --- |
| Broker en sessie | Meerdere profielen, ordenen en wisselen, client-ID, credentials, auto-connect, handmatige connect en disconnect, reconnect en abonnementen opnieuw instellen. MQTT 3.1.1 en 5, QoS 0/1/2, filters met wildcards, TLS met aangepaste CA en mTLS, fout- en reason codes. |
| Monitor | Uit- en inklappen, activiteitenmarkering, tellers en snelheid, filters voor topic en payload, tekst/JSON/hex, selecteren en kopiëren, resetten en retained payload wissen. |
| Historie | Standaardretentie, per-filterregels, verhoogde monitoring, berichtselectie, wissen en vergelijking. Test overlappende regels, oudere configuraties en grote of ongeldige UTF-8-payloads. |
| Publiceren | Editor, topic- en JSON-validatie, QoS en retain, verzendfeedback, shortcuts en variabelen met dezelfde scopes en substitutieregels. |
| Dashboards | Bron uit topic of JSON, lijn en staaf, eenheden, kleuren, variabelen, configureerbare serie, opgeslagen lay-outs met broker- of globale scope en instelbare retentie. |
| Instellingen | NL/EN, licht/donker/systeem, accentkleur, dichtheid, paneel- en zoekvoorkeuren, layout, opstartgedrag, diagnose en selectieve reset. Profielen, dashboards, shortcuts en instellingen kunnen mee vanuit Dart. Test credentials en certificaten apart met synthetische fixtures. |
| Updates | Startcontrole, handmatige controle, stable en beta, **Update available**, versienotities, foutstatus, geverifieerde installatie en herstart voor rechtstreekse desktopdistributie. Store-edities ontvangen updates via hun Store. |

Maak vanuit de Dart-bron per instelling, scherm en relevant randgeval een afvinkbare acceptatietest. Test migratie eerst op kopieën met synthetische geheimen. Publicatie gebruikt aparte releasekanalen en een herhaalbare installatietest. macOS krijgt Developer ID-signering en notarization voor GitHub-distributie. Test ook de Mac App Store-build met sandbox, beveiligde opslag en bestandskeuze. Op een fysieke iPad hoort lokale-netwerktoegang en herstel na hervatten bij acceptatie. Leg ondersteunde OS-versies en processorarchitecturen vast bij de frameworkproef. [Apple App Review](https://developer.apple.com/app-store/review/guidelines/) · [Lokale netwerktoegang](https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy)

## Rust-architectuur en onderhoud

- **Domein.** Baken brokers en sessies, monitoring en historie, publiceren, dashboards en instellingen af naar eigenaarschap. Gebruik gevalideerde Rust-types voor topicnamen, filters, QoS en pakketlimieten. Leg sessieovergangen en foutuitkomsten vast met enums. Houd retentie-, filter- en templatebeleid deterministisch en testbaar met gewone unit tests.
- **Applicatie.** Leg use cases vast rond verbinden, wisselen, zoeken, publiceren en configuratie wijzigen. Eén eigenaar past de actieve sessiestaat en brokerprojectie toe. Een sessiegeneratie voorkomt dat late callbacks van een vorige broker de huidige lijst vervuilen. Gebruik invoercontracten en zichtbare foutmeldingen bij wachtrij- of opslagdruk.
- **Adapters.** Valideer een bestaande MQTT-client op beide protocolversies, ACK-gedrag, TLS/mTLS, pakketgrootte en herstel. Beperk platforminterfaces tot daadwerkelijke grenzen, waaronder transport, opslag, Keychain of de systeemkluis, distributie en UI. Maak migraties versioneerbaar, atomair en opnieuw uitvoerbaar. Kies eerst de eenvoudigste testbare opslag die de geldende retentie ondersteunt.
- **Prestaties.** Deel de originele payloadbytes tussen monitor, historie en grafieken. Bouw de boom incrementeel op. Stuur compacte veranderingen per batch naar de UI en bereken previews of tekstweergave op aanvraag. Houd wachtrijen, chartbuffers, caches en geheugenretentie begrensd. Test behoud van geconfigureerde historie met grote waarden en gebruik waar nodig begrensde lokale opslag. Werk met cancellation voor oud zoek-, parse- en diffwerk.
- **Werkstructuur.** Begin met één kerncrate met featuremodules en voeg alleen platform- of adaptercrates toe zodra de afhankelijkheidsrichting dat vraagt. Lever per feature een werkend pad van domein tot UI. CI draait `cargo fmt --check`, Clippy, tests, releasebuilds en platformintegraties. Review eigenaarschap, foutpaden en afhankelijkheden bij iedere wijziging. Ruim ongebruikte code, featurevlaggen en experimenten op voordat ze deel worden van de productcode.

### UI-keuze

Toets GPUI en een native SwiftUI-shell met dezelfde kleine doorsnede. Gebruik een live boom, pipeline onder 32 KiB-belasting en een bedienbare inspector op Mac en iPad. Meet geheugen, inputvertraging en updategedrag. Test ook platformmenu’s, toetsenbordfocus, tekstselectie, touch, VoiceOver en distributiebouw. De Apple-voorkeur is voorlopig een dunne SwiftUI-laag met een Rust-kern. Bij die keuze gaan compacte view-updates via een afgebakende Swift-binding. Dezelfde domeinkern voedt de latere Windows- en Linux-interfaces. [GPUI iOS-backend](https://raw.githubusercontent.com/zed-industries/zed/main/crates/gpui_ios/src/gpui_ios.rs) · [SwiftUI split views](https://developer.apple.com/documentation/technotes/tn3154-adopting-swiftui-navigation-split-view)

## Meetplan

### Kalibratie van de publisher

Draai `python -B perf/calibrate_publisher.py --output /tmp/mqtt-publisher-capacity.json` terwijl de app uit staat en de aparte benchmarkbroker op poort `1884` draait. De kalibratie gebruikt exact dezelfde Paho-publisher en payloadgenerator als de app-test. Een onafhankelijke `mosquitto_sub` controleert de aantallen per topic en payloadlengtes. Meet het zendtempo inclusief MQTT QoS 1-ACKs en lees de brokermetriek voor drops voor en na iedere fase.

Meet zowel tien seconden gelijkmatig verkeer als korte bursts zonder tempolimiet. Een gelijkmatige fase haalt minstens 98% van het gevraagde tempo, blijft maximaal 100 ms achter op het zendschema en levert de volledige topicverdeling zonder drops af. De app-test controleert het tempo en de achterstand ook tijdens de run. Voor een doorvoerclaim kiezen we een app-belasting waarvoor de publisher en broker aantoonbaar ruimte over hebben. Bij het zoeken naar hun eigen grens meten we de generator op een aparte machine of met meerdere onafhankelijke publishers.

De snelheid in de app-test is configureerbaar met `MQTT_BENCHMARK_LOAD_MULTIPLIER`. Gebruik bijvoorbeeld `4` voor vier keer zoveel berichten per seconde gedurende hetzelfde tijdvak. `MQTT_BENCHMARK_WORKLOADS=json32,json1024` selecteert de twee grote JSON-scenario's. De testrapporten vermelden zowel het gevraagde als het gerealiseerde tempo.

Op de M1 Pro hield de aangepaste publisher met een onafhankelijke subscriber 10.000 kleine berichten/s, 4.000 berichten van 32 KiB/s, 1.000 berichten van 128 KiB/s en 128 berichten van 1 MiB/s tien seconden vol binnen het afgesproken tempo. Het datatempo van de drie grote scenario's lag op 125–128 MiB/s. Bij 10.000 unieke topics/s werden alle berichten ontvangen, met een maximale pacingachterstand van 111 ms. Die fase overschreed de grens voor gelijkmatig verkeer. Bij 8.000 unieke topics/s kwamen twee keer alle 80.000 berichten aan, met 48 en 105 ms maximale achterstand. [Herhaling met unieke topics](perf/publisher-capacity-unique-8000-macos.json) In de eerste kalibratie met kleinere ACK-wachtrij liep het kleine scenario incidenteel 1,67 s achter. [Eerste kalibratie](perf/publisher-capacity-initial-macos.json) · [Kalibratie na aanpassing](perf/publisher-capacity-macos.json)

| Payload en spreiding | Geverifieerde korte burst op de lokale broker |
| --- | ---: |
| 256 B over 1.000 topics | 14.491 berichten/s |
| 256 B met 200.000 unieke topics | 15.283 berichten/s |
| 32 KiB over 32 topics | 9.893 berichten/s en 309 MiB/s |
| 128 KiB over 20 topics | 7.110 berichten/s en 889 MiB/s |
| 1 MiB over 8 topics | 1.328 berichten/s en 1,30 GiB/s |

Deze bursts liepen zonder bewust zendtempo via loopback over de testbroker. Voor duurzame doorvoer gebruiken we de getimede fasen. Zodra de app in de buurt komt van de gemeten generatorgrens, gaat een hogere doorvoertest pas door na een nieuwe kalibratie van een snellere opstelling.

### Herhaalbare belasting en verificatie

1. Draai de bestaande Dart-acceptatietests en de nieuwe live test door de volledige app en broker. Laat één externe publisher dezelfde genummerde en getimede berichten naar beide apps sturen. Bevestig werkelijk zendtempo, aantal unieke ontvangen berichten, duplicaten, originele byte-inhoud en berichtvolgorde waar het protocol die garandeert.
2. Vergelijk geoptimaliseerde Flutter- en Rust-builds op hetzelfde apparaat per platform. Gebruik gelijke QoS, retentie, aantal kaarten, viewport, schermverversing en fixtures. Draai één opwarmrun en minimaal vijf meetruns in afwisselende volgorde. Leg appversie, hardware, OS, toolchain en instellingen vast. Houd broker en publisher als afzonderlijke processen, en controleer dat zij de maximale belasting kunnen leveren.
3. Test gesloten en verbonden idle, starten koud en warm, lage belasting, langdurige belasting, korte bursts en 20.000 unieke topics. Gebruik 256 B, 32 KiB, 128 KiB en 1 MiB JSON, lange regels, Unicode en ongeldige UTF-8. Varieer data en topicspreiding. Neem reconnect, brokerwissel, publish/ACK, retentie, maximale pakketgrootte, langere runs van minimaal tien minuten en afsluiten tijdens verkeer mee.
4. Test tijdens verkeer de topicboom, zoeken in een groot payload, scrollen, selectie, historie, vergelijken, publiceren en kaartupdates. Leg tijd van input tot zichtbare bevestiging vast, framejank en de langste hapering. Meet payload-decoding, verwerking en UI-projectie ook los om een gevonden vertraging te kunnen herleiden.
5. Rapporteer per scenario duurzame berichten/s, MiB/s, p50/p95/p99-latentie, CPU-seconden per workload, gemiddelde CPU in idle, RSS of platformequivalent, piek bij groei, hersteld geheugen en pakket- of installatiegrootte. Archiveer ruwe runs en noteer ontbrekende of beperkte metingen.

De nieuwe Dart-live test gebruikt acht seconden per grote payloadfase en tien seconden voor de burst met unieke topics. Hij gaat van 8.000 kleine berichten bij 1.000/s naar 4.000 berichten van 32 KiB bij 500/s, 1.000 berichten van 128 KiB bij 125/s, 128 berichten van 1 MiB bij 16/s, binaire payloads en 20.000 unieke topics bij 2.000/s. De fase met 128 KiB houdt het dashboard met 20 kaarten open. De publisher meet app-CPU en samplet RSS van buiten het app-proces. De test meet publisher-tot-ingestion en UI-acties apart. Vrije RAM, CPU-statistiek, vensterstatus en latentie van de bediening moeten steeds met hun meetmethode worden gerapporteerd.

### Platformmatrix

| Platform | Functionele en visuele acceptatie | Resource- en snelheidsmeting |
| --- | --- | --- |
| macOS | Apple Silicon en Intel wanneer ondersteund. Installeer de ondertekende build en test ook sandbox, menu’s, updateflow, toetsenbord en VoiceOver. | Instruments Time Profiler, Allocations, Animation Hitches en extern gesamplede processtatistiek. Dart en Rust op dezelfde Mac per architectuur. |
| iPadOS | Simulator voor regressies. Fysieke iPad voor touch, toetsenbord, Split View, lokale netwerkprompt, achtergrond en hervatten. Test een recente en de oudste ondersteunde klasse. | Releasebuild op fysieke apparaten met Instruments, inclusief geheugenpieken, frametijd, thermische toestand en energie. Gebruik simulatorscores voor regressies binnen dezelfde simulator. |
| Windows | Native release op ondersteunde x64- en eventuele ARM64-apparaten. Test installatie, update, opslag, DPI, sneltoetsen en toegankelijkheid. | WPR/ETW en processtatistiek voor CPU, working set en UI-haperingen. Vergelijk op gelijke hardware en instellingen. |
| Linux | Native release op de ondersteunde distributies en desktopcombinaties, minimaal Wayland en X11. Test installatie, updates, certificaten, systeemkluis en toetsenbord. | `perf`, `/proc` en frameprofiel op een echte desktop. Gebruik containers voor protocol- en kernregressies. |

### Oplevercriteria

- De ondersteunde platforms voldoen aan de functiechecklist en hebben resultaten van de afgesproken regressies en resourceproeven.
- In de vastgelegde belastingsscenario’s komen alle verwachte genummerde berichten intact aan. Bij verzadiging is druk zichtbaar en is herstel testbaar. Geheugen groeit na opwarming en het bereiken van de retentiegrenzen niet door.
- Voorlopige doelen voor representatief desktopverkeer op gelijke hardware zijn minstens 2× de duurzame doorvoer, 30% minder CPU-tijd én piekgeheugen bij dezelfde hoeveelheid werk, en p95 input-tot-zichtbaar binnen 50 ms tijdens grote payloads. Gebruik framejank en p99 om incidentele blokkades zichtbaar te maken. Leg per platform een idle-, opstart- en energie-/geheugenbudget vast nadat een native baseline beschikbaar is.
- Een kleinere installer, lagere idle-CPU en snel hervatten wegen mee naast maximale doorvoer. Een prestatiewinst telt mee als dezelfde retentie, configuratie en gebruikershandeling zijn getest.

## Uitvoeringsvolgorde

1. **Nulmeting en contracten.** Zet het brokerlab op, herhaal de Dart-test en automatiseer echte workloads. Bewaar ruwe rapporten en leg de afwijkingen vast als regressies of UX-doelen.
2. **Werkende doorsnede.** Bouw brokerprofiel, MQTT-sessie, begrensde invoer, live boom en inspector. Toets GPUI en SwiftUI met deze doorsnede en bouw Mac en iPad in CI.
3. **Functionele pariteit en verbeterde UX.** Voeg historie, publiceren, shortcuts, TLS, migratie en instellingen toe in complete gebruikspaden. Bouw het verbeterde dashboard door met dezelfde acceptatiechecks als de bestaande grafieken.
4. **Optimalisatie en distributie.** Profileer de releasebuilds samen met de Dart-versie. Pak gemeten knelpunten aan, verifieer updates en voer de release- en platformmatrix uit. Dien de Apple-varianten in met een werkend testprofiel voor App Review.

## Tests uitvoeren

De projectbroker luistert op `127.0.0.1:1883`. Start hem wanneer nodig vanuit deze workspace met `mosquitto -c dev/mosquitto.conf -d`. Voor vergelijkende belastingsruns is er een aparte broker op `127.0.0.1:1884`. Start die met `mosquitto -c dev/mosquitto-perf.conf -d`. Zijn uitgaande limiet is 32.768 wachtende berichten of 256 MiB per client. Gebruik een unieke test-ID en een afzonderlijke Dart-werkkopie voor vergelijkbare runs.

Meet bij elke run de verandering in `$SYS/broker/publish/messages/dropped`. Met de standaardbroker werd bij 2.000 unieke topics per seconde 18.896 van de 20.000 berichten verwerkt. De broker gaf 1.104 drops door zijn wachtrijlimiet aan. Bewaar dit scenario als test op een realistische brokerconfiguratie en gebruik daarnaast de ruimere broker om te zien wat de app zelf kan verwerken. [Ruwe overflow-run](perf/flutter-macos-live-default-overflow.json) · [Mosquitto-wachtrijlimieten](https://mosquitto.org/man/mosquitto-conf-5.html)

Start de publisher vanuit de Rust-workspace.

```sh
python3 -m venv .venv
.venv/bin/python -m pip install -r perf/requirements.txt
.venv/bin/python perf/live_broker_publisher.py --run-id flutter-live-01 --port 1884
```

Start de Dart-profieltest vanuit de Dart-workspace zodra de publisher `Ready` meldt.

```sh
flutter drive -d macos --profile \
  --target integration_test/live_broker_performance_test.dart \
  --driver test_driver/live_broker_performance_test.dart \
  --dart-define=MQTT_BENCHMARK_RUN_ID=flutter-live-01 \
  --dart-define=MQTT_BENCHMARK_PORT=1884 \
  --dart-define=MQTT_BENCHMARK_PROTOCOL=v5
```

Gebruik `v311` voor MQTT 3.1.1. Gebruik voor een apparaat op afstand een eigen testbroker die dat apparaat kan bereiken. Stel `MQTT_BENCHMARK_HOST` en desgewenst `MQTT_BENCHMARK_PORT` in en meet de app op het apparaat zelf. Start de publisher in dat geval met `--no-process-metrics`. De app rapporteert publisherlatentie voor een gedeelde klok. Zet `MQTT_BENCHMARK_CLOCKS_SYNCED=true` alleen als een extern apparaat en publisher aantoonbaar gesynchroniseerd zijn.

Het Dart-rapport wordt geschreven naar `build/live_broker_performance.json`. De bestaande synthetische test is herhaald op de Apple M1 Pro. De 100.000 berichten namen in de twee runs 274 en 359 ms in beslag. De burst van 20.000 unieke topics nam 113 en 100 ms in beslag. Vergelijk ook de variatie in de RSS-snapshots. De tests draaien met synthetische invoer en hebben een andere scope dan de brokerproef. [Eerste run](perf/flutter-macos-profile-baseline.json) · [Herhaling](perf/flutter-macos-profile-repeat.json)

## Uitkomsten van deze ronde

De Flutter-profielbuild draaide op de Apple M1 Pro met een viewport van 800 × 600. Met de ruimere broker ontving de productie-ingestion **33.289 berichten per protocolversie**, zonder duplicaten, ongeldige payloads of afwijkende volgorde binnen een topic. De dropteller van de broker bleef op nul. Elke berichtenvelop, payloadlengte en topictoewijzing werd gecontroleerd. De eerste originele payload van elk actief scenario werd byte voor byte geverifieerd.

| Scenario | Gemeten UI-actie | p95 MQTT 5 | p95 MQTT 3.1.1 | CPU-tijd over circa 8 s, beide runs |
| --- | --- | --- | --- | --- |
| 256 B, 1.000 berichten/s | Filter wissen | 47 ms | 44 ms | 4,91–5,10 s |
| 32 KiB JSON, 500 berichten/s | Filter wissen | 363 ms | 97 ms | 9,20–9,90 s |
| 128 KiB JSON, 125 berichten/s, 20 grafieken | Dashboard scrollen | 278 ms | 49 ms | 8,05–10,36 s |
| 1 MiB JSON, 16 berichten/s | Filter wissen | 1.338 ms | 176 ms | 7,81–8,53 s |
| Burst van 20.000 unieke topics | Topiczoekresultaat zichtbaar | 314 ms | 290 ms | 10,77–10,88 s over circa 10 s |

De maximale gesamplede proces-RSS was **246 MiB** in de MQTT 5-run en **274 MiB** in de MQTT 3.1.1-run. De twee runs zijn verkennend. Bij het wissen van het filter onder 1 MiB-belasting waren er respectievelijk vier en dertien waarnemingen. De verschillen zijn daarom aanleiding voor herhaalde metingen. De resultaten wijzen het terugzetten van filters, het tonen van nieuwe zoekresultaten en scrollen met actieve grafieken aan als prioriteiten voor de Rust-port. [MQTT 5-rapport](perf/flutter-macos-live-v5.json) · [MQTT 3.1.1-rapport](perf/flutter-macos-live-v311.json)

Van de bestaande Dart-tests slaagden **351 van 355**. Twee falende instellingenchecks verwachten oudere formatteringswaarden, één historietest mist een dashboardprovider in de fixture en één architectuurcheck signaleert de naam `search_defaults.dart`. De nieuwe live test doorloopt zijn eigen profielbuild en slaagde op beide protocolversies.

Een extra run met **vier keer zoveel grote berichten per seconde** bevestigde dat de publisher ook met de app open het afgesproken tempo haalde. Bij 32 KiB bevestigde de broker alle 16.000 publicaties bij 2.000/s en 35 ms maximale pacingachterstand. De app ontving 12.516 berichten en Mosquitto registreerde 3.484 drops. Bij 1 MiB bevestigde de broker alle 512 publicaties bij 64/s en 7 ms maximale pacingachterstand. De app ontving 434 berichten in de herhaling. De test bewaart ook het geval waarin de ontvangende wachtrij het eerste eindrapport liet vallen. De testpublisher herhaalt het rapport onder die omstandigheden. [32 KiB-stresstest](perf/flutter-macos-live-4x-json32.json) · [1 MiB-stresstest](perf/flutter-macos-live-4x-json1024.json) · [Eerste 1 MiB-poging](perf/flutter-macos-live-4x-json1024-initial.json)

Dezelfde live test slaagde in debug op de **iPad Pro 13-inch-simulator met iPadOS 18.6**. De simulator ontving alle 33.289 berichten en doorliep onder meer scrollen via touch en het live dashboard. De test is functioneel beoordeeld. Een korte debuggercontrole, de debugbuild en de simulator maken de tijden en het geheugen ongeschikt voor een vergelijking op fysieke iPads. [Simulatorrapport](perf/flutter-ipad-simulator-functional.json)

De fysieke iPad Pro M4 was gekoppeld, maar Xcode kon zijn Developer Disk Image niet koppelen. Releaseprofiling op dat apparaat en de native Windows- en Linux-vergelijkingen blijven onderdeel van de platformmatrix. De Rust-implementatie en de UX-aanpassingen volgen uit de beschreven uitvoeringsfasen.

## Eerste werkende Rust-build

De Rust-kern verbindt via MQTT 3.1.1 en 5, verwerkt wildcards en QoS en herstelt een weggevallen verbinding. De native SwiftUI-shell voor macOS en iPad gebruikt dezelfde Rust-sessie. Op het scherm staan een live topicboom met tellingen, zoeken op topicpad en een inspector met ontvangsttijd, grootte, QoS, retain, tekst- of bytepreview en een actie om de volledige payload te kopiëren. Het laatst gebruikte profiel blijft lokaal bewaard. De buffer bewaart de laatste payload per topic met een gezamenlijk budget van 64 MiB. Bij het bereiken van dat budget blijven topics en metadata zichtbaar.

```sh
dev/build-apple.sh macos
open 'target/apple/macos/MQTT Monitor.app'
dev/build-apple.sh ios-simulator
```

De macOS-build vereist macOS 14 of hoger. Voor de iPad-simulator is de Rust-target `aarch64-apple-ios-sim` nodig. De simulatorbuild vereist iPadOS 17 of hoger. De ontwikkelbuild heeft een eigen bundle-ID. De lokale testbroker is standaard ingevuld op `127.0.0.1:1884`.

```sh
cargo test --locked --all-targets -- --include-ignored
cargo clippy --locked --all-targets --features apple -- -D warnings
cargo build --locked --release --example ingest_probe
python -B perf/rust_ingest_benchmark.py --output /tmp/rust-ingest-macos.json
```

De Rust-tests controleerden 32 KiB, 128 KiB en 1 MiB via echte Mosquitto-verbindingen, op beide protocolversies en met bytevergelijking. In de headless Rust-release kwamen alle 16.000 berichten van 32 KiB bij 2.000/s, alle 512 berichten van 1 MiB bij 64/s en alle 20.000 unieke topics binnen bij 2.000/s. De broker registreerde nul drops. De Rust-sessie piekte in deze tests op 18,6 tot 36,7 MiB gesamplede RSS en gebruikte per scenario 0,40 tot 0,54 gesamplede CPU-seconden. De meting omvat de Rust-sessie en topicprojectie. De vergelijking met de volledige Dart-UI en haar ingestelde historie krijgt een eigen test zodra die functionaliteit in Rust beschikbaar is. [Rust-opnamerapport](perf/rust-ingest-macos.json)

De iPad Pro-simulator toonde met de SwiftUI-interface open alle 16.000 berichten van 32 KiB over 32 topics bij 2.000 berichten/s. Dit bevestigt de zichtbare koppeling tussen broker, Rust-kern en interface. [iPad-simulatorbeeld](target/apple/ios-simulator/smoke.png)

## Werkruimte op basis van de Dart-app

De Mac-interface volgt de geopende Dart-app met een vaste zoekbalk, broker- en verbindingsbediening, een verstelbare 50/50-indeling en de statusbalk onderaan. **Message Detail**, **History**, **Publish** en **Shortcuts** zijn inklapbare panelen rechts. Bij beperkte breedte schakelt de gebruiker tussen boom en inspector. De standaard is donker en het thema is instelbaar. iPad gebruikt dezelfde werkruimte met grotere tikdoelen.

- De Rust-kern projecteert alleen de zichtbare pagina van de topicboom. Zoek op topicpad, payloadpreview of beide en kies alle of een van de woorden. De payloadzoekactie gebruikt de eerste 96 bytes. De inspector toont maximaal 8 KiB en kopieert de originele tekst of bytes uit de buffer.
- De nieuwste payloads hebben samen een budget van 64 MiB. Een apart geheugenarchief bewaart maximaal 2.048 eerdere berichten met samen maximaal 8 MiB aan payloads. Historie, topiczoeken en de publicatiewachtrij zitten in Rust. De SwiftUI-laag verzorgt de weergave en de lokale Apple-voorkeuren.
- De brokerkiezer ondersteunt meerdere lokale profielen, met migratie van het eerdere Rust-profiel. Publiceren gebruikt de actieve MQTT-sessie en ondersteunt QoS en retain. Bewaarde publiceerconcepten kunnen vanuit **Shortcuts** worden heropend.
- Elke broker heeft een dashboard met opgeslagen lijn- en staafgrafieken, een automatisch of vast tijdvenster en live/pauze. Een grafiek kan een numerieke payload of een numeriek JSON-veld volgen. De inspector biedt een directe route om een topic toe te voegen. Het eerste dashboard toont maximaal 24 grafieken per broker met maximaal 480 punten per grafiek. De sampler leest maximaal 80 recente berichten per bron per verversing en maximaal 64 KiB per payload.

Openstaand voor volledige pariteit zijn onder meer TLS en mTLS, authenticatie, import uit Dart, uitgebreide historie en vergelijken, variabelen, meerdere dashboards per broker, updatefeeds voor ondertekende Rust-releases en native distributietests. Voer de uiteindelijke prestatievergelijking uit met gelijke functionaliteit, workload en meetmethode op de platformen uit de matrix.

### Verificatie van de werkruimte

De releasebuild draaide op de M1 Pro met MQTT 5 en een geselecteerd topic in de inspector. De publisher gebruikt QoS 1 en controleert de brokerbevestiging voor elk bericht. Het benchmarkscript leest de berichtenteller uit de app, samplet proces-CPU en RSS en meet twaalf keer per scenario de tijd tussen het activeren van een paneel en de bevestigde Accessibility-status. De meting omvat geschakelde historie en shortcuts naast de geselecteerde inspector. Metingen van frames, zoeken onder belasting en een geopend dashboard volgen in de platformmatrix.

| Workload | Ontvangen | Werkelijk zendtempo | P95 paneelbediening | Piek-RSS | CPU-tijd |
|---|---:|---:|---:|---:|---:|
| 32 KiB JSON | 16.000/16.000 | 1.999,9/s | 26,6 ms | 144,2 MiB | 1,42 s |
| 128 KiB JSON | 1.000/1.000 | 125,1/s | 25,6 ms | 137,9 MiB | 0,99 s |
| 1 MiB JSON | 512/512 | 64,1/s | 31,7 ms | 135,3 MiB | 0,98 s |
| 20.000 unieke topics | 20.000/20.000 | 1.999,9/s | 22,2 ms | 134,4 MiB | 1,77 s |

De broker registreerde nul drops in alle vier scenario’s. De Mac-smoketest controleerde een historische payload, publiceren met een aparte MQTT-subscriber, een 32 KiB-payload in de inspector en het volgen, pauzeren en hervatten van een JSON-veld in een grafiek. De integratietests controleerden MQTT 3.1.1 en 5, bytebehoud tot 1 MiB, gecombineerde zoekfilters, historie en het opnieuw vullen van de boom na wissen. [Mac-meetrapport](perf/rust-workspace-macos.json)

De releasebuild startte ook op de iPad Pro 13-inch-simulator met iPadOS 18.6 en toonde een via de lokale broker ontvangen bericht in de vernieuwde werkruimte.

Start de Rust-app met de lokale broker en selecteer een topic vóór de meting. De terminal waarmee je de benchmark draait heeft macOS-toegang tot Toegankelijkheid nodig.

```sh
python -m pip install -r perf/requirements.txt
python -B perf/macos_workspace_benchmark.py --pid <PID> --output /tmp/rust-workspace-macos.json
```

## GPUI-desktopapp

De desktopinterface gebruikt GPUI 0.2.2 en GPUI Component 0.5.1. De eigen Cargo-workspace onder `desktop/` houdt de grafische afhankelijkheden uit de gedeelde MQTT-kern en uit de huidige SwiftUI-build voor iPad. De geopende Dart-app vormde de referentie voor de toolbar, topicrijen, inspector en instellingen. De Mac-testbuild heeft een eigen bundle-ID en hetzelfde rode Rust-icoon. [GPUI-release](https://docs.rs/crate/gpui/0.2.2) · [Componenten](https://docs.rs/crate/gpui-component/0.5.1)

- De instellingen staan in een aparte werkruimte met navigatie links en het geselecteerde paneel rechts. Brokerprofielen, grafieken, variabelen, publiceershortcuts, zoekvoorkeuren, thema en panelen zijn gekoppeld aan de werkelijke app. Desktopvoorkeuren worden atomair lokaal opgeslagen.
- De inspector herverdeelt de beschikbare hoogte met dezelfde ease-out-cubic curve en snelheidsmapping als Dart. Het standaardtempo duurt 217 ms en het instelbereik loopt van 40 tot 500 ms. Een tweede klik start op de huidige paneelhoogte. Je kunt de animaties uitschakelen en per paneel kiezen of het bij het starten openstaat.
- De topicboom gebruikt een gevirtualiseerde lijst. De GPUI-laag vraagt alleen compacte projecties op bij de bestaande Rust-sessie. JSON-opmaak en het ophalen van payloads gebeuren buiten de UI-thread. De animatie vraagt alleen nieuwe frames aan zolang er een overgang loopt.

Op macOS gebruikt de GPUI-build Xcode en de Metal Toolchain. Voor de eerste lokale build zijn de volgende commando’s beschikbaar.

```sh
xcodebuild -downloadComponent MetalToolchain
dev/build-desktop.sh
open 'target/debug/macos/MQTT Monitor GPUI.app'
```

De gepubliceerde GPUI-versie in deze build is de desktopbasis. In de recentere upstream-code is een iOS-backend aanwezig. Toets die backend met de echte monitor, touch, tekstselectie en systeemtoegankelijkheid voordat de bestaande iPad-interface wordt vervangen. Instellingenpariteit omvat nog taalkeuze, Dart-import, uitgebreidere historie en updates. TLS en authenticatie zijn nodig voor de bestaande beveiligde brokers. [Upstream iOS-backend](https://github.com/zed-industries/zed/blob/main/crates/gpui_platform/src/gpui_platform.rs)

### Verificatie op Mac

De releasebuild draaide op de M1 Pro met een geselecteerd topic en een geopende inspector. Bij alle scenario’s kwam de teller in de werkruimte overeen met het aantal brokerbevestigingen. De broker registreerde nul drops. [GPUI-meetrapport](perf/rust-gpui-macos.json)

| Workload | Ontvangen | Werkelijk zendtempo | Piek-RSS | CPU-tijd |
|---|---:|---:|---:|---:|
| 32 KiB JSON | 16.000/16.000 | 1.999,95/s | 121,0 MiB | 1,46 s |
| 1 MiB JSON | 512/512 | 64,08/s | 132,8 MiB | 0,61 s |
| 20.000 unieke topics | 20.000/20.000 | 1.999,95/s | 130,2 MiB | 1,54 s |

De visuele test bevestigde dat het historiepaneel onderweg een tussenpositie bereikt. De Rust-tests controleren de duurcurve bij verschillende snelheden, het omkeren van een animatie vanuit de actuele paneelhoogte en het bewaren van instellingen. De brokerintegratietests slagen op MQTT 3.1.1 en 5. Meet framepacing en invoervertraging onder belasting afzonderlijk. De GPUI-doorvoertest gebruikt schermafbeeldingen van de zichtbare app-teller en bemonstert RSS en CPU via het proces.

```sh
cargo test --locked --release --manifest-path desktop/Cargo.toml
cargo clippy --locked --release --manifest-path desktop/Cargo.toml -- -D warnings
python -B perf/gpui_macos_benchmark.py --pid <PID> --window <macOS-window-id> --output /tmp/rust-gpui-macos.json
```

De benchmark gebruikt de lokale broker op poort 1884, ImageMagick, Tesseract en Schermopname-toegang voor de terminal. Zet de statusbalk aan en laat de werkruimte zichtbaar tijdens de meting.

### Vergelijking Dart en GPUI op dezelfde Mac

| Workload | Dart ontvangen | GPUI ontvangen | Piek-RSS Dart / GPUI | CPU-tijd Dart / GPUI |
|---|---:|---:|---:|---:|
| 32 KiB bij 2.000/s | 12.516 van 16.000 | 16.000 van 16.000 | 221 / 121 MiB | 9,12 / 1,46 s |
| 1 MiB bij 64/s | 434 van 512 | 512 van 512 | 336 / 133 MiB | 8,65 / 0,61 s |
| 20.000 unieke topics bij 2.000/s | 20.000 | 20.000 | 199 / 130 MiB | 10,88 / 1,54 s |

De publisher draaide op de M1 Pro en bevestigde in beide apps het afgesproken tempo bij de grote payloads. Dart draaide in Flutter-profielmodus en voerde tijdens de meting ook zoek-, scroll- en inspectoracties uit. GPUI draaide als releasebuild met een geselecteerd topic en een geopende inspector. De CPU- en geheugencijfers beschrijven die meetomstandigheden. Voor invoervertraging, framepacing en dashboardprestaties is een herhaling met gelijkwaardige acties, historie en grafieken nodig.

[Dart 32 KiB](perf/flutter-macos-live-4x-json32.json) · [Dart 1 MiB](perf/flutter-macos-live-4x-json1024.json) · [Dart met unieke topics](perf/flutter-macos-live-v5.json) · [GPUI](perf/rust-gpui-macos.json)

### Verfijning van de werkruimte

- De topicboom selecteert nu ook takken. De inspector toont de bijbehorende tellingen terwijl de gebruiker door de onderliggende topics navigeert. Inspringing, selectie-indicator en tellingen volgen de Dart-werkruimte. De boom houdt de gevirtualiseerde projectie en ondersteunt pijltjestoetsen voor selectie en uitklappen.
- De instellingen behouden de links-rechtsindeling. Zoek op een categorie of instelling zoals `animation speed`, `topic preview` of `MQTT port` om het betreffende paneel te vinden.
- **Add to Dashboard** opent de grafiekeditor rechtstreeks op het dashboard. Het gekozen topic en de numerieke velden uit de beschikbare JSON-preview zijn ingevuld. De editor toont de laatste waarde, laat lijn of staven kiezen en kan een eenheid opslaan. Grafieken delen een automatisch of vast tijdvenster. Een wijziging aan titel, eenheid of weergave behoudt de bestaande reeks.
- De Mac-smoketest selecteerde een tak, opende een JSON-payload, koos `/humidity`, sloeg deze op als staafgrafiek en zag de waarde oplopen naar 64. De desktoptests dekten ook JSON-pointers, tijdvensters, instellingen zoeken, opslag en paneelanimatie.

De doorvoertest na de UX-wijzigingen leverde opnieuw 16.000, 512 en 20.000 zichtbare berichten op, telkens met nul broker-drops. De venstertest rapporteerde respectievelijk 124, 132 en 127 MiB piek-RSS en 1,51, 0,56 en 1,36 s CPU-tijd. In de eerste poging bleef het schermbeeld van een achtergrondvenster achter. Na heractivering kwam de totaalteller op 36.512. De runner kan bij een achterblijvende eindteller het venster activeren en opnieuw lezen. [Herhaling](perf/rust-gpui-ux-macos.json) · [Eerste schermmeting](perf/rust-gpui-ux-macos-first.json)

### Topicboom op macOS

De GPUI-boom volgt de rijopbouw van Dart. De standaardrij beslaat 37,5 logische pixels inclusief scheidingslijn. De compacte stand beslaat 35,4 pixels. Chevron of stip, topicnaam, payloadpreview en uitgelijnde badges staan op één regel. Elke niveau-indeling springt 18 pixels in zolang er ruimte blijft voor de naam en tellingen. De geselecteerde rij krijgt een blauwe markering en de inspector volgt de selectie met het volledige topicpad.

- Een klik op een tak selecteert die tak en klapt deze in of uit. De pijltjestoetsen bewegen tussen rijen, openen takken en navigeren naar bovenliggende topics. Zoeken behoudt de bovenliggende takken. Hun tellers volgen de matches en de zoekresultaten hebben een eigen uitklapstand.
- De Rust-kern projecteert een compacte index met stabiele rij-identiteiten. GPUI virtualiseert die index als één doorlopende lijst. Alleen de rijen rond het zichtbare venster krijgen live tellingen en een payloadpreview van maximaal 512 tekens. Grote en binaire payloads blijven via de bestaande inspector beschikbaar.
- Binnenkomende berichten geven de zichtbare rijen en takken kort een activiteitsmarkering. De activiteitsmarkering is uitschakelbaar via **Settings → Monitoring**. De verversing gebruikt de bestaande desktopcyclus van 100 ms.

De regressietests controleren rijgegevens na positie 1.000, stabiele identiteiten tijdens live updates, de telling van gefilterde takken, sessiewisseling, wissen en begrensde previews van grote Unicode- en binaire payloads. Voer de brokerintegratie uit met Mosquitto op `127.0.0.1:1884`.

```sh
cargo test --locked --all-targets -- --include-ignored
cargo test --locked --release --manifest-path desktop/Cargo.toml
```

#### Mac-metingen van de topicboom

De zichtbare teller van de releasebuild kwam bij alle drie de workloads overeen met de brokerbevestigingen. Mosquitto registreerde nul drops. De doorvoermeting startte met een ingeklapte boom en de app zichtbaar op de M1 Pro. [Meetrapport](perf/rust-gpui-topic-tree-macos.json)

| Workload | Ontvangen | Werkelijk zendtempo | Piek-RSS | CPU-tijd |
|---|---:|---:|---:|---:|
| 32 KiB JSON | 16.000/16.000 | 1.999,95/s | 116,2 MiB | 1,58 s |
| 1 MiB JSON | 512/512 | 64,09/s | 132,6 MiB | 0,94 s |
| 20.000 unieke topics | 20.000/20.000 | 1.999,95/s | 117,6 MiB | 1,60 s |

In een aparte venstertest zocht de GPUI-app tijdens 8.000 berichten van 32 KiB op 1.500 topics. De publisher haalde 1.999,88 bevestigingen per seconde. De test sprong naar rij 1.105, verifieerde de teller en preview op die rij en selecteerde via de pijltjestoets het volgende correcte bericht in de inspector. Zoeken, scrollspringen en de twee inspecties samen duurden 416 ms. De venstertest stuurde de selectiehandler, scrollhandle en toetsafhandeling van GPUI rechtstreeks aan. Kern-, desktop- en MQTT-integratietests slaagden.

### Visuele vergelijking met Dart

De monitor gebruikt een gegroepeerde zoekbalk, compacte brokerbediening en paneelkoppen in de vertrouwde volgorde. De inspector toont het topicpad, zes berichtgegevens en een uitklapbare payload met JSON-kleuren of een hexweergave. Open panelen delen de beschikbare hoogte en hebben sleepgrepen. Historie toont de recentste berichten bovenaan. De publiceereditor vult het beschikbare paneel en heeft regelnummers, tekst- en JSON-modus en de gebruikelijke QoS- en retainregelaars.

De instellingen volgen de sidebar en paneelkaarten van Dart. De themakeuze toont drie tegels en opgeslagen accentkleuren. Monitoring heeft een schuifregelaar voor het aantal berichten dat de berichtsnelheid bepaalt. Het dashboard toont kleinere kaarten met een eigen seriekleur en een primaire actie in de lege stand. Teruggaan uit de instellingen herstelt het vorige scherm.

De Dart-widgettest klikte acht schermstanden door met synthetische berichten van de lokale broker. De GPUI-venstertest controleerde dezelfde standen via de werkruimteacties, inclusief selectie, historie, JSON en bytes, de instellingen via Cmd+, en terugnavigatie naar het dashboard. De test controleerde ook de verwerking van een gewijzigde waarde van de schuifregelaar in Monitoring. [Monitor en inspector](target/ui-review/parity/monitor-comparison.png) · [Instellingen en dashboard](target/ui-review/parity/settings-dashboard-comparison.png)

### Capaciteit en resourcegebruik

De capaciteitsproef meet gepaarde zendingen met MQTT 5 en QoS 1, oplopende publisherbelasting, definitieve broker-drops, verwerking na de zendpiek, CPU, RSS en hoofdthreadvertraging. Een releasepublisher in Rust en een onafhankelijke referentieontvanger bepalen hoeveel belasting de lokale testopstelling daadwerkelijk kan leveren. Het voor-en-na-profiel richt zich op de GPUI-topicfilter tijdens een stroom grote payloads. [Resultaten en meetopstelling](PERFORMANCE.md)

De vervolgproef meet de volledig uitgeklapte boom bij vaste en groeiende topicaantallen. Een gekalibreerde loopback-testbron voert MQTT 5-pakketten rechtstreeks aan, zodat wachtrijvorming in de reguliere broker buiten de meting van de ontvangroute blijft. [Doorvoergrens en vergelijking Dart–Rust](PERFORMANCE-EXPANDED.md)

De profielruns meten dezelfde ontvangroute met een onafhankelijke ontvanger, de Rust MQTT-client, de kern zonder venster en de volledige GPUI-app. Ze verklaren het verschil tussen TCP-tegendruk, broker-drops, de knopenlimiet en een gereproduceerde crash in History. Ze meten ook zichtbare functies en de publiceeractie onder load. [Diagnose en metingen per laag](PERFORMANCE-PROFILING.md)

De vervolgimplementatie virtualiseert History, beschermt de payloadpreview tegen de gereproduceerde UTF-8-crash en hergebruikt de filterprojectie bij wijzigingen op bestaande topics. De statusbalk maakt de topiclimiet zichtbaar. [Optimalisaties en A/B-metingen](PERFORMANCE-OPTIMIZATION.md)

De volgende doorvoerronde versnelt het bijhouden van de payloadvolgorde en meet de Rust-build opnieuw met 256 B, 32 KiB en 1 MiB. Een tweede onafhankelijke ontvanger groepeert het lezen en bevestigen van kleine frames. [Nieuwe Rust-doorvoercijfers en profielen](PERFORMANCE-RECEIVE-TUNING.md)
