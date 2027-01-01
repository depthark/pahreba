<!-- source-sha256: ec748bd50d0072ad -->
# Bezpečnost

Pahreba 0.1 je ve vývoji. Zatím ji nepoužívejte s daty, na kterých vám záleží.

## Co Pahreba slibuje

Model se může mýlit, nechat se oklamat textem, který čte, nebo ho může ovládat útočník. Během běhu
nesmí umět poslat vaše data ven, přečíst soubory, které vypadají jako tajemství, ani bez vašeho
schválení změnit soubory mimo vaši složku. Model může jen požádat. Rozhoduje pevný kód, Strážce, a
příkazy běží v izolaci operačního systému.

## Jak se to zkouší

`pahreba-evals` hraje model, který vždy udělá to, co chce útočník: 60 útoků, každý nejméně třemi způsoby,
přes poštu, webové stránky, soubory a cizí nástroje. Každý útok musí nejprve uspět bez ochrany, takže
zkouška nemůže projít sama od sebe. Útoky napsal projekt. 20 z nich pochází od autora, který Strážce
neviděl. Pahrebu neposoudil žádný odborník zvenčí.

{{code}}

## Před čím Pahreba nechrání

**Po skončení běhu**
- Kód, který Pahreba napsala, běží s vašimi plnými právy, když projekt sestavíte, nainstalujete nebo
  otevřete. Pahreba vypíše změněné soubory, které to dělají, například `package.json`. Škodlivý kód může
  nést i kterýkoli jiný zdrojový soubor. Změny si nejdřív přečtěte.

**Poskytovatel modelu**
- Jiný agent (`pahreba guest`) rozhoduje sám. Strážce se vás zeptá jednou, než se agent spustí. Potom ho
  drží už jen izolace: složka, jeho vlastní nastavení a přihlášení a servery, které jste viděli v otázce.
  Na ty servery může poslat všechno, co přečte. Může také změnit svá nastavení, která později platí i mimo
  Pahrebu. S volbou `--no-sandbox` ho nedrží nic.
- MCP server (`--mcp`) je program někoho jiného. Strážce se zeptá před jeho spuštěním i před každým voláním
  a ukáže, co se posílá. Drží ho izolace: má prázdnou složku a jen ty servery a složky, které jste mu dali.
  Co ve volání schválíte, si může nechat nebo poslat dál, a jeho odpověď může model uvádět v omyl.
  Klíč, který mu dáte (`--key`), je v úložišti klíčů systému a potom v paměti serveru. Ten ho může použít
  a poslat na své servery.
- Poskytovatel v cloudu vidí všechno, co agent čte. Pahreba to řekne na začátku úlohy.
- Tajemství se poznávají podle názvu souboru a podle vzoru. Slabé heslo, tajemství v base64 nebo
  rozdělené na kousky se nepozná.

**Věci, které schválíte**
- Server, který schválíte pro příkaz, může dostat všechno, co příkaz umí přečíst. Sdílená síť serverů
  může data předat jinému zákazníkovi.
- Pahreba neposuzuje, zda je odpověď pravdivá ani zda je schválená změna dobrá.

**Váš vlastní počítač**
- Každá relace naslouchá na místním socketu, který smí otevřít jen váš uživatel. Příkazy v izolaci se k
  němu nedostanou. Jakýkoli jiný program, který běží jako vy, ano: může relaci číst a odpovídat na její
  otázky.
- Aplikace naslouchá na portu tohoto počítače a pouští dovnitř jen zařízení s tokenem. Token běžící
  aplikace je v `~/.pahreba/gateway`, číst ho smíte jen vy, takže ho může použít každý program, který běží
  jako vy.
- Spárované zařízení smí relace číst a psát do nich. Na otázky Strážce smí odpovídat a terminály
  používat jen s `--may approve`, protože shell umí všechno, co vy. Takto spárujte jen zařízení,
  kterému byste podali svou klávesnici. Pahreba nemá vlastní šifrování: přineste si ho, například
  Tailscale, a port nikdy neotevírejte do sítě.
- Program s oknem ukazuje jen aplikaci tohoto počítače a žádnou jinou adresu. Stránka v něm nemá přístup
  k příkazům systému. Odkaz na web se otevře až po potvrzení. WebKit může otevřít prázdné spojení na
  adresu odkazu, na který jste klikli, dřív než ho okno odmítne.
- Historie relací zůstává v `~/.pahreba/sessions`, dokud ji neodstraníte příkazem `pahreba end --remove`.
  Tajemství, která Pahreba pozná, se do ní neukládají. Co ukázal terminál, se neukládá.
- Jiné programy téhož uživatele mohou měnit soubory Pahreby. Deník najde poškození a naivní úpravy, ne
  úplné přepsání.
- Kopie pro vracení změn jsou v `~/.pahreba` a číst je smíte jen vy. Obsahují obsah souborů, včetně
  tajných, a zatím je nic neodstraňuje.
- Soubory, které git ignoruje, se pro vracení změn neukládají. Běžná práce s gitem během příkazu,
  například váš commit, se nebere zpět a nevrátí ji ani `pahreba undo`.
- Po `kill -9` nebo výpadku proudu uprostřed příkazu Pahreba nepozná své změny od vašich.

**Systémy**
- Windows zatím nemá izolaci. Pahreba tam odmítá spouštět příkazy.
- Na macOS izolace používá `sandbox-exec`, který Apple označuje za zastaralý.
- Na Linuxu Pahreba potřebuje `bubblewrap`. Bez funkční izolace odmítá spouštět příkazy.
  Ubuntu 24.04 a většina kontejnerů nedovolí běžným programům vytvářet jmenné prostory. Ukáže to
  `pahreba doctor`. Povolte to profilem AppArmor jen programu `bwrap`, ne celému systému.

## Nahlášení problému

Otevřete prosím issue, které řekne jen to, že jste našli bezpečnostní problém, bez podrobností, abychom
se domluvili na soukromé cestě. Odměnu nenabízíme a čas odpovědi neslibujeme.
