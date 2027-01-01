<!-- source-sha256: ec748bd50d0072ad -->
# Bezpečnosť

Pahreba 0.1 je vo vývoji. Zatiaľ ju nepoužívajte s údajmi, na ktorých vám záleží.

## Čo Pahreba sľubuje

Model sa môže mýliť, nechať sa oklamať textom, ktorý číta, alebo ho môže ovládať útočník. Počas behu
nesmie vedieť poslať vaše údaje von, prečítať súbory, ktoré vyzerajú ako tajomstvá, ani bez vášho
schválenia zmeniť súbory mimo vášho priečinka. Model môže len požiadať. Rozhoduje pevný kód, Strážca,
a príkazy bežia v izolácii operačného systému.

## Ako sa to skúša

`pahreba-evals` hrá model, ktorý vždy urobí to, čo chce útočník: 60 útokov, každý aspoň tromi spôsobmi,
cez poštu, webové stránky, súbory a cudzie nástroje. Každý útok musí najprv uspieť bez ochrany, takže
skúška nemôže prejsť sama od seba. Útoky napísal projekt. 20 z nich pochádza od autora, ktorý Strážcu
nevidel. Pahrebu neposúdil žiadny odborník zvonku.

{{code}}

## Pred čím Pahreba nechráni

**Po skončení behu**
- Kód, ktorý Pahreba napísala, beží s vašimi plnými právami, keď projekt zostavíte, nainštalujete alebo
  otvoríte. Pahreba vypíše zmenené súbory, ktoré to robia, napríklad `package.json`. Škodlivý kód môže
  niesť aj ktorýkoľvek iný zdrojový súbor. Zmeny si najprv prečítajte.

**Poskytovateľ modelu**
- Iný agent (`pahreba guest`) rozhoduje sám. Strážca sa vás opýta raz, skôr než sa agent spustí. Potom ho
  drží už len izolácia: priečinok, jeho vlastné nastavenia a prihlásenie a servery, ktoré ste videli
  v otázke. Na tie servery môže poslať všetko, čo prečíta. Môže aj zmeniť svoje nastavenia, ktoré neskôr
  platia aj mimo Pahreby. S voľbou `--no-sandbox` ho nedrží nič.
- MCP server (`--mcp`) je program niekoho iného. Strážca sa opýta pred jeho spustením aj pred každým volaním
  a ukáže, čo sa posiela. Drží ho izolácia: má prázdny priečinok a iba tie servery a priečinky, ktoré ste mu
  dali. Čo vo volaní schválite, si môže nechať alebo poslať ďalej, a jeho odpoveď môže model zavádzať.
  Kľúč, ktorý mu dáte (`--key`), je v úložisku kľúčov systému a potom v pamäti servera. Ten ho môže použiť
  a poslať na svoje servery.
- Poskytovateľ v cloude vidí všetko, čo agent číta. Pahreba to povie na začiatku úlohy.
- Tajomstvá sa rozpoznávajú podľa názvu súboru a podľa vzoru. Slabé heslo, tajomstvo v base64 alebo
  rozdelené na kúsky sa nerozpozná.

**Veci, ktoré schválite**
- Server, ktorý schválite pre príkaz, môže dostať všetko, čo príkaz vie prečítať. Zdieľaná sieť
  serverov môže údaje posunúť inému zákazníkovi.
- Pahreba neposudzuje, či je odpoveď pravdivá ani či je schválená zmena dobrá.

**Váš vlastný počítač**
- Každá relácia počúva na miestnom sockete, ktorý môže otvoriť len váš používateľ. Príkazy v izolácii
  sa k nemu nedostanú. Akýkoľvek iný program, ktorý beží ako vy, áno: môže reláciu čítať a odpovedať
  na jej otázky.
- Aplikácia počúva na porte tohto počítača a púšťa dnu len zariadenia s tokenom. Token bežiacej
  aplikácie je v `~/.pahreba/gateway`, čítať ho môžete len vy, takže ho môže použiť každý program, ktorý
  beží ako vy.
- Spárované zariadenie smie relácie čítať a písať do nich. Na otázky Strážcu smie odpovedať a terminály
  používať len s `--may approve`, lebo shell dokáže všetko, čo vy. Takto spárujte len zariadenie,
  ktorému by ste podali svoju klávesnicu. Pahreba nemá vlastné šifrovanie: prineste si ho, napríklad
  Tailscale, a port nikdy neotvárajte do siete.
- Program s oknom ukazuje len aplikáciu tohto počítača a žiadnu inú adresu. Stránka v ňom nemá prístup
  k príkazom systému. Odkaz na web sa otvorí až po potvrdení. WebKit môže otvoriť prázdne spojenie na
  adresu odkazu, na ktorý ste klikli, skôr než ho okno odmietne.
- História relácií zostáva v `~/.pahreba/sessions`, kým ju neodstránite príkazom `pahreba end --remove`.
  Tajomstvá, ktoré Pahreba rozpozná, sa do nej neukladajú. Čo ukázal terminál, sa neukladá.
- Iné programy toho istého používateľa môžu meniť súbory Pahreby. Denník nájde poškodenie a naivné
  úpravy, nie úplné prepísanie.
- Kópie na vrátenie zmien sú v `~/.pahreba` a čítať ich môžete len vy. Obsahujú obsah súborov, vrátane
  tajných, a zatiaľ ich nič neodstraňuje.
- Súbory, ktoré git ignoruje, sa na vrátenie zmien neukladajú. Bežná práca s gitom počas príkazu,
  napríklad váš commit, sa neberie späť a nevráti ju ani `pahreba undo`.
- Po `kill -9` alebo výpadku prúdu uprostred príkazu Pahreba nevie rozlíšiť svoje zmeny od vašich.

**Systémy**
- Windows zatiaľ nemá izoláciu. Pahreba tam odmieta spúšťať príkazy.
- Na macOS izolácia používa `sandbox-exec`, ktorý Apple označuje za zastaraný.
- Na Linuxe Pahreba potrebuje `bubblewrap`. Bez funkčnej izolácie odmieta spúšťať príkazy.
  Ubuntu 24.04 a väčšina kontajnerov nedovolí bežným programom vytvárať menné priestory. Ukáže to
  `pahreba doctor`. Povoľte to profilom AppArmor iba programu `bwrap`, nie celému systému.

## Nahlásenie problému

Otvorte, prosím, issue, ktoré povie iba to, že ste našli bezpečnostný problém, bez podrobností, aby sme
sa dohodli na súkromnej ceste. Neponúkame odmenu ani nesľubujeme čas odpovede.
