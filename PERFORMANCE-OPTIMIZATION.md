# Optimalisaties na de macOS-profielruns

De wijziging richt zich op de gereproduceerde crash in History, het tekenen van geschiedenisrijen en de kosten van payloadzoeken. Het oorspronkelijke profilerapport beschrijft de TCP-testopstelling en de onafhankelijke ontvanger. [Profilerapport](PERFORMANCE-PROFILING.md)

## Wijzigingen

- **History.** Lange previews worden op het scherm afgesneden zonder GPUI opnieuw de tekst te laten afkorten. Daardoor blijft de UTF-8-preview geldig tijdens de tekstlayout. De lijst maakt alleen elementen voor de zichtbare rijen. Oudere bewaarde berichten blijven bereikbaar door te scrollen.
- **Payloadzoeken.** Bij een gelijkblijvende topicstructuur controleert de browser alleen previews die sinds de vorige projectie zijn gewijzigd of uit het payloadgeheugen zijn verwijderd. Zolang dezelfde topics matchen, hergebruikt de browser de rij-index en ververst hij de tellers.
- **Topiclimiet.** De statusbalk toont ontvangen berichten waarvoor de app geen rij kon opslaan. Het bestaande opslagbudget begrenst het geheugenverbruik bij steeds nieuwe topicnamen.

## Meting

Op de M1 Pro draaiden de oude en nieuwe release-meetbuilds om beurten met dezelfde MQTT 5- en QoS 1-fixture op loopback. De boom was volledig uitgeklapt. CPU-percentages zijn uitgedrukt als aandeel van één core. De hoofdthreadtimer meet de extra wachttijd van een timer van 50 ms.

| Scenario | CPU vóór → na | Piek-RSS vóór → na | Mediane P95 hoofdthreadtimer vóór → na |
| --- | ---: | ---: | ---: |
| Payloadzoeken, 32 KiB bij circa 50.000/s, 30.002 rijen | 71,1% → 50,6% | 167,5 → 151,9 MiB | 2,56 → 2,56 ms |
| History open, 80 B bij circa 65.000/s, 2.050 rijen | 26,5% → 12,1% | 129,5 → 119,0 MiB | 4,93 → 2,58 ms |

De tabel gebruikt de mediaan van drie runs per build. Payloadzoeken gebruikte **29% minder CPU**. History gebruikte **54% minder CPU**. In alle runs kwamen alle daadwerkelijk verstuurde berichten aan. De P95 van History varieerde per run van 2,58 tot 10,55 ms vóór de wijziging en van 2,57 tot 16,03 ms erna.

### Regressieproef met grote payloads en History open

| Scenario | Verwerkt in twee runs | P95 hoofdthreadtimer per run |
| --- | ---: | ---: |
| 32 KiB bij 2.000/s, 2.050 rijen | 20.000 / 20.000 | 5,64 en 3,94 ms |
| 32 KiB bij 65.000/s, 30.002 rijen | 649.997 / 649.997 | 2,61 en 2,55 ms |
| 1 MiB bij 700/s, 2.050 rijen | 6.999 / 6.999 | 4,83 en 2,61 ms |

Alle zes runs eindigden zonder crash, reconnect of verschil tussen geschreven frames, PUBACKs en de app-teller. De hoge proef met unieke topics telde alle 124.993 live berichten en registreerde 24.996 berichten buiten de topicboom. De vaste topicaantallen in de A/B-tests maken de winst van de hergebruikte payloadmatching zichtbaar. Verandert de topicstructuur, dan bouwt de app de filterprojectie opnieuw op.

De tests controleren ook dat een payloadtreffer verdwijnt wanneer het geheugenbudget die payload verwijdert. MQTT 3.1.1 en MQTT 5 zijn opnieuw getest tegen de lokale broker. [Meetdata met hashes van de twee builds](perf/optimization-macos-2026-12-06.json)
