# Wijzigingen per versie

Nieuwste bovenaan. De datum is de publicatiedatum van de release op GitHub; de installer
heet steeds `T8-Lan-v<major.minor>-setup.exe`. Bijwerken hoort bij elke release, in dezelfde
commit.

## 0.6.4 - 2026-12-29

### Nieuw
- De netwerkscan herkent meer cameramerken, ook als een camera geen ONVIF antwoordt: EZVIZ, Imou, Tiandy,
  i-PRO, GeoVision, Arecont Vision, Dallmeier, ACTi, Verkada, Lorex, TVT, Sunell en Provision-ISR. En de intercoms
  van Akuvox, Commend, DoorBird, Siedle, Fermax en Aiphone.
- Een AI-assistent op de pc, zoals Claude Code, kan T8-Lan bedienen (MCP). Het staat uit tot je het aanzet in
  Instellingen, onder Assistent (MCP); daar staat ook de opdracht om hem toe te voegen. Wat je netwerk verandert,
  vraagt T8-Lan eerst aan jou. Uitleg in `docs/mcp.md`.

### Gewijzigd
- T8-Lan draait nu als gewone gebruiker. Een klein hulpdeel, een dienst van Windows, wijzigt de netwerkkaart. De
  installer plaatst het, werkt het bij en haalt het weg; alleen daarvoor is nog een beheerder nodig. Lukt het
  plaatsen niet, dan vraagt T8-Lan bij het starten om een beheerder, zoals voorheen.
- Verwijderen laat niets achter: geen dienst, geen map en geen regel in het register. Alleen je instellingen
  blijven staan, tenzij je kiest om die ook te wissen. Is een
  netwerkkaart nog niet teruggezet omdat hij los is, dan kun je hem eerst aansluiten. Alleen bij een gebruiker die
  op dat moment niet is aangemeld, blijft een startregel staan; die doet niets meer.
- Duidelijkere teksten op de plekken waar je moest raden, in alle zes talen. Onder meer: de voorbeeldadressen
  heten nu "Pc voor Hik Cam", want het is het adres voor de pc zelf; er staat bij dat je op Enter moet drukken;
  en bij het starten van de DHCP-server staat dat de kaart zolang een ander adres en geen internet heeft.
- Bij DNS, sneltoetsen en WiFi-regels staat er wat ze doen en wanneer. Na het scannen heet de knop "Scan opnieuw".
- Bij bijwerken staat in de installer "Niets verwijderen, alleen installeren" vooraf aan; doorklikken is genoeg en
  de instellingen blijven. Draaide de DHCP-server of hotspot nog, dan zet de installer de netwerkkaart terug.
- Een lang DNS-adres past nu helemaal in het veld, ook in het Engels, Duits, Frans en Italiaans.
- De installer zegt aan het eind waar je T8-Lan vindt, en bij verwijderen dat een vast adres op de netwerkkaart blijft staan.
- Kan T8-Lan niet opslaan hoe je kaart stond (het vangnet bij een harde stop), dan staat dat nu in het logboek van
  Windows (Toepassing, bron T8-Lan) in plaats van nergens.
- Lukt het niet om starten met Windows in te stellen, dan staat dat nu ook in dat logboek.
- De dienst en het starten met Windows kijken nu op dezelfde manier of T8-Lan in Program Files staat: ook Program Files (x86), zonder op hoofdletters te letten, en nooit met `..` in het pad.
- De foutuitleg van de MCP-koppeling noemt nu gegarandeerd elk pad dat werkt; een proef bewaakt dat.
- Bijgewerkt: tokio 1.55.0.

### Hersteld
- Gaat internet delen niet uit, dan zegt T8-Lan dat en ruimt de volgende start het op. Eerst bleef het stil aan staan.
- Is niet te lezen welke DNS-servers een kaart had, dan ziet T8-Lan dat niet meer aan voor "geen eigen servers".
- Kies je voor beide wissels dezelfde sneltoets, dan zegt T8-Lan dat. Eerst kreeg een ander programma de schuld.
- Pingen stopt nu altijd als je het tabblad verlaat.
- Lukt Ongedaan maken niet, dan kun je het nog een keer proberen. Eerst was de vorige instelling dan kwijt.
- Een sneltoets zonder Ctrl, Alt, Shift of Windows wordt nu overal geweigerd, niet alleen in het venster.
- Mislukt een wissel van adres, dan blijft het adres dat je typte in het veld staan.
- Zelf ingestelde DNS-servers komen nu terug bij Ongedaan maken, bij het stoppen van de DHCP-server en na
  een stroomuitval. Eerst gingen ze verloren, en had een kaart met een vast adres na Ongedaan maken soms
  geen DNS meer. Dit geldt voor gewone DNS-servers (IPv4). Eigen IPv6-servers en de instelling voor
  versleutelde DNS zet T8-Lan niet terug. Kan T8-Lan niet zien wat er stond, dan blijft het van de DNS af en meldt dat.
- Zijn er twee gebruikers aangemeld, dan zet het T8-Lan van de tweede de netwerkkaart van de eerste niet meer
  terug terwijl diens DHCP-server nog draait.
- Was een netwerkkaart na een harde stop losgekoppeld, dan onthoudt T8-Lan zijn vorige instelling ook als de
  DHCP-server intussen op een andere kaart draait.
- Of de pc zijn naam aanmeldt bij de DNS-server, blijft staan zoals het was. T8-Lan zette dat altijd aan.
- Kan T8-Lan niet opslaan hoe je netwerkkaart stond, dan krijg je daar een melding van.
- Instellingen kunnen niet meer stil verdwijnen. Valt de stroom uit tijdens het bewaren of is het bestand
  beschadigd, dan gebruikt T8-Lan de vorige versie en meldt dat; het beschadigde bestand blijft bewaard. Klopt
  er een instelling niet, dan blijft de rest staan.
- Draait T8-Lan twee keer met dezelfde instellingen, of bewaart een wissel net iets terwijl jij iets wijzigt,
  dan gaat geen van beide wijzigingen verloren.
- Lukt het lezen van de instellingen even niet, dan wisselt T8-Lan niet naar een ander masker of andere DNS, en
  zet het "starten met Windows" niet ongevraagd weer aan.
- Zet Windows "geen DNS-server" neer als 0.0.0.0, dan zet T8-Lan dat bij Ongedaan maken niet meer terug als
  DNS-server.
- Zet je internet delen om terwijl de hotspot net stopt, dan toont T8-Lan de hotspot daarna niet meer ten onrechte
  als aan.
- Lukt internet delen niet, dan zegt T8-Lan nu wat ervoor nodig is: Hyper-V moet aan staan in Windows, en Windows
  Home heeft dat niet. Eerst wees de melding naar een ander programma.
- Een nieuwe sneltoets vastleggen kan het venster niet meer laten vastlopen.
- Zijn de instellingen bij een sneltoets even niet te lezen, dan wisselt T8-Lan niets en meldt dat. Eerst viel het terug
  op de standaardtoetsen.
- Ping zegt het nu als het adres niet te bereiken is omdat de kabel of route ontbreekt, in plaats van alleen verlies.
- Zet een assistent (MCP) de hotspot of internet delen om, dan toont het venster dat meteen.

### Beveiliging
- Elke pc krijgt een eigen willekeurig hotspotwachtwoord in plaats van het bekende uit de handleiding. Het
  staat in het venster; een zelfgekozen wachtwoord blijft staan.
- De zoekvraag naar Hikvision-camera's luistert alleen nog op de netwerkkaart van de scan, niet op de andere
  kaarten van de pc. Een camera uit een ander netwerk komt zo ook niet meer in de lijst.
- De firewallregel van T8-Lan laat alleen nog UDP binnen, het enige wat T8-Lan ontvangt (DHCP en de netwerkscan).
- Alleen beheerders kunnen de herstelgegevens schrijven, en T8-Lan kijkt dat na voor het iets terugzet.
- Een ander programma kan T8-Lan niet meer via een koppeling in de map met instellingen ergens anders laten
  schrijven. Van beschadigde instellingen bewaart T8-Lan er hooguit drie, en niet langer dan 30 dagen.
- `zbus` 6.8.0 (RUSTSEC-2026-0724). Ook `zbus` 5.19.0 staat er nog in, via twee onderdelen van Tauri; het gemelde lek
  is dus nog niet weg. Beide zitten alleen in de Linux-build, niet in die voor Windows.
- `field-offset` 0.3.7 is ingetrokken door de maker en `zbus_names`, `zvariant` en `zvariant_derive` krijgen geen onderhoud
  meer. Ze staan in `Cargo.lock`, maar zitten niet in de versie voor Windows.

## 0.6.3 - 2026-12-29

Versie 0.6.2 is overgeslagen; alles daaruit zit hierin.

### Nieuw
- De DHCP-server kijkt voor het starten vijf seconden of er al een andere DHCP-server is, zoals een router. Zo
  ja, dan noemt T8-Lan het adres en vraagt een extra bevestiging; twee naast elkaar mag. Was er geen andere en
  komt er tijdens het draaien een bij, dan gaat die van T8-Lan uit, gaat de netwerkkaart terug naar de vorige
  instelling en komt er een pop-up.

### Gewijzigd
- **Nieuw icoon**: het gele T8-vlak met een netwerkboom, voor het programma, de installer en het
  systeemvak. Elke maat is apart getekend, dus het blijft ook klein scherp.
- De installer vraagt niet meer om een map. T8-Lan komt altijd in Program Files en start daar
  automatisch. Stond het in een andere map, dan verhuist het bij het bijwerken mee; de instellingen
  blijven.
- Het gekleurde bolletje in het systeemvak (verbinding goed, wisselvallig of weg) is ruim 40%
  kleiner en bedekt veel minder van het icoon.

### Beveiliging
- Een apparaat met een verkeerd gecodeerde naam in zijn ONVIF-antwoord kon T8-Lan tijdens een
  netwerkscan laten stoppen. Dat is verholpen.
- Strengere controle op wat apparaten tijdens een scan terugsturen: alleen echte adressen, geen
  doorverwijzing naar een ander apparaat, en een grens op tijd en aantal.
- De DHCP-server geeft een apparaat dat zelf een adres claimt dat eerst voor twee minuten, en een
  apparaat kan alleen zijn eigen adres weigeren.
- T8-Lan en de installer starten hulpprogramma's van Windows altijd uit de systeemmap. T8-Lan
  staat voortaan altijd in Program Files, waar andere programma's het niet kunnen vervangen.
- Wat T8-Lan na een harde stop moet terugzetten, staat op een plek waar alleen een beheerder kan
  schrijven, en wordt eerst gecontroleerd.
- Het venster heeft alleen de rechten die het gebruikt en opent alleen gewone webadressen.
- De WiFi-hotspot start niet meer met het standaardwachtwoord uit de handleiding. Kies een eigen wachtwoord;
  apparaten die nog met het oude verbonden, moet je daarna een keer opnieuw verbinden.
- Andere programma's kunnen het venster van T8-Lan niet meer via instellingen van WebView2 (het onderdeel van
  Microsoft dat het venster toont) andere onderdelen laten laden of laten meekijken.

### Verbeterd
- Stopt T8-Lan hard (stroomuitval, een crash, of de installer die het programma afsluit) terwijl de
  DHCP-server of hotspot draait, dan zet de volgende start de netwerkkaart terug zoals hij was en
  ruimt de hotspot en het delen van internet op.
- Een netwerkscan houdt zijn uitslag als u tijdens de scan een ander tabblad opent.
- Er loopt altijd maar een wissel tegelijk, dus een dubbele klik geeft geen half ingestelde kaart
  meer. Draait de DHCP-server op een kaart, dan vraagt T8-Lan die eerst te stoppen.
- Instellingen gaan niet meer verloren als er twee wijzigingen tegelijk zijn. Een beschadigd
  instellingenbestand blijft bewaard als `settings.kapot.json`.
- Een veld aanklikken en weer wegklikken verandert niets meer aan de netwerkkaart; Escape zet de oude
  waarde terug.
- Een fout masker, IP-adres of DNS-server wordt niet meer bewaard of ingesteld, en T8-Lan zegt wat er
  niet klopt. Half getypte DNS-servers komen niet meer op de kaart terecht.
- Lukt bewaren, instellen of pingen niet, dan staat de reden in beeld en springt de schakelaar terug.
- Een sneltoets opnieuw vastleggen voert hem niet meer uit. Is de toets al in gebruik bij een ander
  programma, dan meldt T8-Lan dat.
- Na een wissel via het systeemvak of een sneltoets toont het venster de gekozen kaart, niet de eerste
  die aan staat.
- Zet je de pc uit of meld je je af terwijl de DHCP-server of hotspot draait, dan zet T8-Lan de netwerkkaart
  meteen terug.
- Ook bij het verwijderen van T8-Lan gaat de netwerkkaart terug naar de vorige instelling.
- Teksten die in een van de zes talen niet pasten, staan nu heel in beeld: de knop om te annuleren bij de
  DHCP-waarschuwing, lange DNS-adressen, de gateway en de naam van een netwerkkaart zonder verbinding.
- Een netwerkkaart die er niet meer is, wordt als niet gevonden gemeld in plaats van met lege velden.
- Een onmogelijk scanbereik (zoals 999.999.999.1) wordt niet meer bewaard.
- Een tweede vraag in beeld wacht op het antwoord op de eerste.
- De DHCP-tab noemt weer de netwerkkaart waarop de server draait.
- Duidelijker teksten in het Nederlands en Engels: "Eerste adres" en "Aantal adressen" in plaats van
  pool en scope, en waarschuwingen bij de scan die zeggen wat er aan de hand is.
- Foutmeldingen zeggen in gewone taal wat er mis is en wat u kunt doen, in het Nederlands of Engels (de
  taal van T8-Lan). Ook de Windows-melding na een sneltoets volgt die taal, en een lange melding blijft langer staan.
- De scan vindt weer camera's die alleen op een rechtstreekse vraag antwoorden. In een netwerk met veel
  lege adressen duurde die vraag te lang en werd het antwoord niet meer gelezen.
- De omschrijving bij gevonden relaiskaarten en Hikvision-apparaten volgt de taal van T8-Lan.
- Een Cisco- of Samsung-apparaat wordt bij de scan niet meer als Hikvision-camera getoond, en toegangscontrole
  van Bosch niet meer als camera.
- De scan kent veel meer MAC-adressen van Hikvision, Dahua, Uniview, Hanwha en Amcrest, zodat een camera
  minder vaak "merk onbekend" krijgt.
- Een 2N-intercom krijgt zijn type niet meer dubbel achter zijn naam, en houdt zijn merk ook als hij zijn type niet geeft.
- Tien meldingen zijn herschreven, zodat er in gewone taal staat wat u kunt doen, zoals bij geen adres, een bezet adres of een verkeerd masker.
- Lukt een sneltoets niet omdat er geen kaart of adres gekozen is, dan komt daar nu ook een Windows-melding van.

### Onder de motorkap
- De code van de scan, de DHCP-server en de hotspot is opgeruimd en in kleinere delen gesplitst; ze
  werken hetzelfde.

### Bekend punt
- Internet delen via de hotspot werkt alleen als Hyper-V aan staat in Windows; Windows Home heeft dat niet. Zonder
  Hyper-V gaat het niet aan en noemt de melding de verkeerde oorzaak. Dat was in 0.6.1 ook al zo.

## 0.6.1 - 2026-12-03

### Nieuw
- Netwerkscan herkent **Devantech-relaiskaarten** (Robot Electronics ETH002 en ETH002-B).
  Per adres een leesopdracht op TCP-poort 17494 ("Get Module Info", alleen voor apparaten
  die geen camera zijn) geeft type, hardware- en firmwareversie, ook in een ander bereik.
  Daarnaast één broadcast op UDP-poort 30303: zo verschijnt ook een kaart die zonder
  DHCP-server op zijn noodadres 192.168.0.200 staat, met de melding dat de pc eerst in
  dat subnet moet.

### Beveiliging
- `url` 2.5.9 (RUSTSEC-2026-0592) en `cookie` 0.18.3 (RUSTSEC-2026-0594). `glib` 0.18 blijft:
  het zit alleen in de Linux-build van Tauri (via `gtk` 0.18) en is zonder nieuwe Tauri niet
  bij te werken.

## 0.6.0 - 2026-11-13

### Nieuw
- Netwerkscan in een **ander bereik**: het driehoekje in de scanknop opent een keuzemenu
  met "Eigen subnet" en je eigen bereiken ("192.168.101.1-254" of "192.168.101.0/24").
  Bereiken voeg je daar toe of verwijder je; ze blijven bewaard. Zo'n scan loopt via de
  router, met ping, poortchecks en ONVIF per adres; ARP en SADP werken daar niet en dat
  staat erbij.
- **ONVIF-probe rechtstreeks per adres**, naast de multicast. Camera's geven zo hun type
  terug, ook als multicast niet aankomt en ook vanuit een ander VLAN.
- Waarschuwing in de scan als SADP niet kon luisteren (poort 37020 bezet) of als de
  firewallregel voor de draaiende exe ontbreekt.

### Gewijzigd
- Het scanbereik volgt het **subnetmasker** van de adapter (tot /22, 1022 adressen) in
  plaats van altijd het /24 rond het adapter-IP.
- ARP-sweep en TCP-checks lopen via de **gekozen netwerkkaart**. Op een pc met meerdere
  kaarten koos Windows er eerder zelf een, waardoor een scan vrijwel leeg kon blijven.
- Het cameratype komt uit de ONVIF-scope `hardware` (altijd gevuld) in plaats van `name`
  (aanpasbaar, soms leeg), met het merk ervoor: "Hikvision DS-2CD2387G3-LIS2UY/SL" waar
  eerder alleen het kale typenummer stond.
- Merk en type zijn gescheiden velden. Bij meerdere bronnen voor hetzelfde IP wint de
  betrouwbaarste (apparaat zelf, SADP, ONVIF-hardware, ONVIF-naam, MAC-adres) in plaats van
  het label met een spatie erin.
- Vijf Hikvision-MAC-reeksen toegevoegd: 08:CC:81, 0C:75:D2, 04:EE:CD, 88:DE:39, CC:13:F3.
- Een pc of printer die WS-Discovery spreekt zonder ONVIF telt niet meer als camera.
- **Ping** begint met het subnet van de netwerkkaart ("192.168.1.") in plaats van 1.1.1.1:
  alleen het laatste getal intikken om te zien of een adres vrij is.
- Ping toont vóór de start "Stel een IP-adres in en druk op Start" in plaats van
  "Wachten op data...".
- De statuskaart toont een probleem in plaats van waarden als er niets te tonen valt:
  **"Geen IP ontvangen"** (DHCP zonder server, met het noodadres klein eronder en een
  knop **"Opnieuw aanvragen"** die `ipconfig /renew` doet, met een limiet van 12 seconden)
  en **"Geen verbinding"** (geen link op de kaart). Een monteur ziet zo meteen dat 169.254.x.x geen echt IP is.

### Opgelost
- Een adapter met DHCP aan maar zonder DHCP-server (Windows-noodadres 169.254.x.x, APIPA)
  werd als "statisch" getoond, en "Schakel naar DHCP" faalde met "DHCP is already enabled".
  De app leest nu de DHCP-vlag van de adapter in plaats van het antwoord van de server.

### Beveiliging
- Geen nieuwe meldingen met een oplossing sinds 0.5.1 (updatecheck van 9-11-2026); de regels
  zonder bekende oplossing staan nog open.

## 0.5.1 - 2026-11-13

### Nieuw
- Netwerkscan herkent **intercoms**, zonder inloggen: **2N** (type, firmware en serienummer
  via het open `/api/system/info`) en **Zenitel/Stentofon** (merk en firmware uit de
  StationWeb-loginpagina), met het MAC-adres als vangnet voor beide merken. Een 2N werd
  eerder als "camera, merk onbekend" getoond.

### Gewijzigd
- De http(s)-probes van de scan lopen via WinHTTP (de HTTP-stack van Windows zelf), dus
  https naar apparaten met een self-signed certificaat werkt zonder extra crates.
- Repo: geen GitHub Actions-build meer, releases worden lokaal gebouwd en ondertekend; dode
  scripts (`rename-installer.ps1`, `scripts\sign.ps1`, npm-script `release`) en de
  ongebruikte vertaalsleutel `dns.custom` verwijderd; `CLAUDE.md` en dit bestand toegevoegd.

### Beveiliging
- vite 6.4.5 en quick-xml 0.41.0 (via wayland-scanner 0.31.11), alleen versies van minstens
  7 dagen oud. glib en event-listener uit de lijst zijn Linux-only en zitten niet in de
  Windows-installer.

## 0.5.0 - 2026-10-26

### Nieuw
- Hotspot op een **gekozen WiFi-kaart**: Automatisch of een van de fysieke kaarten. De app
  kiest zelf de techniek (Wi-Fi Direct of hosted network) en controleert aan het MAC-adres of
  de hotspot echt op die kaart staat; anders probeert hij de andere techniek of geeft één
  duidelijke melding.
- **Internet delen** via de hotspot (vinkje, standaard uit): een WinNAT-regel voor het
  hotspot-subnet, ook live aan en uit te zetten. Geen ICS, geen 192.168.137.x; het blijft
  192.168.8.x. De DHCP-server deelt altijd de DNS-voorkeur uit de DNS-tab uit.
- **DHCP-server optioneel** op de hotspot: standaard aan, uit te zetten voor apparaten met een
  vast IP. De hotspot houdt dan zelf 192.168.8.8.

### Gewijzigd
- Standaardwachtwoord van de hotspot is `T8online`; een opgeslagen oude standaard
  (`turn8-lan`) gaat automatisch mee.
- Netwerkkaart-dropdown: zo breed als het venster, verbindingsstip per kaart, verbonden
  kaarten bovenaan.
- DNS-gezondheid kleurt het wereldbol-icoon groen of rood in plaats van een streep eronder.
- Turn8-logo met het echte verloop (SVG en PNG).

### Opgelost
- De netwerkkaart-dropdown sloot zodra je erin scrolde.
- De hotspot startte wel, maar werd afgebroken op kaarten waarvan de virtuele adapter de naam
  van de fysieke kaart erft (o.a. Qualcomm FastConnect 7800): "virtuele hotspot-adapter niet
  gevonden".
- Restanten na een crash of hard afsluiten (server-IP, hosted network, NAT) worden bij de
  volgende start opgeruimd; bij stoppen geeft de hotspot alles weer vrij.

### Beveiliging
- Afhankelijkheden met een bekend lek bijgewerkt, alleen naar versies van minstens 7 dagen
  oud: vite 6.4.4, postcss 8.5.31, nanoid 3.3.20, browserslist 4.29.4,
  baseline-browser-mapping 2.11.29, source-map-js 1.2.2, @babel/core 7.29.7, tokio 1.53.3,
  anyhow 1.0.103, serde_with 3.21.0, plist 1.10.1, notify-rust 4.18.2 (quick-xml 0.42.0).
  `.npmrc` dwingt die wachttijd af (`min-release-age=7`).

## 0.4.0 - 2026-10-03

- Nieuw: **WiFi-hotspot** met de eigen DHCP-server erachter (Wi-Fi Direct; eigen netwerknaam en
  wachtwoord; zelfde 192.168.8.8 en pool als bij de kabel; geen internet-delen).
- Installer en uninstaller met het Turn8-logo in de kopbalk en het T8-Lan-icoon.
- Tray: oranje stip bij een wisselvallige verbinding.
- Eerste **ondertekende** release (Azure Trusted Signing, Turn8.io BV) via
  `scripts/release-signed.ps1`.
- Opgelost: keuzevelden staken bij lange teksten (NL, DE) buiten de tegels; het achtste
  tab-icoon viel buiten beeld (venster opent op 240 pixels breed); DHCP-tab zonder infoteksten.

## 0.3.2 - 2026-10-03

- WiFi-hotspot (eerste versie) en de twee layoutfixes; 0.4.0 is de definitieve release hiervan.

## 0.3.1 - 2026-10-03

- Nieuw: **update-melding bij het starten**. Eén verzoek aan GitHub Releases; bij een nieuwere
  versie een melding in de huisstijl met een regel over wat er nieuw is, Downloaden, Later en
  "10 starts niet tonen".

## 0.3.0 - 2026-10-03

- Nieuw: **ingebouwde DHCP-server** (tab DHCP). Zet de gekozen kaart op 192.168.8.8 en deelt
  uit vanaf 192.168.8.100 (50 adressen); uitgegeven adressen live met MAC en hostnaam; altijd
  een waarschuwing vooraf; luistert alleen op de gekozen kaart; bij uitschakelen krijgt de
  kaart zijn oude instellingen terug.
- Nieuw: **zes talen** (Nederlands, Engels, Duits, Frans, Italiaans, Spaans), standaard de
  taal van Windows; Instellingen-tab met tandwiel.
- Opgelost: T8-Lan startte niet meer mee na een herstart (eigen starttaak zonder de
  accu-beperkingen van Windows); meerdere exemplaren tegelijk (nu één instantie); online- en
  offline-status als stip op het tray-icoon, pas rood na twee gemiste pings.
- Venster vrij te vergroten en te verkleinen; opent compact.
- Netwerkscan: tweede ronde voor gemiste apparaten, ONVIF-herkenning van vrijwel elk
  cameramerk, Hikvision SADP v3.1 met firmwareversie en activeringsstatus.
- Programma heet `T8-Lan.exe`; bevestigingsvragen in de huisstijl; installer 1,3 MB.

## 0.2.0 - 2026-05-28

- Fieldtest. Soepeler slepen van het venster; LICENSE en README (directe downloadlink,
  bedrijfsnaam Turn8.io) bijgewerkt.

## 0.1.0 - 2026-05-22

- Eerste fieldtest: snel schakelen tussen statisch IP en DHCP per netwerkkaart (ook via het
  tray-menu), netwerkscan met apparaatherkenning (camera's en NVR's met merk en type,
  alarmpanelen), live ping-test met grafiek en statistieken. Geen account, geen telemetry,
  geen cloud.
