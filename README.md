# T8-Lan

**Nederlands** · [English](README.en.md)

**T8-Lan** is een gratis, supercompacte en lichtgewicht netwerk-toolbox voor
installateurs. Pas razendsnel de IP-instellingen van je netwerkkaart aan (statisch ↔
DHCP), scan in één klik alle apparaten op het netwerk, en voer live ping-tests uit -
alles vanuit een klein venstertje in je Windows system tray.

Ontwikkeld door **Turn8.io** - *improving saves time*.

## ⬇️ Download

### ▶︎ [Download T8-Lan voor Windows](https://github.com/turn8io/T8-Lan/releases/download/v0.6.4/T8-Lan-v0.6-setup.exe)

Klik op de link hierboven - de installer (`T8-Lan-v0.6-setup.exe`) wordt **meteen
gedownload**. Dubbelklik en installeer; Windows vraagt om toestemming en noemt als uitgever
**Turn8.io BV**. Klaar - verder hoef je niets met GitHub te doen.
Windows 10/11, ruim 1 MB. Geen account, geen telemetry, geen cloud.

[![Download](https://img.shields.io/github/downloads/turn8io/T8-Lan/total?label=downloads&color=ecc209&cacheSeconds=600)](https://github.com/turn8io/T8-Lan/releases/latest)

**Loop je vast?** Kijk bij [Eerste keer](#eerste-keer) en [Loop je vast?](#loop-je-vast)

---

## Eerste keer

1. **Open het venster.** T8-Lan start zonder venster. Klik op het gele T8-icoon rechtsonder bij de
   klok. Zie je het niet, klik dan eerst op het pijltje **^** naast de klok; daar kun je het icoon ook
   uit slepen, zodat het altijd in beeld staat. Of open T8-Lan nog een keer via Start.
2. **Vind de tabbladen.** Bovenin staan alleen plaatjes. Houd de muis er even op, dan zie je de naam.
   Van links naar rechts: Adapter, Netwerk, DHCP, WiFi, DNS, Ping, Instellingen en Over.
3. **Kies je netwerkkaart** op het tabblad **Adapter**: Ethernet voor de kabel, of WiFi. Een kaart met
   een groen bolletje heeft verbinding. Bijna alles in T8-Lan werkt op de kaart die je hier kiest.

Het **kruisje verbergt** alleen het venster; T8-Lan en een eventuele DHCP-server of hotspot draaien
door. Echt stoppen: rechterklik op het icoon, **Afsluiten**.

---

## Loop je vast?

### Ik wil een camera of recorder met een vast adres bereiken

Je pc moet een adres hebben dat erbij past: de eerste drie getallen gelijk, het laatste anders.

1. Zoek het adres van het apparaat op, op de sticker of in de handleiding. Bijvoorbeeld `192.168.1.64`.
2. Sluit het apparaat aan en kies op het tabblad **Adapter** de kaart waar de kabel in zit.
3. Typ bij **Statisch IP** bijvoorbeeld `192.168.1.10` en druk op Enter.
4. Klik op het tabblad **Netwerk** op **Scan netwerk**. Heeft het apparaat een geel webicoon, klik het dan
   aan om het te openen.

Je internet kan zolang wegvallen. Klaar? Klik op **Schakel naar DHCP**.

### Thuis of op kantoor heb ik ineens geen internet meer

Een vast adres blijft staan, ook als je T8-Lan afsluit of de pc opnieuw start. Klik op het tabblad
**Adapter** op **Schakel naar DHCP**. Dat kan ook met een rechterklik op het icoon.

### Met een vast adres openen websites niet

Dan mist meestal de DNS-server of klopt de gateway niet. Zet op het tabblad **DNS** de schakelaar
**DNS bij vast IP** aan en stel daarna het vaste adres **opnieuw** in; op een kaart die al ingesteld is
verandert er anders niets. Controleer ook de gateway: dat is het adres van de router, vaak eindigend
op `.1` of `.254`.

### Er staat "Geen IP ontvangen"

De kaart staat op DHCP, maar niemand deelt een adres uit. Dat is normaal als je een apparaat
rechtstreeks aansluit. Kies dan een vast adres (zie hierboven) of gebruik de
[DHCP-server](docs/dhcp.md). Zit je wel op een netwerk met een router, controleer dan de kabel en klik
op **Opnieuw aanvragen**.

### De scan vindt mijn apparaat niet

- De scan zoekt in het netwerk van de kaart op het tabblad **Adapter**. Staat daar WiFi terwijl het
  apparaat aan de kabel zit, kies dan eerst de andere kaart.
- Heeft het apparaat een adres in een andere reeks, geef je pc dan eerst een adres dat erbij past.
- Net aangezet? Wacht een minuut of twee en scan opnieuw.

### De DHCP-server draait, maar er verschijnt geen apparaat

Alleen een apparaat dat zelf om een adres vraagt komt in de lijst. Staat er op het apparaat een vast
adres ingesteld, dan zie je het daar nooit; bereik het dan op dat vaste adres. Vraagt het wel om een
adres, haal dan even de stroom eraf en zet het weer aan.

### De hotspot gaat niet aan

- Is de schakelaar grijs, zet dan eerst de **DHCP-server** uit. De hotspot start er zelf een.
- Zet WiFi in Windows aan en zet de **Mobiele hotspot** van Windows uit.
- Kies bij **WiFi-kaart** voor **Automatisch**, of probeer een andere kaart. Niet elke WiFi-kaart kan een
  hotspot maken.
- Velden kun je alleen wijzigen als de hotspot uit staat.
- Het wachtwoord van de hotspot staat in het venster bij **Wachtwoord**. Bij de eerste start kreeg deze pc
  een eigen willekeurig wachtwoord, zoals `k7mp-2wqa-x9fd`. Typ dat over op het apparaat dat verbindt. Het hoort
  bij deze pc: een andere pc met T8-Lan heeft een ander wachtwoord.
- Het wachtwoord staat leesbaar in de instellingen van T8-Lan op deze pc (`%APPDATA%\io.turn8.t8lan`).
  Wie met jouw account op deze pc werkt, kan het dus zien.
- Een nieuw wachtwoord: typ zelf een ander in bij **Wachtwoord**. Wil je weer een willekeurig, vul dan `T8online`
  in en start T8-Lan opnieuw; dan maakt T8-Lan er een nieuw. Apparaten verbind je daarna een keer opnieuw.
- Zegt T8-Lan **Kies eerst een eigen wachtwoord**? Dan staat bij **Wachtwoord** `T8online`. Dat wachtwoord
  staat in deze handleiding en is dus bij iedereen bekend; daarom start de hotspot er niet mee. Vul een eigen
  wachtwoord in (8 tot en met 63 tekens, zonder letters met een accent) en zet de hotspot opnieuw aan.

### Mijn WiFi-regel doet niets, of verandert de verkeerde kaart

Een regel kijkt naar je WiFi, maar wijzigt de kaart die op het tabblad **Adapter** gekozen is. Kies daar
dus je WiFi-kaart als de regel voor WiFi bedoeld is. De naam moet precies kloppen, ook de hoofdletters.
De regel werkt pas als je opnieuw met dat netwerk verbindt, en dan binnen ongeveer vijf seconden.

### Het bolletje is rood, maar het netwerk werkt

Rood betekent dat de ingestelde DNS-server op internet niet antwoordt. Op een los netwerk zonder internet
is dat normaal. Sommige bedrijfsnetwerken houden deze controle ook tegen.

### Mijn adres veranderde ineens

- Een adres in de lijst bij **Statisch IP** wordt **meteen ingesteld** als je erop klikt.
- **Ctrl + Alt + S** stelt het bovenste adres uit die lijst in. Bij een nieuwe installatie is dat een
  voorbeeldadres.

Klik op de linkerpijl bovenin om de vorige instelling terug te zetten. De sneltoetsen kun je bij
**Instellingen** veranderen of uitzetten.

---

## Wat kan T8-Lan?

Alles wat een installateur op locatie nodig heeft, in één klein tray-app - hieronder
alle functies op een rij. Adressen, namen en wachtwoorden in de afbeeldingen zijn voorbeelden.

### Razendsnel IP-instellingen aanpassen

Kies je netwerkkaart en zie direct het actieve **IP, subnet en gateway**. Schakel met één
klik naar **DHCP** of zet een **statisch IP** - schakelen kan zelfs via het
**rechtermuismenu op het tray-icoon**, zonder het venster te openen.

| DHCP-modus | Statisch IP |
|---|---|
| ![Adapter-instellingen in DHCP-modus](screenshots/Adapter%20DHCP%20nl.png) | ![Adapter-instellingen met statisch IP](screenshots/Adapter%20Static%20nl.png) |

- **Ethernet of WiFi** kiezen; bij de eerste start wordt automatisch een actieve adapter gekozen.
- **DHCP**: status is alleen-lezen, klik = direct naar het klembord. **Statisch**: IP,
  subnet en gateway zijn **direct bewerkbaar** (past meteen toe via `netsh`); een pijltje
  wisselt de gateway tussen `.1` en `.254`.
- **Statisch IP**: typ een adres (Enter = toepassen) of kies uit recente + voorbeeld-IP's; een klik
  daarop past het meteen toe.
  Vóór toepassen een **IP-conflict-check** via een ARP-probe (<300 ms).
- **Recente IP's per adapter** (LAN ≠ WiFi gescheiden), met **labels per klant/locatie**.
- De laatste wijziging **terugzetten** of **opnieuw doen** via de titelbalk.
- Heeft de kaart geen verbinding, krijgt hij geen adres of is hij er niet meer, dan staat er
  wat er aan de hand is en wat je kunt controleren.

### Netwerkscan met apparaatherkenning

Eén klik scant het hele lokale netwerk en toont **live** alle bezette IP-adressen, op
numerieke volgorde. De uitslag blijft staan als je intussen een ander tabblad opent.

![Netwerkscan met live merk- en apparaatherkenning](screenshots/Network%20Scan%20nl.png)

- **Camera's & NVR's**: merk én exact type via **ONVIF WS-Discovery** (vrijwel elk merk),
  **Hikvision SADP**, MAC-OUI (Hikvision, Dahua, Axis, Bosch, Hanwha, Uniview, …) en een
  **NX-fingerprint** op poort 7001 (Network Optix / Nx Witness).
- Twee ARP-rondes per scan, zodat een apparaat dat één broadcast mist alsnog gevonden wordt.
- Het bereik volgt het subnetmasker van de gekozen kaart (tot /22). Een **ander bereik**
  kies je met het driehoekje in de scanknop, bijvoorbeeld `192.168.101.1-254`; eigen
  bereiken blijven bewaard, en een bereik dat niet kan wordt geweigerd. Zo'n scan loopt via
  de router, zonder ARP en SADP, en vindt daardoor mogelijk minder. Dat staat er dan bij.
- Kan de scan iets niet, bijvoorbeeld omdat de SADP-tool nog open staat of de firewall T8-Lan
  niet doorlaat, dan zegt T8-Lan dat boven de lijst.
- Camera's worden ook rechtstreeks per adres via ONVIF bevraagd, zodat het type er staat
  als multicast niet aankomt.
- **ATS-alarmpanelen** (Aritech/Carrier): een korte vraag op TCP **5555** (anders **32000**) leest
  **type, firmware en paneelnaam** uit - alleen bij apparaten die geen camera/NVR zijn.
- **Intercoms**, zonder inloggen: **2N** (type, firmware en serienummer via het open
  `/api/system/info`) en **Zenitel/Stentofon** (merk en firmware uit de StationWeb-loginpagina);
  met het MAC-adres als vangnet voor beide merken.
- **Devantech-relaiskaarten** (Robot Electronics ETH002): type, hardware en firmware via
  TCP **17494** (alleen uitlezen). Een broadcast op UDP **30303** vindt ook een kaart op
  zijn noodadres 192.168.0.200 buiten je eigen subnet.
- Apparaten met een webinterface krijgen een **geel webicoon** en open je met een klik in
  de browser; per IP is er een knop om het adres te **kopiëren** of direct te **pingen**.

### DHCP-server en WiFi-hotspot

![DHCP-server met WiFi-hotspot en uitgegeven adressen](screenshots/DHCP%20Hotspot%20nl.png)

Voor netwerken zonder DHCP-server, of een apparaat op DHCP dat je met een directe
(cross)kabel aan je laptop hangt. Eén schakelaar zet de gekozen adapter op **192.168.8.8**
(zonder gateway, dus je WiFi-internet blijft werken) en deelt adressen uit vanaf
**192.168.8.100**, standaard **50** stuks. Server-IP, eerste adres en aantal adressen zijn
aanpasbaar. Zolang er nog niemand is, staat er op **welke netwerkkaart** de server draait;
daarna verschijnen de uitgegeven adressen live met MAC-adres, naam en fabrikant, met knoppen
om te pingen of te kopiëren.

- Luistert **alleen op de gekozen adapter**: DHCP-verzoeken via WiFi of een andere kaart
  worden nooit beantwoord.
- **Zet hem nooit aan in een gewoon huis- of bedrijfsnetwerk**: daar deelt de router al adressen
  uit, en een tweede DHCP-server kan het hele netwerk platleggen. Alleen als je er bewust twee
  nodig hebt, na overleg met de beheerder.
- Inschakelen gaat altijd via een **waarschuwing**. Deelt een **router** al adressen uit, dan
  vraagt T8-Lan een extra bevestiging. Was er geen en komt er later een bij, dan gaat de
  server vanzelf uit en krijg je een pop-up. Uitleg in zes talen: [DHCP-server](docs/dhcp.md).
- Bij uitschakelen, bij afsluiten of verwijderen van T8-Lan en bij uitzetten van de pc krijgt de adapter zijn vorige configuratie
  terug. Valt de stroom uit of stopt T8-Lan hard, dan gebeurt dat bij de volgende start.
  Is de adapter bij het verwijderen los, dan vraagt de verwijderaar om hem eerst aan te sluiten. Bij stil verwijderen
  (`/S`) komt die vraag niet; zet de adapter dan later zelf in Windows op DHCP.
- **WiFi-hotspot**: dezelfde DHCP-server achter een eigen WiFi-netwerk (naam en
  wachtwoord instelbaar). Bij de eerste start krijgt elke pc een eigen willekeurig wachtwoord,
  zoals `k7mp-2wqa-x9fd`; dat staat in het venster. Met het bekende `T8online` start de hotspot niet. Geen
  192.168.137.x van Windows: gewoon ons eigen 192.168.8.x. Je kiest de **WiFi-kaart**;
  de app zoekt er zelf de techniek bij, want Windows laat de kaart niet rechtstreeks kiezen:
  - **Wi-Fi Direct**: werkt op vrijwel elke ingebouwde kaart sinds Windows 10.
  - **Hosted network**: de oude `netsh`-route. Door Microsoft afgeschaft en op moderne
    ingebouwde chips verdwenen, maar door veel USB-WiFi-adapters nog ondersteund.

  Na de start controleert de app aan het MAC-adres of de hotspot echt op de gekozen kaart
  staat; zo niet, dan probeert hij de andere techniek, en anders krijg je één duidelijke
  melding in plaats van stilletjes de verkeerde kaart. De DHCP-server draait standaard mee
  op de hotspot, maar is met de DHCP-schakelaar uit te zetten voor apparaten met een vast
  IP; de hotspot houdt dan zelf zijn 192.168.8.8 en geeft dat bij uitschakelen weer vrij.
- **Internet delen** (vinkje, standaard uit, ook live te wisselen): de hotspot krijgt een
  WinNAT-regel naar de internetverbinding van de pc. De DHCP-server deelt altijd de
  DNS-servers uit je DNS-tab uit, dus ook apparaten die al verbonden zijn hebben meteen
  internet. Geen ICS en geen 192.168.137.x: het blijft ons eigen 192.168.8.x. Dit werkt alleen als
  **Hyper-V** aan staat in Windows; Windows Home heeft dat niet.

### Live ping-test

![Live ping-test met grafiek en statistieken](screenshots/Ping%20Test%20nl.png)

Controleer de bereikbaarheid van elk adres met een continue **2 Hz**-ping (via
`IcmpSendEcho`, geen externe processen): **laatste, gemiddelde, min/max en verlies** in
één tegel, met een live grafiek. Vanuit de netwerkscan ping je een gevonden apparaat met
één klik.

### System tray & sneltoetsen

- **Linkerklik** opent het venster; **rechterklik** geeft een contextmenu met `DHCP` en de
  laatst gebruikte statische IP's (per adapter) - schakelen zonder het venster te openen.
- Het tray-icoon draagt een stip: **groen** is verbonden, **oranje** wisselvallig en **rood**
  misschien geen internet (gemeten met een ping naar de ingestelde DNS); de **hover-tooltip** toont de modus en
  het huidige IP.
- Globale sneltoetsen vanuit elke app: **Ctrl + Alt + D → DHCP** en
  **Ctrl + Alt + S → laatste statische IP**, met een Windows-toast als bevestiging.

### WiFi-automatisering

- Regels als "verbonden met WiFi-netwerk **X** → schakel naar **DHCP** of statisch IP **Y**".
  T8-Lan kijkt elke vijf seconden met welk WiFi-netwerk je verbonden bent en past de regel toe op
  de kaart die op het tabblad **Adapter** gekozen is.

### DNS

- **DNS bij vast IP** (standaard uit) stelt de DNS-servers mee in zodra je een **vast adres** instelt; op
  DHCP komen ze van het netwerk. Kies een aanbieder
  (**Cloudflare / Google / OpenDNS / Quad9 / Custom**), of DNS 1 / DNS 2 zelf invullen.
- Bij **Ongedaan maken** en na het stoppen van de DHCP-server komen ook je eigen DNS-servers terug. Alleen de gewone
  (IPv4): eigen IPv6-servers en de instelling voor versleutelde DNS zet je zelf terug in Windows.
- Een continue bereikbaarheids-ping toont groen/rood onder de DNS-tab als snelle
  internet-status.

### Uiterlijk & installatie

- Klein venster (opent altijd op 240×350, daarna vrij te vergroten) met een fijne
  bewegende gele rand; het onthoudt zijn positie.
- **NSIS-installer** (per machine). De app draait als gewone gebruiker en start automatisch bij
  login, zonder UAC-prompt. Een klein hulpdeel, de Windows-dienst **T8-Lan hulpdeel**, wijzigt de
  netwerkkaart; het start alleen als het nodig is. Alleen voor het installeren, bijwerken en
  verwijderen is een beheerder nodig. Starten met Windows is uit te zetten via **Instellingen →
  Starten met Windows**. Geen bureaublad-snelkoppeling, geen telemetry, geen cloud.
- **Eén instantie**: een tweede start brengt het bestaande venster naar voren.
- **Zes talen** (Nederlands, Engels, Duits, Frans, Italiaans, Spaans): volgt standaard de
  Windows-weergavetaal, aan te passen onder **Instellingen**.
- **Update-melding**: bij het starten kijkt T8-Lan op GitHub of er een nieuwere versie is
  en toont dan een korte melding met downloadknop. Tijdelijk weg te zetten voor 10 starts.
  Bijwerken doe je door het gedownloade bestand te openen; je instellingen blijven.

---

## Beveiliging

Het venster draait als gewone gebruiker; alleen het hulpdeel mag de netwerkkaart wijzigen.
De broncode is **volledig in te zien** (source-available) zodat te verifiëren is dat er
geen data wordt verzonden buiten je eigen machine.

- Geen telemetry, geen analytics, geen calls naar Turn8.io-servers.
- Settings staan lokaal in `%APPDATA%\io.turn8.t8lan\`.
- Enige uitgaande verbindingen: jouw eigen ping-/DNS-target, de update-check bij het
  starten (één verzoek aan de GitHub-API, zonder gegevens over jou), de netwerkscan (je
  eigen subnet, of het bereik dat je zelf kiest), de DHCP-server (alleen op de gekozen adapter, alleen als je hem zelf
  aanzet) en (eerste install op Win10) de WebView2-bootstrapper.

---

## Licentie

**Proprietair, source-available** - zie [LICENSE](LICENSE). De broncode is zichtbaar
voor transparantie en inspectie; het is **geen open source**. Je mag de officiële,
ongewijzigde T8-Lan-applicatie gratis gebruiken (ook commercieel). Kopiëren, wijzigen,
afgeleide werken maken, code hergebruiken of herdistribueren is niet toegestaan.
Voor ander gebruik of licentievragen: info@turn8.io.

---

[**Turn8.io**](https://www.turn8.io) - *improving saves time*
