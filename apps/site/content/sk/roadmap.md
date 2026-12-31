<!-- source-sha256: 59d827262b12cf66 -->
# Plán

Bez termínov. Vydanie sa zverejní až vtedy, keď ono aj tie pred ním prešli svojimi podmienkami. Stavať sa
môže skôr: 30. decembra 2026 majiteľ požiadal, aby sa na ďalších vydaniach pracovalo hneď. Mapa funkcií
s podrobnosťami je v [design/host-and-clients.md](design/host-and-clients.md) (po anglicky).

Stav k 31. decembru 2026: z 0.2 a 0.3 sú hotové relácie, vlastné kópie projektu, terminály, hosťujúci agenti,
šablóny a zručnosti, MCP servery, hľadanie, export, vetvenie rozhovoru a `--wait` pre skripty; zo 0.4 a 0.5
aplikácia v prehliadači, okno pre macOS, webová stránka a párovanie zariadení. Z 0.2 a 0.3 ešte chýbajú podagenti
a kľúče pre MCP servery, ktoré ich potrebujú. Nič z toho ešte nie je vydané: podmienky nižšie zostávajú otvorené.

| Vydanie | Čo človek dostane | Podmienka |
|---|---|---|
| **0.1** (teraz) | Bezpečný agent v termináli | 0 únikov v 60 útokoch, CI na troch systémoch, cudzí človek ho vie spustiť podľa README |
| **0.2** | Zatvoríte terminál a práca pokračuje. Viac úloh naraz, každá vo vlastnej kópii projektu | Zabité relácie neopakujú žiadny príkaz a nestratia históriu; príkaz v izolácii sa k relácii nedostane |
| **0.3** | Terminály a hosťujúci agenti (Pi, Claude Code, Codex) v tom istom zozname. API pre skripty | Nepriateľský výstup terminálu nemôže nič schváliť ani sfalšovať; 50 relácií v rámci limitu pamäte |
| **0.4** | Okno: karty, rozdelenia, prezeranie zmien. Webová stránka so súbormi na stiahnutie | Nevidiaci testeri dokončia s NVDA, VoiceOver a Orca tie isté úlohy ako ostatní; podpísané inštalátory |
| **0.5** | Telefón, prehliadač, ďalšie počítače | Ukradnuté alebo odobraté zariadenie nemôže nič; predvolene žiadny otvorený port |
| **0.6** | Rozšírenia, plánovanie, presun relácií medzi počítačmi | Rozšírenie nemôže urobiť viac, ako hovorí jeho zoznam |
| **1.0** | Všetko spolu stabilné, s posúdením zvonka | Externé bezpečnostné posúdenie |

Počítač: macOS, Linux a Windows. Telefón: iOS a Android. Systém sa počíta za podporovaný, až keď na ňom
testy spustilo CI alebo človek.

## Neskôr, s podmienkou

| Nápad | Čaká, kým | Potom |
|---|---|---|
| [Rattle](https://github.com/anthropics/rattle), jazyk s dôkazmi, pre pravidlá Strážcu | Pobeží na macOS, Linuxe a Windows na oboch typoch procesorov a bude udržiavaný | Dokázať, že tajný ani cudzí kontext nikdy nedostane povolenie odosielať. Pozri [rozhodnutie 0015](decisions/0015-rattle-later.md) |
| Podagenti: pomocník s vlastným rozhovorom, ktorý iba číta a vráti zhrnutie | Niekomu nestačí viac relácií naraz (`--worktree`, `--wait`), ktoré fungujú už dnes | Jadro musí v jednej úlohe držať dva rozhovory a spojiť ich značky; pomocník o nič nežiada a nič nemení |
| Kanály (pošta, chat) zo ZeroClaw | 0.5 | Iba adaptéry |
