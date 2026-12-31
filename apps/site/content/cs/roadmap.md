<!-- source-sha256: 59d827262b12cf66 -->
# Plán

Bez termínů. Vydání se zveřejní až tehdy, když ono i ta před ním prošla svými podmínkami. Stavět se může
dřív: 30. prosince 2026 majitel požádal, aby se na dalších vydáních pracovalo hned. Mapa funkcí s
podrobnostmi je v [design/host-and-clients.md](design/host-and-clients.md) (anglicky).

Stav k 31. prosinci 2026: z 0.2 a 0.3 jsou hotové relace, vlastní kopie projektu, terminály, hostující agenti,
šablony a dovednosti, MCP servery, hledání, export, větvení rozhovoru a `--wait` pro skripty; z 0.4 a 0.5
aplikace v prohlížeči, okno pro macOS, webová stránka a párování zařízení. Z 0.2 a 0.3 ještě chybějí podagenti
a klíče pro MCP servery, které je potřebují. Nic z toho ještě není vydané: podmínky níže zůstávají otevřené.

| Vydání | Co člověk dostane | Podmínka |
|---|---|---|
| **0.1** (teď) | Bezpečný agent v terminálu | 0 úniků v 60 útocích, CI na třech systémech, cizí člověk ho umí spustit podle README |
| **0.2** | Zavřete terminál a práce pokračuje. Víc úloh najednou, každá ve vlastní kopii projektu | Zabité relace neopakují žádný příkaz a neztratí historii; příkaz v izolaci se k relaci nedostane |
| **0.3** | Terminály a hostující agenti (Pi, Claude Code, Codex) v tomtéž seznamu. API pro skripty | Nepřátelský výstup terminálu nemůže nic schválit ani zfalšovat; 50 relací v rámci limitu paměti |
| **0.4** | Okno: karty, rozdělení, prohlížení změn. Webová stránka se soubory ke stažení | Nevidomí testeři dokončí s NVDA, VoiceOver a Orca tytéž úlohy jako ostatní; podepsané instalátory |
| **0.5** | Telefon, prohlížeč, další počítače | Ukradené nebo odebrané zařízení nemůže nic; ve výchozím stavu žádný otevřený port |
| **0.6** | Rozšíření, plánování, přesun relací mezi počítači | Rozšíření nemůže udělat víc, než říká jeho seznam |
| **1.0** | Všechno dohromady stabilní, s posouzením zvenčí | Externí bezpečnostní posouzení |

Počítač: macOS, Linux a Windows. Telefon: iOS a Android. Systém se počítá za podporovaný, až když na něm
testy spustilo CI nebo člověk.

## Později, s podmínkou

| Nápad | Čeká, než | Potom |
|---|---|---|
| [Rattle](https://github.com/anthropics/rattle), jazyk s důkazy, pro pravidla Strážce | Poběží na macOS, Linuxu a Windows na obou typech procesorů a bude udržovaný | Dokázat, že tajný ani cizí kontext nikdy nedostane povolení odesílat. Viz [rozhodnutí 0015](decisions/0015-rattle-later.md) |
| Podagenti: pomocník s vlastním rozhovorem, který jen čte a vrátí shrnutí | Někomu nestačí více relací najednou (`--worktree`, `--wait`), které fungují už dnes | Jádro musí v jedné úloze držet dva rozhovory a spojit jejich značky; pomocník o nic nežádá a nic nemění |
| Kanály (pošta, chat) ze ZeroClaw | 0.5 | Jen adaptéry |
