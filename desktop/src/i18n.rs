//! The workspace and its menus render on GPUI's main thread.
use serde::{Deserialize, Serialize};
use std::cell::Cell;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    System,
    English,
    Dutch,
}

thread_local! {
    static DUTCH: Cell<bool> = const { Cell::new(false) };
}

macro_rules! localized {
    ($en:literal, $nl:literal $(, $arg:expr)* $(,)?) => {{
        if $crate::i18n::dutch() { format!($nl $(, $arg)*) } else { format!($en $(, $arg)*) }
    }};
}
pub(crate) use localized;

pub fn dutch() -> bool {
    DUTCH.get()
}

fn is_dutch(locale: &str) -> bool {
    locale
        .split(['-', '_', '.'])
        .next()
        .is_some_and(|lang| lang.eq_ignore_ascii_case("nl"))
}

pub fn activate(language: Language, _cx: &mut gpui_kit::App) {
    let dutch = match language {
        Language::System => sys_locale::get_locale().is_some_and(|locale| is_dutch(&locale)),
        Language::English => false,
        Language::Dutch => true,
    };
    DUTCH.set(dutch);
    gpui_kit::component::set_locale(if dutch { "nl" } else { "en" });
    #[cfg(not(target_os = "ios"))]
    crate::set_menus(_cx);
}

pub fn tr(english: &'static str) -> &'static str {
    if !DUTCH.get() {
        return english;
    }
    match english {
        " copy" => " kopie",
        "0.25 s" => "0,25 s",
        "0.5 s" => "0,5 s",
        "1 second ago" => "1 seconde geleden",
        "A broker already uses that name." => "Er bestaat al een broker met deze naam.",
        "A subscription already uses this topic filter." => {
            "Er bestaat al een abonnement met dit topicfilter."
        }
        "About" => "Over",
        "Accent color" => "Accentkleur",
        "Add Chart" => "Grafiek toevoegen",
        "Add Graph" => "Grafiek toevoegen",
        "Add Variable" => "Variabele toevoegen",
        "Add a topic filter in the broker settings." => {
            "Voeg een topicfilter toe bij de brokerinstellingen."
        }
        "Add a topic filter to receive messages from this broker." => {
            "Voeg een topicfilter toe om berichten van deze broker te ontvangen."
        }
        "Add broker" => "Broker toevoegen",
        "Add chart" => "Grafiek toevoegen",
        "Add subscription" => "Abonnement toevoegen",
        "Add to Dashboard" => "Aan dashboard toevoegen",
        "Add variable" => "Variabele toevoegen",
        "Adjust the speed of inspector transitions." => {
            "Bepaal hoe snel panelen openen en sluiten."
        }
        "Advanced" => "Geavanceerd",
        "All words" => "Alle woorden",
        "Animate topic disclosure and inspector transitions." => {
            "Animeer het uitklappen van topics en het openen van panelen."
        }
        "Animation speed" => "Animatiesnelheid",
        "Any words" => "Een van de woorden",
        "Appearance" => "Weergave",
        "Append a suffix to avoid sharing a client ID with another connection." => {
            "Voeg een achtervoegsel toe om dubbele client-ID’s te voorkomen."
        }
        "Application" => "Applicatie",
        "Applied to controls, selections and pulses." => "Voor knoppen, selecties en activiteit.",
        "Apply when opening a terminal." => "Bij het openen van een terminal.",
        "At least once" => "Minstens één keer",
        "At most once" => "Hoogstens één keer",
        "Authentication" => "Aanmelding",
        "Auto" => "Automatisch",
        "Back to Monitor" => "Terug naar monitor",
        "Bars" => "Staven",
        "Baseline pinned · Select another message" => {
            "Referentie vastgezet · Kies een ander bericht"
        }
        "Blue" => "Blauw",
        "Cancel" => "Annuleren",
        "Certificates" => "Certificaten",
        "Changes apply immediately." => "Wijzigingen zijn direct zichtbaar.",
        "Chart type" => "Grafiektype",
        "Charts" => "Grafieken",
        "Choose" => "Kiezen",
        "Choose a saved group or type a new one" => "Kies een groep of typ een nieuwe naam",
        "Choose a section to see its settings." => {
            "Kies een onderdeel om de instellingen te bekijken."
        }
        "Choose defaults for payloads, the terminal and startup panels." => {
            "Stel de berichtweergave, terminal en opstartpanelen in."
        }
        "Choose how much space each topic row uses." => "Bepaal hoeveel ruimte elk topic inneemt.",
        "Choose how topics look and respond to incoming messages." => {
            "Kies hoe topics eruitzien en reageren op nieuwe berichten."
        }
        "Choose publish defaults and manage your saved shortcuts." => {
            "Kies de standaardinstellingen en beheer snelkoppelingen."
        }
        "Choose the MQTT topic and numeric value to plot." => {
            "Kies het MQTT-topic en de waarde voor de grafiek."
        }
        "Choose the MQTT version supported by the broker." => {
            "Kies de MQTT-versie die de broker ondersteunt."
        }
        "Choose the format the inspector starts in." => "Kies hoe de inspector een bericht opent.",
        "Choose which broker connections to open when the app starts." => {
            "Kies met welke brokers de app bij het starten verbinding maakt."
        }
        "Clear Topics" => "Topics wissen",
        "Clear screen only" => "Alleen het scherm wissen",
        "Clear the topic tree and local history?" => "Topicboom en lokale historie wissen?",
        "Clear topics" => "Topics wissen",
        "Client ID" => "Client-ID",
        "Client certificate" => "Clientcertificaat",
        "Client private key" => "Privésleutel van client",
        "Close the variable reference with a brace." => "Sluit de variabele af met een accolade.",
        "Collapse all topics" => "Alle topics inklappen",
        "Color theme" => "Kleurthema",
        "Comfortable" => "Ruim",
        "Compare original text" => "Originele tekst vergelijken",
        "Compare side by side" => "Naast elkaar vergelijken",
        "Compare with previous message" => "Vergelijken met vorig bericht",
        "Comparing…" => "Vergelijken…",
        "Configure traffic indicators and how the monitor searches messages." => {
            "Stel verkeersindicatoren en het zoeken in berichten in."
        }
        "Connect" => "Verbinden",
        "Connect broker" => "Verbinden met broker",
        "Connect to a broker" => "Verbind met een broker",
        "Connected" => "Verbonden",
        "Connecting" => "Verbinden…",
        "Connection" => "Verbinding",
        "Startup" => "Opstarten",
        "Default for all brokers" => "Standaard voor alle brokers",
        "Connect all" => "Alles verbinden",
        "Use default" => "Standaard",
        "Reset overrides" => "Uitzonderingen wissen",
        "Connect on startup" => "Verbinden bij opstarten",
        "Stay offline" => "Offline blijven",
        "Per broker" => "Per broker",
        "Connection failed" => "Verbinding mislukt",
        "Copied" => "Gekopieerd",
        "Copy full payload" => "Volledige inhoud kopiëren",
        "Copy listening topic" => "Ontvangsttopic kopiëren",
        "Copy path" => "Pad kopiëren",
        "Copy payload" => "Inhoud kopiëren",
        "Copy terminal as plain text" => "Terminal als platte tekst kopiëren",
        "Copy topic path" => "Topicpad kopiëren",
        "Could not delete the broker profile." => "Kan het brokerprofiel niet verwijderen.",
        "Could not save the broker profile." => "Kan het brokerprofiel niet opslaan.",
        "Current usage of the 64 MiB payload buffer." => {
            "Huidig gebruik van de berichtbuffer van 64 MiB."
        }
        "Cyan" => "Cyaan",
        "Dark" => "Donker",
        "Dashboard settings" => "Dashboardinstellingen",
        "Dashboard time window" => "Tijdsvenster",
        "Default JSON format" => "Standaard JSON-opmaak",
        "Default broker protocol" => "Standaardprotocol",
        "Default payload view" => "Standaardweergave",
        "Default publish QoS" => "QoS voor publiceren",
        "Defaults" => "Standaardwaarden",
        "Delete" => "Verwijderen",
        "Delete broker" => "Broker verwijderen",
        "Delete chart" => "Grafiek verwijderen",
        "Delete shortcut" => "Snelkoppeling verwijderen",
        "Delete this broker profile?" => "Dit brokerprofiel verwijderen?",
        "Delete variable" => "Variabele verwijderen",
        "Diff" => "Verschil",
        "Diff limited to 1 MiB per message" => "Vergelijking beperkt tot 1 MiB per bericht",
        "Disconnect" => "Verbreken",
        "Disconnect broker" => "Verbinding verbreken",
        "Disconnected" => "Niet verbonden",
        "Dismiss" => "Sluiten",
        "Display density" => "Rijhoogte",
        "Display language" => "Weergavetaal",
        "Display name" => "Weergavenaam",
        "Duplicate broker" => "Broker dupliceren",
        "Edit" => "Wijzig",
        "Edit broker" => "Broker bewerken",
        "Edit chart" => "Grafiek bewerken",
        "Edit subscription" => "Abonnement bewerken",
        "Edit variable" => "Variabele bewerken",
        "Emerald" => "Smaragd",
        "Empty payload" => "Leeg bericht",
        "Empty topic level" => "Leeg topicniveau",
        "Enable message history in the subscription settings." => {
            "Schakel de historie in bij de instellingen van het abonnement."
        }
        "Encrypt the connection to the broker." => "Versleutel de verbinding met de broker.",
        "Enter a broker name." => "Geef de broker een naam.",
        "Enter a full MQTT topic." => "Voer een volledig MQTT-topic in.",
        "Enter a port between 1 and 65535 on the Connection tab." => {
            "Kies een poort tussen 1 en 65535 op het tabblad Verbinding."
        }
        "Enter a topic to save this shortcut." => {
            "Vul een topic in om deze snelkoppeling op te slaan."
        }
        "Exactly once" => "Precies één keer",
        "Existing groups" => "Bestaande groepen",
        "Expand all topics" => "Alle topics uitklappen",
        "Extend history while a topic is selected, even when subscription history is off. The higher limit applies." => {
            "Bewaar meer berichten zolang een topic is geselecteerd, ook als de historie uitstaat. De hoogste limiet geldt."
        }
        "Fetching messages stored for this topic." => {
            "De berichten voor dit topic worden opgehaald."
        }
        "Find Topics" => "Topics zoeken",
        "Find settings" => "Instellingen zoeken",
        "Follow your system or choose light or dark." => {
            "Volg het systeem of kies licht of donker."
        }
        "Forest" => "Bos",
        "Full payload no longer available" => "Volledige inhoud niet meer beschikbaar",
        "Graphite" => "Grafiet",
        "Green" => "Groen",
        "Group" => "Groep",
        "Hello world" => "Hallo wereld",
        "Hide password" => "Wachtwoord verbergen",
        "Highlight topic activity" => "Activiteit markeren",
        "History" => "Historie",
        "History buffer" => "Historiebuffer",
        "History is off" => "Historie staat uit",
        "History off" => "Historie uit",
        "How long the activity highlight takes to fade." => {
            "Hoe lang de markering zichtbaar blijft."
        }
        "How multiple search words are combined." => "Hoe de app meerdere zoekwoorden combineert.",
        "Identical payloads" => "Identieke inhoud",
        "Import & export" => "Importeren en exporteren",
        "Import" => "Importeren",
        "Import settings" => "Instellingen importeren",
        "Import settings?" => "Instellingen importeren?",
        "Export settings" => "Instellingen exporteren",
        "Settings imported." => "Instellingen geïmporteerd.",
        "Settings exported." => "Instellingen geëxporteerd.",
        "Choose a different file for the export." => "Kies een ander bestand voor de export.",
        "This is not a supported MQTT Monitor settings export." => {
            "MQTT Monitor ondersteunt dit instellingenbestand niet."
        }
        "The export contains passwords or local TLS files." => {
            "Het exportbestand bevat wachtwoorden of lokale TLS-bestanden."
        }
        "The JSON file includes brokers, preferences, charts, shortcuts and variables. Broker passwords and TLS files stay here. Check shortcuts and variables for sensitive data before sharing." => {
            "Het JSON-bestand bevat brokers, voorkeuren, grafieken, snelkoppelingen en variabelen. Brokerwachtwoorden en TLS-bestanden blijven lokaal. Controleer snelkoppelingen en variabelen op gevoelige gegevens voordat je het bestand deelt."
        }
        "Importing replaces preferences and closes active connections. Existing brokers and their passwords are kept." => {
            "Importeren vervangt je voorkeuren en sluit actieve verbindingen. Bestaande brokers en hun wachtwoorden blijven behouden."
        }
        "Imported settings from a previous version." => {
            "Instellingen uit een vorige versie geïmporteerd."
        }
        "Incoming messages will populate the tree again." => {
            "Nieuwe berichten vullen de boom weer."
        }
        "Indent JSON in Message and History. Turn off for compact JSON." => {
            "Laat JSON inspringen in Bericht en Historie. Zet uit voor compacte JSON."
        }
        "Insert ${name} into a publish topic or payload to use its value." => {
            "Gebruik ${name} in een topic of bericht om de waarde in te voegen."
        }
        "Transfer settings and check local storage and memory usage." => {
            "Zet instellingen over en bekijk de lokale opslag en het geheugengebruik."
        }
        "Inspect the local runtime and storage." => {
            "Bekijk het geheugengebruik en de lokale opslag."
        }
        "Interface animations" => "Animaties",
        "JSON formatting" => "JSON-opmaak",
        "JSON line numbers" => "Regelnummers bij JSON",
        "Jump to latest and follow" => "Naar nieuwste en volgen",
        "Keep history" => "Historie bewaren",
        "Keep password" => "Wachtwoord behouden",
        "LATEST" => "NIEUWSTE",
        "Lagoon" => "Lagune",
        "Language" => "Taal",
        "Last status" => "Vorige status",
        "Latest" => "Nieuwste",
        "Latest payloads" => "Laatste berichten",
        "Latest sample" => "Laatste meting",
        "Leave settings" => "Instellingen sluiten",
        "Light" => "Licht",
        "Line" => "Lijn",
        "Live activity" => "Live activiteit",
        "Loading history…" => "Historie laden…",
        "Loading message…" => "Bericht laden…",
        "MQTT connection" => "MQTT-verbinding",
        "Manage Brokers…" => "Brokers beheren…",
        "Manage charts for the selected broker." => {
            "Beheer de grafieken van de geselecteerde broker."
        }
        "Manage groups, connections, protocols and topic filters." => {
            "Beheer groepen, verbindingen, protocollen en topicfilters."
        }
        "Manage shortcuts…" => "Snelkoppelingen beheren…",
        "Match" => "Zoekmodus",
        "Max items per inline array" => "Max. items per array op één regel",
        "Message" => "Bericht",
        "Message Detail" => "Berichtdetails",
        "Message history" => "Berichthistorie",
        "Message preview" => "Berichtvoorbeeld",
        "Messages" => "Berichten",
        "Messages above the topic index limit." => "Berichten boven de limiet van de topicindex.",
        "Messages for the selected topic" => "Berichten voor het geselecteerde topic",
        "Messages per topic" => "Berichten per topic",
        "Messages used to calculate the rate" => "Aantal berichten voor de snelheidsberekening",
        "Messages will appear here as they arrive." => {
            "Nieuwe berichten verschijnen hier zodra ze binnenkomen."
        }
        "Minified" => "Compact",
        "Minify" => "Compact",
        "Minify JSON" => "JSON verkleinen",
        "Missing settings directory." => "Instellingenmap ontbreekt.",
        "Motion" => "Beweging",
        "Move down" => "Omlaag",
        "Move up" => "Omhoog",
        "Name" => "Naam",
        "New subscription" => "Nieuw abonnement",
        "Newer message" => "Nieuwer bericht",
        "No graphs yet" => "Nog geen grafieken",
        "No active graphs" => "Geen actieve grafieken",
        "Graphs for cleared topics reappear when new data arrives." => {
            "Grafieken van gewiste topics verschijnen weer zodra er nieuwe gegevens zijn."
        }
        "No group" => "Geen groep",
        "No history yet" => "Nog geen historie",
        "No matches" => "Geen resultaten",
        "No matching settings" => "Geen instellingen gevonden",
        "No message on this topic yet" => "Nog geen bericht op dit topic",
        "No previous message in history" => "Geen eerder bericht in de geschiedenis",
        "No settings directory is available." => "Geen instellingenmap beschikbaar.",
        "No subscriptions" => "Geen abonnementen",
        "No topic selected" => "Geen topic geselecteerd",
        "No topics yet" => "Nog geen topics",
        "Not retained" => "Niet bewaard",
        "Numeric fields in the latest payload" => "Getallen in het laatste bericht",
        "Obsidian" => "Obsidiaan",
        "Older message" => "Ouder bericht",
        "Only a short preview remains. The payload has aged out." => {
            "Alleen een fragment is nog beschikbaar. Het bericht is verlopen."
        }
        "Open" => "Openen",
        "Open topic history" => "Historie van geopend topic",
        "Opening the selected entry from history." => {
            "Het gekozen bericht uit de historie wordt geopend."
        }
        "Optional" => "Optioneel",
        "Optional PEM file" => "Optioneel PEM-bestand",
        "Optional, e.g. Home" => "Optioneel, bijv. Thuis",
        "Orange" => "Oranje",
        "Original" => "Origineel",
        "Other matching filters can still retain history." => {
            "Andere passende filters kunnen nog historie bewaren."
        }
        "Overlapping filters use the highest enabled limit." => {
            "Bij overlappende filters geldt de hoogste actieve limiet."
        }
        "PREVIEW" => "VOORBEELD",
        "Panels at startup" => "Panelen bij opstarten",
        "Password" => "Wachtwoord",
        "Pause" => "Pauzeren",
        "Pause automatic scrolling" => "Automatisch scrollen pauzeren",
        "Payload previews" => "Berichtvoorbeelden",
        "Payload reader" => "Berichtweergave",
        "Payload released from the buffer." => "Inhoud uit buffer verwijderd.",
        "Payload unavailable" => "Inhoud niet beschikbaar",
        "Pin a numeric value from the topic viewer to start tracking it here." => {
            "Zet een getal uit de berichtweergave vast om het hier te volgen."
        }
        "Pin as comparison baseline" => "Vastzetten als referentie",
        "Pink" => "Roze",
        "Plot the recent message rate in the status bar." => {
            "Toon het recente aantal berichten per seconde in de statusbalk."
        }
        "Port" => "Poort",
        "Prettify" => "Opmaken",
        "Prettify JSON" => "JSON opmaken",
        "Pretty" => "Opgemaakt",
        "Pretty JSON keeps short arrays of simple values on one line in Message, History and Terminal. Longer arrays use one line per item." => {
            "Korte arrays met eenvoudige waarden blijven op één regel in Bericht, Historie en Terminal. Langere arrays krijgen één regel per item."
        }
        "Previous connections" => "Vorige verbindingen",
        "Profile" => "Profiel",
        "Publish" => "Publiceren",
        "Publish topic" => "Publicatietopic",
        "Publish with Enter · Retain off" => "Verstuur met Enter · Bewaren uit",
        "Publishing" => "Publiceren",
        "Pulse duration" => "Pulsduur",
        "Pulse topics and their parent branches as messages arrive." => {
            "Licht topics en bovenliggende niveaus op bij nieuwe berichten."
        }
        "Quality of service" => "Serviceniveau",
        "Quit MQTT Monitor" => "Stop MQTT Monitor",
        "RAW" => "BRON",
        "Rate" => "Tempo",
        "Rate sample size" => "Aantal metingen",
        "Rate sampling" => "Berichtsnelheid",
        "Read the selected payload" => "Geselecteerd bericht lezen",
        "Received in local time" => "Ontvangen in lokale tijd",
        "Reconnecting" => "Opnieuw verbinden…",
        "Red" => "Rood",
        "Remove file" => "Bestand verwijderen",
        "Remove password" => "Wachtwoord verwijderen",
        "Remove subscription" => "Abonnement verwijderen",
        "Reopen the panels you were using when you quit." => {
            "Open de panelen die bij afsluiten zichtbaar waren."
        }
        "Replace" => "Vervangen",
        "Restore last open panels" => "Vorige panelen herstellen",
        "Resume" => "Hervatten",
        "Retain" => "Bewaren",
        "Retained" => "Bewaard",
        "Return to Message Detail" => "Terug naar berichtdetails",
        "Reuse values in publish topics and payloads." => {
            "Hergebruik waarden in topics en berichten."
        }
        "Reverse comparison" => "Vergelijking omkeren",
        "Root CA certificate" => "CA-rootcertificaat",
        "Rose" => "Roos",
        "Rows" => "Rijen",
        "Running session" => "Huidige sessie",
        "Sand" => "Zand",
        "Save" => "Opslaan",
        "Save a publish draft from the inspector to add a shortcut." => {
            "Bewaar een bericht in de inspector als snelkoppeling."
        }
        "Save broker" => "Broker opslaan",
        "Save shortcut" => "Snelkoppeling opslaan",
        "Save subscription" => "Abonnement opslaan",
        "Saved password will be removed." => "Het bewaarde wachtwoord wordt verwijderd.",
        "Saved profiles" => "Opgeslagen profielen",
        "Scope" => "Zoeken in",
        "Search defaults" => "Zoekinstellingen",
        "Search results" => "Zoekresultaten",
        "Search topic names and message previews" => "Zoeken in topics en berichtvoorbeelden",
        "Search…" => "Zoeken…",
        "Search topics…" => "Topics zoeken…",
        "Security" => "Beveiliging",
        "Select a message" => "Selecteer een bericht",
        "Select a topic to see its payload and delivery details." => {
            "Selecteer een topic om de inhoud en bezorggegevens te zien."
        }
        "Selected broker" => "Gekozen broker",
        "Selection background" => "Selectieachtergrond",
        "Send" => "Versturen",
        "Send a message…" => "Bericht sturen…",
        "Send to" => "Sturen naar",
        "Set a value to reuse in publish topics and payloads." => {
            "Gebruik de waarde in topics en berichten."
        }
        "Set the initial quality of service for new drafts." => {
            "Serviceniveau voor nieuwe berichten."
        }
        "Set the language, theme, accent and motion across the app." => {
            "Kies de taal, het thema, de accentkleur en animaties."
        }
        "Settings" => "Instellingen",
        "Settings are available for this session." => "Instellingen gelden voor deze sessie.",
        "Settings file" => "Instellingenbestand",
        "Settings storage is unavailable." => "Opslag voor instellingen is niet beschikbaar.",
        "Settings storage is unavailable. The password was not saved." => {
            "Instellingen niet beschikbaar. Wachtwoord niet opgeslagen."
        }
        "Shared history" => "Gedeelde historie",
        "Shortcut added to Publish." => "Snelkoppeling toegevoegd aan Publiceren.",
        "Shortcuts" => "Snelkoppelingen",
        "Show Latest" => "Naar nieuwste",
        "Show changes inline" => "Wijzigingen onder elkaar",
        "Show count badges on the tree." => "Toon aantallen in de topicboom.",
        "Show line numbers next to formatted JSON." => "Toon regelnummers naast opgemaakte JSON.",
        "Show password" => "Wachtwoord tonen",
        "Show settings file" => "Instellingenbestand tonen",
        "Show the connection, message count and rate." => {
            "Toon verbinding, aantal berichten en snelheid."
        }
        "Show the latest value next to each topic." => "Toon de laatste waarde naast elk topic.",
        "Size" => "Grootte",
        "Sky" => "Hemelsblauw",
        "Slate" => "Leisteen",
        "Split" => "Naast elkaar",
        "Start a JSON pointer with /." => "Begin een JSON-pointer met /.",
        "Start offline" => "Offline starten",
        "Start with this panel expanded." => "Open dit paneel bij het opstarten.",
        "Status bar" => "Statusbalk",
        "Storage" => "Opslag",
        "Subscribing" => "Abonneren…",
        "Subscriptions" => "Abonnementen",
        "System" => "Systeem",
        "System trust store" => "Systeemcertificaten",
        "TEXT" => "TEKST",
        "Teal" => "Blauwgroen",
        "Terminal message" => "Terminalbericht",
        "Text" => "Tekst",
        "Text preview limited to 8 KiB. Open Bytes or copy for the full payload." => {
            "Tekst beperkt tot 8 KiB. Open Bytes of kopieer de volledige inhoud."
        }
        "That variable name is already in use." => "Deze variabelenaam bestaat al.",
        "The broker’s identity will not be verified." => {
            "De identiteit van de broker wordt niet gecontroleerd."
        }
        "The settings file could not be read." => "Kan het instellingenbestand niet lezen.",
        "Theme mode" => "Thema",
        "These messages arrived after the topic tree reached a storage limit." => {
            "De topicboom heeft de opslaglimiet bereikt. Deze berichten zijn daarna ontvangen."
        }
        "This dashboard supports up to 24 charts." => {
            "Dit dashboard ondersteunt maximaal 24 grafieken."
        }
        "This payload has aged out of the buffer." => "Dit bericht staat niet meer in de buffer.",
        "This shortcut is already saved." => "Deze snelkoppeling bestaat al.",
        "Tint the whole row of the selected topic." => {
            "Kleur de hele rij van het geselecteerde topic."
        }
        "Topic + message" => "Topic + bericht",
        "Topic Tree" => "Topicboom",
        "Topic and message counts" => "Aantal topics en berichten",
        "Topic filter" => "Topicfilter",
        "Topic filters" => "Topicfilters",
        "Total topics received on this connection" => "Totaal ontvangen topics op deze verbinding",
        "Traffic graph" => "Verkeersgrafiek",
        "Transport security" => "Verbindingsbeveiliging",
        "Try a different search term." => "Probeer een andere zoekterm.",
        "Try changing the search words or scope." => {
            "Probeer andere zoekwoorden of zoek in andere velden."
        }
        "Turn off to scroll sideways through long lines." => {
            "Zet uit om horizontaal door lange regels te scrollen."
        }
        "Ungrouped" => "Zonder groep",
        "Unique client ID suffix" => "Unieke client-ID",
        "Unique topics matching the current search" => "Unieke topics voor deze zoekopdracht",
        "Unit" => "Eenheid",
        "Unpin and compare with previous" => "Losmaken en vergelijken met vorige",
        "Untracked messages" => "Niet bijgehouden berichten",
        "Up to 100,000 previous messages share an 8 MiB payload budget." => {
            "Maximaal 100.000 eerdere berichten delen een buffer van 8 MiB."
        }
        "Use TLS" => "TLS gebruiken",
        "Use each subscription’s history settings." => {
            "Gebruik de instellingen van elk abonnement."
        }
        "Use letters, numbers, or underscores in the variable name." => {
            "Gebruik letters, cijfers of underscores in de naam."
        }
        "Use the listening topic" => "Ontvangsttopic gebruiken",
        "Use the star to save a shortcut" => "Bewaar een snelkoppeling met de ster",
        "Use topic in Publish" => "Topic gebruiken bij publiceren",
        "Used when you add a new broker profile." => "Voor nieuwe brokerprofielen.",
        "Username" => "Gebruikersnaam",
        "Value" => "Waarde",
        "Variables" => "Variabelen",
        "Verify broker certificate" => "Brokercertificaat controleren",
        "Verify the certificate chain and hostname." => {
            "Controleer de certificaatketen en hostnaam."
        }
        "View this broker's topics" => "Topics van deze broker bekijken",
        "Viewing" => "Geselecteerd",
        "Waiting for messages…" => "Wachten op berichten…",
        "Waiting for numeric messages" => "Wachten op getallen",
        "Waiting for the broker." => "Wachten op de broker.",
        "Where a search looks for matches." => "Waar de app naar overeenkomsten zoekt.",
        "Workspace" => "Werkruimte",
        "Wrap lines" => "Regels afbreken",
        "[large message sent]" => "[groot bericht verzonden]",
        "e.g. Home broker" => "Bijv. Thuisbroker",
        "iPad uses the system trust store. Custom CA and client certificate files are not supported yet." => {
            "iPad gebruikt systeemcertificaten. Eigen CA- en clientcertificaten worden nog niet ondersteund."
        }
        "≥1,000 msgs/s" => "≥1.000 ber./s",

        "msg" | "msgs" => "ber.",
        "Click a level to copy it. Drag to select text." => {
            "Klik op een niveau om het te kopiëren. Sleep om tekst te selecteren."
        }
        "Retained messages" => "Bewaarde berichten",
        "Confirm before deleting" => "Verwijderen bevestigen",
        "Ask before the Retained button clears a stored message from the broker." => {
            "Vraag om bevestiging als je met de knop Retained een bericht van de broker wist."
        }
        "Delete retained message?" => "Bewaard bericht verwijderen?",
        "This clears the stored value on the broker. Subscribers receive an empty message." => {
            "Je wist de bewaarde waarde op de broker. Abonnees ontvangen een leeg bericht."
        }
        "Don’t ask again" => "Niet meer vragen",
        "Remove retained value from broker and topic tree" => {
            "Bewaarde waarde van de broker en uit de topicboom verwijderen"
        }
        "The connection or message changed. Nothing was cleared." => {
            "De verbinding of het bericht is gewijzigd. Er is niets gewist."
        }
        "Status bar refresh interval" => "Meetinterval voor berichtsnelheid",
        "New subscriptions" => "Nieuwe abonnementen",
        "Subscription QoS" => "QoS voor abonnementen",
        "Only applies to new topic filters." => "Geldt alleen voor nieuwe topicfilters.",
        "Remember earlier messages for new subscriptions." => {
            "Bewaar eerdere berichten voor nieuwe abonnementen."
        }
        "Re-enter the broker password once in Settings after migrating from Flutter." => {
            "Vul na de overstap vanuit Flutter het brokerwachtwoord eenmalig opnieuw in bij Instellingen."
        }
        "Software updates" => "Software-updates",
        "Version, updates and support." => "Versie, updates en ondersteuning.",
        "Copy version info" => "Versiegegevens kopiëren",
        "Version info copied." => "Versiegegevens gekopieerd.",
        "Development build" => "Ontwikkelversie",
        "Automatic updates are off for this build." => {
            "Automatische updates staan uit voor deze versie."
        }
        "Releases" => "Releases",
        "Report an issue" => "Probleem melden",
        "Source code" => "Broncode",
        "License · AGPL-3.0" => "Licentie · AGPL-3.0",
        "Support on Ko-fi" => "Steun het project op Ko-fi",
        "Check for a newer version." => "Zoek een nieuwere versie.",
        "Check now" => "Nu controleren",
        "Checking…" => "Controleren…",
        "Up to date" => "Bijgewerkt",
        "You are using the latest version." => "Je gebruikt de nieuwste versie.",
        "Update available" => "Update beschikbaar",
        "Download" => "Downloaden",
        "Downloading and verifying…" => "Downloaden en controleren…",
        "Ready to install" => "Klaar voor installatie",
        "Install and restart" => "Installeren en herstarten",
        "Update failed" => "Update mislukt",
        "Try again" => "Opnieuw proberen",
        "Release notes" => "Versienotities",
        "Check at startup" => "Controleren bij opstarten",
        "Ask before downloading or installing." => {
            "Vraag toestemming voor downloaden en installeren."
        }
        "Include beta releases" => "Ook bètaversies",
        "Also look for preview versions." => "Zoek ook naar testversies.",
        "Leave blank to keep the saved password." => {
            "Laat leeg om het bewaarde wachtwoord te behouden."
        }
        "Saved password" => "Bewaard wachtwoord",
        "Traffic" => "Verkeer",
        "Statistics" => "Statistieken",
        "Default view" => "Standaardweergave",
        "Choose how Traffic opens." => "Kies hoe Verkeer opent.",
        "Time window" => "Tijdsvenster",
        "Initial period for totals and charts." => "Beginsperiode voor totalen en grafieken.",
        "Visible nodes" => "Zichtbare knooppunten",
        "Group smaller branches to keep the visualisation readable." => {
            "Groepeer kleinere takken voor een overzichtelijke weergave."
        }
        "Packet animation" => "Pakketanimatie",
        "Show movement in Flow when animations are enabled." => {
            "Toon beweging in Flow als animaties aan staan."
        }
        "Traffic history" => "Verkeershistorie",
        "Maximum time to keep traffic statistics per connection. Shortening this discards older samples." => {
            "Maximale bewaartijd per verbinding. Bij verkorten vervallen oudere metingen."
        }
        "Refresh interval" => "Verversingsinterval",
        "How often to refresh Traffic while it is visible." => {
            "Hoe vaak het zichtbare verkeersoverzicht wordt ververst."
        }
        "Explore message rates, topic activity and bandwidth." => {
            "Bekijk berichtsnelheden, topicactiviteit en bandbreedte."
        }
        _ => english,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dutch_locales_and_switching() {
        assert!(is_dutch("nl-BE"));
        assert!(is_dutch("nl_NL.UTF-8"));
        assert!(!is_dutch("en-NL"));
        DUTCH.set(true);
        assert_eq!(tr("Settings"), "Instellingen");
        DUTCH.set(false);
        assert_eq!(tr("Settings"), "Settings");
    }
}
