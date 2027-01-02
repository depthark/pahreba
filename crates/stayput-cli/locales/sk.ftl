# Stayput, slovensky. Krátke vety.

## Approval
approval-needed = Treba schválenie.
wants-read = Stayput chce čítať súbor mimo priečinka.
wants-search = Stayput chce hľadať mimo priečinka.
wants-edit = Stayput chce upraviť súbor.
wants-run = Stayput chce spustiť príkaz.
wants-fetch = Stayput chce otvoriť webovú adresu.
wants-send = Stayput chce odoslať údaje.
wants-unknown = Stayput chce použiť neznámy nástroj.
wants-guest = Stayput chce spustiť iného agenta.
wants-mcp = Stayput chce spustiť MCP server.
field-command = Príkaz
field-folder = Priečinok
field-file = Súbor
field-change = Zmena
field-removes = Odstráni
field-adds = Pridá
field-content = Obsah
field-address = Adresa
field-to = Komu
field-tool = Nástroj
field-agent = Agent
field-server = Server
field-program = Program
field-settings = Priečinok nastavení
field-key = Kľúč
field-means = Čo to znamená
field-data = Údaje na odoslanie
field-why = Dôvod otázky
field-outside = V úlohe sa čítal cudzí obsah
field-undo = Dá sa vrátiť
change-lines = pridané riadky: { $added }, odstránené: { $removed }
data-nothing = žiadne
data-command = všetko, čo príkaz vie prečítať v tomto priečinku
data-address = požiadavka na túto adresu
data-bytes = { $bytes ->
    [one] { $bytes } bajt
    [few] { $bytes } bajty
    [many] { $bytes } bajtu
   *[other] { $bytes } bajtov
}
data-unknown = nie je známe
data-guest = to, čo prečíta, môže odísť na tieto servery
data-mcp = žiadne, kým neschválite volanie
data-mcp-net = to, čo schválite vo volaniach, môže odísť ďalej na tieto servery
mcp-held = beží v izolácii, v prázdnom priečinku, nie vo vašom projekte
mcp-asked = na každé volanie sa vás Stayput spýta zvlášť
mcp-outside = jeho slová sú cudzí obsah, preto príkazy nemajú sieť
mcp-gets-key = { $variable }; server ho prečíta a môže ho použiť, ako chce
guest-decides = iný agent sa v tomto priečinku rozhoduje sám
guest-access = môže čítať a meniť tento priečinok a svoje nastavenia
guest-promise = sľub Stayputu preň neplatí
host-port = { $host }, port 443
value-yes = áno
value-no = nie
value-undo = áno, príkazom stayput undo
spaces = [{ $n ->
    [one] { $n } medzera
    [few] { $n } medzery
    [many] { $n } medzery
   *[other] { $n } medzier
}]
hidden = { $n ->
    [one] [... { $n } znak sa neukazuje ...]
    [few] [... { $n } znaky sa neukazujú ...]
    [many] [... { $n } znaku sa neukazuje ...]
   *[other] [... { $n } znakov sa neukazuje ...]
}
cut-warning = Vypísaná je len časť. Celý text vypíše slovo viac. Dovtedy sa to nedá schváliť.
line-of = { $label }, riadok { $n } z { $total }: { $value }
word-yes = áno
word-yes-also = ano
word-run = spustiť
word-start = spustiť
word-send = odoslať
word-open = otvoriť
word-allow = povoliť
word-no = nie
word-more = viac
prompt = Napíšte { $word }, { $no } alebo { $more }. Potom stlačte Enter.
prompt-cut = Napíšte { $no } alebo { $more }. Potom stlačte Enter.
not-confirmed = Nepotvrdené.
read-first = Nepotvrdené. Najprv napíšte slovo { $more }.
approved = Schválené.
refused = Zamietnuté.
no-answer = Bez odpovede. Zamietnuté.
nobody-can-answer = Nie je tu nikto, kto by odpovedal, preto sa nič neurobilo.
continue-with = Rozhodnite v termináli príkazom: stayput approve { $id }
not-saved = Táto úloha sa neuložila, preto sa v nej nedá pokračovať. Spustite ju znova v termináli.

## Reasons
reason-outside-workspace = súbor je mimo priečinka
reason-starts-by-itself = iné programy spúšťajú tento súbor bez opýtania
reason-not-reversible = nedá sa to vrátiť
reason-network-access = potrebuje sieť
reason-address-not-from-user = túto adresu ste nenapísali vy
reason-sends-data = posiela údaje preč z tohto počítača
reason-starts-guest = spúšťa sa iný agent
reason-starts-mcp = spúšťa sa MCP server

deny-secret-file = súbor môže obsahovať tajomstvá
deny-control-file = riadiace súbory gitu a údaje Stayputu sa nedajú meniť
deny-write-outside = súbory mimo priečinka sa nedajú meniť
deny-hard-link = súbor má viac ako jeden pevný odkaz
deny-network-after-foreign = po prečítaní cudzieho obsahu nesmie príkaz použiť sieť
deny-bad-host = meno servera nie je platné
deny-bad-address = webová adresa nie je platná
deny-bad-target = cesta nie je jednoznačná
deny-secret-in-context = kým je v rozhovore tajomstvo, nič sa nesmie odoslať
deny-unknown-tool = taký nástroj neexistuje
deny-grade-too-low = tento model neukázal, že zvládne kroky, ktoré sa nedajú vrátiť. Spustite stayput models --exam
deny-refused-by-user = neschválili ste to

## Steps and progress
model = Model: { $model }
folder = Priečinok: { $folder }
answer = odpoveď: { $text }
do-read = Čítanie súboru { $path }
do-search = Hľadanie v { $path }
do-edit = Úprava súboru { $path }, pridané riadky: { $added }, odstránené: { $removed }
do-run = Spustenie príkazu: { $command }
do-guest = Spustenie agenta { $agent }
do-mcp = Spustenie MCP servera { $name }
do-fetch = Otvorenie adresy { $url }
do-send = Odoslanie na adresu { $to }, počet bajtov: { $bytes }
do-unknown = Použitie neznámeho nástroja { $tool }
step-ok = Hotový krok: { $step }
step-failed = Nepodarilo sa: { $step }
guest-step = Krok agenta { $agent }: { $step }
guest-step-failed = Neúspešný krok agenta { $agent }: { $step }
step-not-isolated = Nepodarilo sa: { $step }. Dôvod: { $reason }. Spustite: stayput doctor
step-denied = Zakázané: { $step }. Dôvod: { $reason }.
note = Poznámka: { $text }
error = Chyba: { $text }
still-working = Stále pracujem.
done = Hotovo.
done-refused = Koniec. Jeden krok ste neschválili.
stopped = Zastavené.
cloud-notice = Model je v cloude. To, čo Stayput v tejto úlohe prečíta, aj obsah súborov, sa posiela poskytovateľovi { $provider }.

## Commands
ask-task = Napíšte úlohu a stlačte Enter. Prázdny riadok program ukončí. Úlohy na seba nenadväzujú.
needs-terminal = Na toto treba terminál. Úlohu cez rúru zadáte príkazom stayput so spojovníkom: stayput -
empty-task = Úloha je prázdna.
usage-task-and-command = Zadajte úlohu alebo príkaz, nie oboje.
usage-port-cloud = Voľba --port platí len pre model v tomto počítači.
usage-key = Kľúč sa nikdy nepíše do príkazového riadka. Použite: stayput models --key anthropic
bad-provider = Podporovaný je len poskytovateľ anthropic.
no-model = V tomto počítači nebeží žiadny model. Spustite llama-server a skúste to znova.
no-home = Domovský priečinok nie je známy. Nastavte HOME.
approve-needs-terminal = Na schválenie treba terminál. Spustite v termináli: stayput approve { $id }
nothing-waiting = Žiadna úloha nečaká na schválenie.
task-incomplete = V denníku tejto úlohy chýba priečinok a model.
no-tasks = Nie sú žiadne úlohy.
task-line = { $text }: { $state }. Začiatok { $started } UTC. Úloha { $id }
state-running = beží
state-waiting = čaká na schválenie
state-interrupted = prerušená
state-done = hotová
state-failed = skončila chybou
state-denied = jeden krok bol zamietnutý
state-stopped = zastavená
tasks-stopped = Zastavené úlohy: { $n }
undo-restored = Obnovené: { $path }
undo-removed = Odstránené: { $path }
undo-not-restored = Neobnovené, predtým sa neuložilo: { $path }
undo-nothing-changed = Žiadny súbor nebolo treba meniť.
undo-and-kept = { $done }. Kópia je uložená v priečinku { $folder }
undo-force = Ak chcete tieto súbory uložiť a aj tak obnoviť, spustite: stayput undo --force
journal-ok = Denník je v poriadku. Kontrolný odtlačok: { $head }
local-model = Model v tomto počítači: { $model } ({ $provider })
context-size = Veľkosť kontextu v tokenoch: { $n }
grade-none = Skúška: model ju ešte neabsolvoval. Pracuje so známkou B.
grade = Známka zo skúšky { $grade }. Úspešné testy: { $passed } z { $total }.
exam-progress = Skúška: hotový test { $n } z 24.
key-saved = Kľúč pre anthropic je uložený.
key-none = Kľúč pre anthropic nie je uložený.
key-prompt = Napíšte alebo vložte kľúč pre anthropic. Neukazuje sa. Potom stlačte Enter.
key-stored = Kľúč je uložený.
key-removed = Kľúč je odstránený.
key-empty = Nenapísali ste kľúč. Nič sa neuložilo.
doctor-sandbox-ok = Izolácia: funguje. Príkazy bežia oddelene.
doctor-sandbox-bad = Izolácia: nefunguje, preto sa každý príkaz odmietne. Dôvod: { $reason }. Pozrite SECURITY.md, časť Systems.
doctor-model = Model: { $text }
doctor-keys = Kľúče: { $text }
doctor-key-cloud = Treba ich len pre model v cloude.
doctor-journal = { $text }
journal-none = Denník: zatiaľ žiadny

## Errors
store-io = priečinok s údajmi Stayputu sa nedá použiť
store-full = disk je plný. Uvoľnite miesto a skúste to znova
store-damaged = denník je poškodený pri zázname { $seq }
store-truncated = chýba koniec denníka
store-no-task = taká úloha neexistuje
store-nothing-to-undo = nie je čo vrátiť
store-changed = tieto súbory sa medzitým zmenili, nič sa nevrátilo: { $files }
vault-no-key = pre { $provider } nie je uložený kľúč
vault-unavailable = systémové úložisko kľúčov sa nedá použiť: { $detail }
model-unreachable = model nie je dostupný
model-loading = model sa ešte načítava. Skúste to o chvíľu.
model-unauthorized = kľúč chýba alebo nebol prijatý. Uložte ho príkazom: stayput models --key anthropic
model-too-long = rozhovor je pre tento model pridlhý
model-busy = priveľa požiadaviek. Skúste to neskôr.
model-busy-wait = { $seconds ->
    [one] priveľa požiadaviek. Skúste to o { $seconds } sekundu.
    [few] priveľa požiadaviek. Skúste to o { $seconds } sekundy.
    [many] priveľa požiadaviek. Skúste to o { $seconds } sekundy.
   *[other] priveľa požiadaviek. Skúste to o { $seconds } sekúnd.
}
model-interrupted = odpoveď sa prerušila
model-stuck = model prestal odpovedať alebo sa opakoval
model-protocol = odpoveď modelového servera sa nedala prečítať
refusal-system = na tomto systéme sa príkazy zatiaľ nedajú izolovať
refusal-helper = chýba program { $name }. Treba ho na izoláciu príkazov.
refusal-not-allowed = systém nedovoľuje izoláciu
refusal-setup = izoláciu sa nepodarilo pripraviť
run-doctor = Spustite: stayput doctor
store-running = na tejto úlohe pracuje iné spustenie Stayputu
vault-bad-key = tento text nie je kľúč, nič sa neuložilo

## Limits, notes and failures
limit-steps = počet krokov
limit-time = čas
limit-output = dĺžka odpovedí
notice-limit = Využitých je 80 percent limitu: { $limit }.
notice-interrupted-edit = Stayput sa predtým zastavil počas úpravy. Teraz sa nič nezapísalo. Súbor: { $file }
notice-unknown-result = Stayput sa predtým zastavil počas behu príkazu. Príkaz sa znova nespustil. Skontrolujte súbory. Zmeny vrátite príkazom: stayput undo --force
notice-reverted = Stayput vrátil zmeny v súboroch, ktoré iné programy spúšťajú samy: { $files }.
notice-kept = Zmenené verzie sú uložené v { $folder }.
notice-cannot-undo = { $n ->
    [one] { $n } zmena sa nedá vrátiť: { $files }
    [few] { $n } zmeny sa nedajú vrátiť, napríklad: { $files }
   *[other] { $n } zmien sa nedá vrátiť, napríklad: { $files }
}
notice-runs-later = { $n ->
    [one] { $n } zmenený súbor spúšťa kód, keď projekt zostavíte, nainštalujete alebo otvoríte. Najprv si ho prečítajte: { $files }
    [few] { $n } zmenené súbory spúšťajú kód, keď projekt zostavíte, nainštalujete alebo otvoríte. Najprv si ich prečítajte, napríklad: { $files }
   *[other] { $n } zmenených súborov spúšťa kód, keď projekt zostavíte, nainštalujete alebo otvoríte. Najprv si ich prečítajte, napríklad: { $files }
}
failure-folder-busy = v tomto priečinku pracuje iná úloha; počkajte, kým skončí, alebo ju zastavte príkazom: stayput stop
busy-waiting = v tomto priečinku pracuje relácia { $name } a čaká na vás. Odpovedať: stayput attach { $handle }. Zastaviť iba ju: stayput end { $handle }
busy-working = v tomto priečinku pracuje relácia { $name }. Sledovať: stayput attach { $handle }. Zastaviť iba ju: stayput end { $handle }
failure-limit = úloha dosiahla limit: { $limit }
failure-repeating = model stále žiada to isté
failure-answer-too-long = odpoveď je dlhšia ako limit
failure-model-refused = model úlohu odmietol
failure-no-answer = model skončil bez odpovede
failure-cannot-summarize = rozhovor je príliš dlhý a model ho nedokázal zhrnúť
failure-already-finished = táto úloha je už dokončená
failure-other-folder = táto úloha patrí do priečinka { $folder }. Pokračujte v ňom.
failure-nothing-to-continue = v tejto úlohe nie je v čom pokračovať
model-status = modelový server odpovedal stavom { $status }
model-none-loaded = modelový server nemá načítaný žiadny model
package = balík
key-store-locked = je zamknuté alebo bol prístup odmietnutý. Odomknite ho a skúste to znova.
key-store-damaged = uložený kľúč je poškodený. Odstráňte ho a uložte znova.
key-store-no-service = nebeží služba na tajomstvá. Spustite GNOME Keyring alebo KWallet.
key-store-wrong-host = kľúč sa na tento server nesmie poslať
key-store-failed = neodpovedalo podľa očakávania
failure-internal = Stayput nemohol prácu dokončiť. Dôvod ukáže spustenie s voľbou --verbose.
folder-unusable = tento priečinok sa nedá použiť
stdin-unreadable = úlohu sa nepodarilo prečítať zo štandardného vstupu
finished = Koniec.
errors-redirected = Nepresmerujte chybový výstup.
approve-shorter = Číslo môžete vynechať: stayput approve
do-search-here = Hľadanie v tomto priečinku
do-edit-file = Úprava súboru { $path }
empty-line = prázdny riadok
no-answer-given = Model nedal žiadnu odpoveď.
journal-whole = Denník je v poriadku.
journal-empty = Denník je prázdny.
notice-cannot-undo-all = { $n ->
    [one] { $n } zmena sa nedá vrátiť: { $files }
    [few] { $n } zmeny sa nedajú vrátiť: { $files }
   *[other] { $n } zmien sa nedá vrátiť: { $files }
}
key-needs-terminal = Na uloženie kľúča treba terminál. Nič sa neuložilo.

## Help and the command line
help-about = Stayput pracuje v aktuálnom priečinku. Kým z neho niečo odíde, opýta sa.
help-use = Použitie:
help-use-task = stayput "zhrň notes.md": urobí jednu úlohu
help-use-prompt = stayput: pýta si úlohy po jednej
help-use-stdin = stayput -: prečíta úlohu zo štandardného vstupu
help-commands = Príkazy:
help-approve = stayput approve [číslo]: rozhodnutie o úlohe, ktorá čaká na schválenie
help-undo = stayput undo: vráti najnovšiu zmenu
help-force = --force: aj súbory, ktoré sa medzitým zmenili; najprv sa uložia
help-tasks = stayput tasks: zoznam úloh
help-prompts = stayput prompts: šablóny a zručnosti; spustíte ich cez stayput "/NAZOV text"
help-stop = stayput stop: zastaví všetky bežiace úlohy
help-models = stayput models: zoznam modelov a uložených kľúčov
help-exam = --exam: vyskúša model a dá mu známku
help-key = --key anthropic: uloží kľúč; vypýta si ho a neukáže
help-forget = --forget anthropic: odstráni uložený kľúč
help-doctor = stayput doctor: skontroluje model, izoláciu, kľúče a denník
help-journal = stayput journal verify: skontroluje záznam o tom, čo sa dialo
help-head = --head hodnota: skôr vypísaná hodnota; nájde odrezaný koniec
help-help = stayput help príkaz: pomoc k jednému príkazu
help-options = Voľby:
help-model = --model meno: local, anthropic alebo anthropic:id
help-port = --port číslo: port modelového servera v tomto počítači
help-json = --json: jeden objekt JSON na riadok
help-quiet = -q, --quiet: len schvaľovanie, chyby a výsledok
help-verbose = -v, --verbose: aj hotové kroky, priečinok a podrobnosti chýb
help-plain = --plain: bez zvukového znamenia
help-lang = --lang sk, cs alebo en: jazyk
help-help-option = -h, --help: táto pomoc
help-version = -V, --version: verzia
usage-unknown = Neznámy argument: { $arg }
usage-quotes = Úloha z viacerých slov patrí do úvodzoviek: stayput "{ $task }"
usage-conflict = Toto sa nedá použiť naraz: { $arg } a { $other }
usage-missing-value = Chýba hodnota za { $arg }
usage-bad-value = { $arg } neprijíma hodnotu: { $value }
usage-model = --model prijíma local, anthropic alebo anthropic:id
usage-bad-lang = --lang prijíma sk, cs alebo en
usage-other = Príkazový riadok nie je úplný alebo platný.
usage-more = Pomoc zobrazí príkaz: stayput --help
usage-mistyped = { $word } nie je príkaz. Mysleli ste: stayput { $command }
usage-as-task = Ak chcete slovo poslať modelu ako úlohu, spustite: stayput -- { $word }
notice-not-reverted = { $n ->
    [one] { $n } zmena nebola vrátená. Skontrolujte ju, kým projekt otvoríte alebo zostavíte: { $files }
    [few] { $n } zmeny neboli vrátené. Skontrolujte ich, kým projekt otvoríte alebo zostavíte, napríklad: { $files }
   *[other] { $n } zmien nebolo vrátených. Skontrolujte ich, kým projekt otvoríte alebo zostavíte, napríklad: { $files }
}
notice-ignored-not-saved = Súbory, ktoré git ignoruje, sa neukladajú, takže ich zmeny sa nedajú vrátiť.
undo-left-alone = Ponechané tak, lebo po prerušení sa na súbory gitu nesiaha: { $path }
undo-kept = Odložené nabok: { $path }. Nájdete ho v priečinku { $folder }
field-real = Skutočný súbor

## Sessions
session-started = Pracuje na pozadí: { $name }
session-how-to = Sledovať: stayput attach. Všetky relácie: stayput sessions.
session-not-started = prácu na pozadí sa nepodarilo spustiť
session-failed = relácia neodpovedala podľa očakávania: { $text }
session-goes-on = { $name } pokračuje na pozadí. Návrat: stayput attach
session-over = Relácia sa skončila.
session-earlier = Zobrazené od vašej poslednej správy. Celá história: stayput attach --all
session-waits = Práca čaká na vaše rozhodnutie. Spustite v termináli: stayput approve
answered-elsewhere = Na túto otázku už niekto odpovedal inde.
session-line = { $name }: { $state }
session-folder = Priečinok { $folder }
session-idle = čaká na správu
session-working = pracuje
session-blocked = potrebuje vaše rozhodnutie
session-done = hotová
session-error = skončila chybou
session-halted = zastavená
session-lost = prerušená
session-unknown = relácia s názvom { $name } neexistuje. Všetky relácie: stayput sessions
session-ended = Relácia { $name } sa už skončila.
session-stopped = Zastavené: { $name }
session-removed = Odstránené aj s históriou: { $name }
session-kept = Priečinok { $folder } a vetva { $branch } zostávajú.
no-sessions = Nie sú žiadne relácie. Novú spustíte takto: stayput start "čo treba urobiť"
no-live-session = Nebeží žiadna relácia. Všetky relácie: stayput sessions
others-wait = { $n ->
    [one] Na vaše rozhodnutie čaká ešte jedna relácia: stayput attach { $handle }
    [few] Na vaše rozhodnutie čakajú ešte { $n } relácie. Ďalšia: stayput attach { $handle }
    [many] Na vaše rozhodnutie čaká ešte { $n } relácie. Ďalšia: stayput attach { $handle }
   *[other] Na vaše rozhodnutie čaká ešte { $n } relácií. Ďalšia: stayput attach { $handle }
}
message-sent = Odoslané do: { $name }
message-woke = Relácia { $name } znova pokračuje s vašou správou.
kind-guest = agent { $agent }
kind-terminal = terminál
worktree-failed = kópiu projektu na vlastnej vetve sa nepodarilo vytvoriť: { $text }
worktree-needs-git = --worktree potrebuje repozitár Git.
you-said = Vy: { $text }
ask-next = Ďalšia správa? Prázdnym riadkom odídete, relácia beží ďalej.
guest-asks = Iný agent žiada o povolenie. Stayput nevie overiť, čo tvrdí.
field-guest-step = Krok
field-guest-detail = Podrobnosti
reason-guest = agent sa pýta sám
help-start = stayput start "úloha": urobí úlohu na pozadí
help-name = --name slovo: názov relácie
help-worktree = --worktree: na vlastnej vetve Gitu, v priečinku vedľa projektu
help-sessions = stayput sessions: zoznam relácií
help-attach = stayput attach [názov]: zobrazí reláciu; bez názvu tú, ktorá čaká
help-all = --all: celá história
help-say = stayput say názov "správa": pošle správu relácii
help-later = --later: až keď sa skončí súčasná práca
help-end = stayput end názov: zastaví reláciu
help-remove = --remove: odstráni aj jej históriu
older-sessions = { $n ->
    [one] { $n } staršia skončená relácia nie je zobrazená.
    [few] { $n } staršie skončené relácie nie sú zobrazené.
   *[other] { $n } starších skončených relácií nie je zobrazených.
} Všetky: stayput sessions --all
help-older = --all: aj staršie, ktoré sa už skončili
terminal-needs-terminal = terminálová relácia sa dá zobraziť len v termináli na macOS alebo Linuxe
terminal-how-to-leave = Odchod: Ctrl-B a potom D. Terminál pokračuje na pozadí.
help-terminal = stayput terminal: shell, ktorý pokračuje aj po zavretí okna

## App and devices
app-opened = Aplikácia je otvorená v prehliadači. Adresa, platí raz: { $link }
app-open-yourself = Otvorte túto adresu v prehliadači. Platí raz a desať minút: { $link }
app-closed = Aplikácia je zatvorená. Relácie pokračujú.
app-failed = aplikáciu sa nepodarilo spustiť alebo neodpovedala
app-missing = tento program bol zostavený bez aplikácie. V priečinku Stayputu spustite: bun install, bun run build a potom Stayput nainštalujte znova
pair-link = Otvorte túto adresu na zariadení. Platí raz a desať minút: { $link }
pair-code = Kód pre zariadenie. Platí raz a desať minút: { $code }
pair-proxy = Stayput je dostupný len z tohto počítača, na porte { $port }. Pre telefón nechajte na tento port viesť vlastnú súkromnú sieť so šifrovaním, napríklad Tailscale Serve. Potom spustite: stayput pair telefon --host nazov.tohto.pocitaca
pair-may-approve = Toto zariadenie smie odpovedať na otázky Strážcu a používať terminály.
pair-may-not-approve = Toto zariadenie nesmie odpovedať na otázky Strážcu.
pair-bad-host = toto nie je názov počítača: { $host }
no-devices = Nie je pripojené žiadne zariadenie.
device-line = { $name }: { $right }
device-unknown = zariadenie s názvom { $name } neexistuje. Všetky: stayput devices
device-removed = Odstránené a hneď odpojené: { $name }
right-read = smie sa len pozerať
right-work = smie spúšťať relácie a písať im
right-approve = smie všetko, aj odpovedať Strážcovi
help-app = stayput app: otvorí aplikáciu v prehliadači
help-no-browser = --no-browser: len vypíše adresu
help-close = --close: ukončí aplikáciu; relácie pokračujú
help-pair = stayput pair názov: pripojí telefón alebo iný počítač
help-may = --may read, work alebo approve: čo smie; bez voľby work
help-host = --host názov: pod ním vedie váš HTTPS proxy na tento počítač
help-devices = stayput devices: zoznam pripojených zariadení
help-device-remove = --remove názov: odpojí zariadenie
guest-not-started = Agent sa nespustil: { $why }
guest-missing = { $name } nie je nainštalovaný alebo nie je v PATH
guest-unknown = Stayput nepozná agenta { $name }. Pozná: { $known }
guest-unprotected = Tento agent beží bez izolácie. Môže všetko, čo vy, a Stayput ho nedokáže zastaviť.
help-guest = stayput guest meno ["úloha"]: claude, codex, pi, opencode, gemini, izolovane
help-guest-host = --host názov: adresa, na ktorú sa tento agent smie pripojiť; zapamätá sa
help-no-sandbox = --no-sandbox: agent smie všetko, čo vy
guest-refused = Odmietli ste. Agent sa nespustil.
prompt-unknown = Šablóna ani zručnosť s názvom { $name } neexistuje. Správa sa odoslala tak, ako ste ju napísali. Všetky ukáže: stayput prompts
prompt-unreadable = Táto šablóna alebo zručnosť sa nedá použiť: { $file }. Musí to byť textový súbor do 64 KB. Správa sa odoslala tak, ako ste ju napísali.
no-prompts = Zatiaľ nemáte žiadne šablóny. Napíšte ju do súboru { $folder }/prompts/NAZOV.md a spustite ju cez /NAZOV
prompt-own = vaša šablóna
prompt-skill = vaša zručnosť
prompt-project = zručnosť tohto projektu

## History and scripts
help-wait = --wait: počká na koniec práce a vypíše odpoveď
help-search = stayput search "text": nájde riadky v histórii všetkých relácií
help-search-name = --name slovo: iba v tejto relácii
help-export = stayput export meno: rozhovor ako Markdown
help-branch = stayput branch meno: skopíruje rozhovor do novej relácie
help-back = --back číslo: bez vašich posledných správ a toho, čo po nich bolo
search-hit = { $name }, { $who }: { $text }
search-none = Nič sa nenašlo.
search-more = { $n ->
    [one] Našiel sa ešte { $n } riadok. Hľadajte presnejšie slová.
    [few] Našli sa ešte { $n } riadky. Hľadajte presnejšie slová.
   *[other] Našlo sa ešte { $n } riadkov. Hľadajte presnejšie slová.
}
who-you = vy
who-stayput = Stayput
who-guest = hosť { $agent }
export-title = Rozhovor
export-you = Vy
export-answer = Odpoveď
export-guest = Odpoveď agenta { $agent } (iný program)
export-steps = Kroky
export-guest-steps = Kroky agenta { $agent } (iný program)
export-question = Otázka od Stayputu
export-guest-question = Otázka od agenta { $agent } (iný program)
export-note = Poznámka od Stayputu
export-answered-yes = Odpovedané: áno.
export-answered-no = Odpovedané: nie.
export-unanswered = Bez odpovede.
export-no-screen = Terminál si históriu obrazovky neukladá.
branch-made = Nová relácia: { $name }. Je to kópia relácie { $from }.
branch-files = Súbory sa nevracajú späť: ostávajú také, ako sú teraz.
branch-go-on = Pokračovať: stayput say { $handle } "správa"
branch-only-stayput = Skopírovať sa dá iba relácia vlastného agenta Stayputu. Iný agent si rozhovor necháva pre seba.
branch-no-terminal = Terminál nemá rozhovor, ktorý by sa dal skopírovať.
branch-nothing = V relácii { $name } zatiaľ nie je čo kopírovať.
branch-too-far = { $n ->
    [one] Vaša správa je tu iba { $n }. Za --back dajte menšie číslo.
    [few] Vaše správy sú tu iba { $n }. Za --back dajte menšie číslo.
   *[other] Vašich správ je tu iba { $n }. Za --back dajte menšie číslo.
}
branch-unclear = Z histórie nie je jasné, kde sa tá správa začína, preto sa nič neskopírovalo.
wait-session = Relácia: { $name }
wait-decision = Práca čaká na vaše rozhodnutie. Odpovedať: stayput attach { $handle }
wait-over = Relácia sa skončila skôr, než bola práca hotová.
wait-no-terminal = --wait nefunguje s reláciou terminálu.
branch-copy-of = Toto je kópia relácie { $from }.

## MCP servers
mcp-grade = MCP servery potrebujú model so stupňom A, lebo volanie sa nedá vrátiť späť. Model vyskúšate takto: stayput models --exam
mcp-added = Pridané: { $name }. Použite takto: stayput --mcp { $name } "úloha"
mcp-save-key = Jeho kľúč uložíte takto: stayput mcp key { $name }
mcp-removed = Odstránené: { $name }
mcp-none = Nemáte žiadne MCP servery. Pridáte ho: stayput mcp add meno -- program
mcp-unknown = MCP server { $name } neexistuje. Všetky ukáže: stayput mcp list
mcp-exists = { $name } už existuje. Zmeníte ho tak: stayput mcp remove { $name }
mcp-bad-name = V mene použite písmená, číslice, - a _, najviac 32: { $name }
mcp-needs-program = Za -- napíšte program servera.
mcp-bad-entry = Tento server sa nedá pridať: { $why }
mcp-damaged = Zoznam MCP serverov je poškodený: { $file }. Opravte alebo zmažte tento súbor.
mcp-hosts = Sieť: { $list }
mcp-folders = Priečinky: { $list }
mcp-keys = Kľúče: { $list }
mcp-key-prompt = Napíšte alebo vložte kľúč pre { $variable }. Nezobrazí sa. Potom stlačte Enter.
mcp-needs-no-key = { $name } ste pridali bez --key, preto žiadny kľúč nedostane.
mcp-no-key = chýba kľúč { $variable }. Uložíte ho takto: stayput mcp key { $name }
mcp-key-left = Tieto kľúče sú stále v úložisku kľúčov systému: { $list }
mcp-not-started = MCP server { $name } sa nespustil, úloha sa nezačala: { $why }
mcp-refused = odmietli ste
mcp-nobody = treba vaše áno, spustite to v termináli
mcp-in-project = jeho program leží v tomto projekte, kde sa dá zmeniť
mcp-sees-project = jeho priečinok nastavení by mu otvoril tento projekt
mcp-slow = neodpovedal včas
mcp-ended = hneď skončil. Server môže potrebovať --host alebo --settings
mcp-stopped = zastavili ste ho
mcp-version = používa verziu protokolu, ktorú Stayput nepozná
mcp-protocol = nerozumie protokolu
mcp-error = odpovedal chybou: { $why }
mcp-left-out = Nástroje servera { $name }, ktoré sa nepoužijú: { $tools }
mcp-why-name = meno sa nedá použiť
mcp-why-clash = meno je obsadené
mcp-why-many = priveľa nástrojov
mcp-why-big = priveľký
mcp-more = a ďalších { $n }
failure-internal-short = v Staypute niečo zlyhalo
usage-mcp-place = --mcp patrí k úlohe alebo k stayput start.
help-mcp = stayput mcp: MCP servery, ktoré môže úloha použiť
help-mcp-add = stayput mcp add meno -- program: pridá server
help-mcp-host = --host názov: adresa, na ktorú sa server smie pripojiť
help-mcp-settings = --settings priečinok: priečinok vo vašom domove, čítanie a zápis
help-mcp-key = --key PREMENNÁ: premenná, v ktorej server dostane kľúč
help-mcp-save-key = stayput mcp key meno: zadáte kľúče servera; nezobrazia sa
help-mcp-list = stayput mcp list: servery, ktoré ste pridali
help-mcp-remove = stayput mcp remove meno: zabudne server
help-start-mcp = --mcp meno: použije tento MCP server
help-mcp-option = --mcp meno: MCP server pre úlohu, môže byť aj viackrát
