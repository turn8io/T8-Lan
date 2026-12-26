## Beveiligingsupdates

De openstaande bekende lekken in dit project staan in
`P:\projects\T8-Updatecheck\projecten\T8-LAN.md` (elke maandag ververst). Lees die bij de
start en werk vóór elke release elke regel met een oplossing weg; "later" bestaat niet,
want elke extra release kost iedere gebruiker tijd. Alleen versies die minstens 7 dagen
gepubliceerd zijn: npm dwingt dat af via `.npmrc` (`min-release-age=7`), voor cargo
`cargo update -p <crate> --precise <versie>`. Regels zonder oplossing blijven staan.

## Releases

Lokaal bouwen en ondertekenen, nooit met GitHub Actions. Volgorde, inrichting en valkuilen
staan in de skills `turn8-github-release` en `turn8-signing`. Houd `CHANGELOG.md` bij per
versie, in dezelfde release.

## Start en werkwijze (verplicht, b.ven 13-12)
- Je werkt in deze hoofdmap op main (bij Core en T8: master), nooit in een eigen worktree. Subagents mogen alleen in de super-boost-modus een eigen werkkopie gebruiken, en die gaat dezelfde dag getest terug naar main.
- Bij elke start, ook na een accountwissel of herstart: lees bovenaan TAKEN.md het NU-blok en de kop `## WEKKERS`, en zet elke wekker daar opnieuw (CronCreate). Komt er een wekker bij of vervalt er een, pas dan meteen `## WEKKERS` aan.
- De algemene afspraken van b.ven staan in P:\manager\afspraken-voor-agents.md. De Manager-sessie bewaakt ze en beslist namens b.ven.
- Houd TAKEN.md bij (bovenaan het NU-blok); commit en push dagelijks.
- Updates en lekreparaties die tot de proefkopie groen zijn, zet je zelf live (kopie vooraf, terugweg klaar, binnen het tijdvak van AFSPRAKEN.md). Niet om "ja live" vragen (b.ven 20-12, regel 45 in afspraken-voor-agents.md).
