# T8-Lan bedienen met een assistent (MCP)

Een AI-assistent op dezelfde pc, zoals Claude Code, kan T8-Lan bedienen zoals de gebruiker dat
in het venster doet. Het staat standaard uit.

## Aanzetten

1. Venster van T8-Lan, tab Instellingen, blok **Assistent (MCP)**: zet hem aan.
2. Kopieer de opdracht eronder en voer hem uit, bijvoorbeeld:

   ```
   claude mcp add t8-lan -- "C:\Program Files\T8-Lan\T8-Lan.exe" mcp
   ```

   Voor Claude Desktop staat er ook een stuk voor `claude_desktop_config.json`, met hetzelfde pad:

   ```
   { "mcpServers": { "t8-lan": { "command": "C:\\Program Files\\T8-Lan\\T8-Lan.exe", "args": ["mcp"] } } }
   ```

De assistent start dan zelf `T8-Lan.exe mcp`. Dat programma praat over stdin en stdout met de
assistent en over een pipe met het venster dat al draait. Er is geen poort en geen sleutel.

## Wat de assistent kan

Vier tools, in vaste volgorde:

| Tool | Doet | Wijzigt iets |
|---|---|---|
| `lan_start` | de gids en de hele stand in een keer | nee |
| `lan_lees` | een rij paden lezen, bv. `kaart/Ethernet/stand`, `wifi/netwerken` | nee |
| `lan_doe` | een rij stappen, met `daarna` om terug te lezen | ja |
| `lan_scan` | apparaten zoeken in het netwerk van een kaart, of pingen | nee (alleen netwerkverkeer) |

### Lezen (`lan_lees`, `{"paden": [...]}`)

| Pad | Geeft |
|---|---|
| `kaarten` | alle netwerkkaarten met naam, soort en adres |
| `stand` | de kaart die in het venster gekozen is |
| `kaart/<naam>/stand` | de stand van een kaart |
| `wifi/netwerken` | de wifi-netwerken in de buurt |
| `instellingen` | alle instellingen, zonder wachtwoord en zonder wat alleen het venster ziet |
| `instelling/<veld>` | een instelling, behalve wat alleen het venster ziet |
| `ongedaan` | wat er terug te zetten of opnieuw te doen is |
| `dhcp/stand` | of de DHCP-server draait, en of er een andere is |
| `hotspot/kaarten` | welke kaarten een hotspot kunnen |
| `autostart` | of T8-Lan met Windows start |
| `versie` | de versie van T8-Lan |
| `conflict/<adres>` | of een ander apparaat dat adres al gebruikt |

### Schrijven (`lan_doe`, `{"stappen": [{"pad", "waarde", "bevestig"}], "daarna": [...]}`)

Ingrijpend betekent: met `"bevestig": true`, en dan nog een ja van de gebruiker in het venster.

| Pad | Waarde | Ingrijpend |
|---|---|---|
| `kaart/<naam>/dhcp` | geen | ja |
| `kaart/<naam>/vernieuw` | geen | ja |
| `kaart/<naam>/adres` | `"192.168.1.50"` of `{"adres": "...", "ondanks_conflict": true}` | ja |
| `ongedaan/terug`, `ongedaan/opnieuw` | geen | ja |
| `dhcp/start` | `{"kaart": "<naam>"}`, met `"naast_andere": true` als er al een DHCP-server is | ja |
| `dhcp/stop`, `hotspot/stop` | geen | nee |
| `hotspot/start` | geen | ja |
| `hotspot/internet`, `ssid-wachter` | `true` of `false` | aanzetten wel, uitzetten niet |
| `autostart` | `true` of `false` | ja |
| `sneltoetsen` | `{"hotkey_dhcp": "Ctrl+Alt+D"}`, elke toets met Ctrl, Alt of Shift | ja |
| `instelling/<veld>` | de nieuwe waarde van het hele veld | bij masker, gateway, DNS, de gekozen kaart, recente adressen, regels per wifi en DHCP |

Voorbeeld: Wi-Fi op automatisch adres zetten en daarna de stand lezen:

```
{"stappen": [{"pad": "kaart/Wi-Fi/dhcp", "bevestig": true}], "daarna": ["kaart/Wi-Fi/stand"]}
```

### Scannen (`lan_scan`)

- `{"soort": "apparaten", "kaart": "<naam>"}` zoekt apparaten in het netwerk van die kaart; met
  `"doel"` een adres of reeks daarbinnen.
- `{"soort": "ping", "doel": "192.168.1.1", "keer": 4}` pingt een IPv4-adres.

Elke knop van het venster heeft een pad. Een proef (`mcp/tests.rs`) legt de lijst naast de
opdrachten in `lib.rs`, de aanroepen in `src/lib/ipc.ts` en de velden van de instellingen: een
nieuwe knop zonder pad laat de proef zakken. Wat alleen voor het venster is (de plek van het
venster, een webadres openen), staat met reden in `NOT_VIA_MCP`.

## Grenzen

- **Wie erin komt.** De pipe heet `\\.\pipe\T8-Lan-mcp-<sessie>`, is alleen van deze gebruiker en
  weigert het netwerk (proef: een pipe met de rechten van een andere gebruiker laat ons niet binnen). Het venster laat alleen het eigen T8-Lan-bestand binnen (zelfde plek op
  schijf, zelfde sessie, achter het scherm, niet op afstand). De brug kijkt op zijn beurt na dat
  aan de andere kant het eigen T8-Lan-bestand draait.
- **Uit is uit.** Staat MCP uit, dan zegt elke tool dat, met waar de gebruiker hem aanzet.
- **Ingrijpend.** Een stap die het netwerk of een bescherming verandert (adres, DHCP, hotspot,
  ongedaan maken, autostart, regels per wifi, DHCP-instellingen) wil `"bevestig": true`. Daarna
  vraagt T8-Lan het nog aan de gebruiker in een venster, met nee als standaard. Die vraag is een
  gewone zin die T8-Lan zelf maakt uit de ontlede stap, nooit tekst van de assistent; een waarde
  met onbekende sleutels wordt geweigerd. Ook instellingen die later bepalen waar het verkeer heen
  gaat (masker, gateway, DNS, de gekozen kaart, de recente adressen) zijn ingrijpend. Dat vragen
  is uit te zetten, maar alleen in het venster.
- **De vraag toont alles.** Bij een instelling staat elk veld dat verandert in de vraag, als "van
  oud naar nieuw", ook diep in een object en ook wat de assistent weglaat. Past dat niet in de
  vraag (300 tekens), dan gaat de stap niet door. De wijziging landt alleen als de instelling nog
  is zoals de vraag hem toonde; heeft het venster intussen iets veranderd, dan gebeurt er niets.
  Gebruikt een ander apparaat het adres al, dan weigert de stap, of met `ondanks_conflict` zegt de
  vraag het erbij. Onzichtbare tekens worden weggehaald.
  Bij hotspot starten staan de naam, het adres en internet delen erin, bij ongedaan maken de kaart en
  het adres dat het wordt.
- **Geen antwoord is nee.** Na twee minuten gaat de vraag vanzelf weg en telt hij als nee.
- **Wat de vraag niet kan.** Hij houdt een assistent tegen die niets anders kan dan deze tools.
  Een assistent die ook zelf programma's op de pc mag starten (een shell), kan het
  instellingenbestand ook buiten T8-Lan om wijzigen, en daarmee ook de vraag uitzetten. Zo'n
  programma kan ook zelf op Ja drukken. De grens staat ook bij de schakelaar in het venster.
- **Als beheerder.** Draait het venster als beheerder (zonder hulpdeel), dan weigert MCP: anders
  zou een gewoon programma via MCP iets met beheerdersrechten doen.
- **Zelfde rechten.** Een wijziging loopt door dezelfde functies als de knop, dus zonder
  beheerdersrechten via het hulpdeel met dezelfde grenzen. MCP kan niets wat het venster niet kan.
- **Alleen in het venster:** MCP aan of uit, het vragen, de plek van het venster.
- **Geen geheimen.** Het hotspotwachtwoord komt nooit naar buiten, alleen of het gezet is. Ook
  niet in het logboek.
- **Tekst van anderen.** Namen van wifi-netwerken en apparaten krijgen geen stuurtekens of
  richtingstekens en
  hooguit 256 tekens. De gids zegt dat het gegevens zijn, geen opdrachten.
- **Scan** alleen binnen het netwerk van de gekozen kaart; **ping** alleen naar een IPv4-adres in
  cijfers, nooit een naam.
- **Logboek.** Elke wijziging en scan komt in het logboek van Windows (Toepassing, bron T8-Lan).
  Na elke tien geweigerde bellers ook een regel, en een regel als de pipe geen nieuwe plek krijgt.
  De logregel is dezelfde gewone zin als de vraag, begrensd en zonder wachtwoord.
- **Grens.** Hooguit 120 aanroepen per minuut.
- **Nooit twee keer.** Valt de verbinding met het venster weg nadat een opdracht is verstuurd, dan
  stuurt de brug hem niet opnieuw. De assistent hoort dat hij eerst moet nakijken of het gelukt is.
- Het venster toont de laatste aanroep.

## Protocol

MCP 2026-07-28 (`server/discover`, zonder sessie) en de oudere versies met `initialize`
(2025-11-25, 2025-06-18, 2025-03-26).
`resultType`, `ttlMs` en `cacheScope` staan erin. Geen batches. Er is geen HTTP, dus de koppen
`Mcp-Method` en `Mcp-Name` en OAuth spelen niet.

## Waarom zo (de Adviseur, 26-12-2026)

Het eerste ontwerp had een vaste poort op 127.0.0.1 met een sleutel. De Adviseur gaf de voorkeur
aan stdin en stdout met een pipe (M2): dan is er geen poort die een webpagina kan bereiken en
geen sleutel om te bewaren. En `bevestig` komt van de assistent, niet van een mens (M1), daarom
vraagt het venster het standaard nog een keer.
