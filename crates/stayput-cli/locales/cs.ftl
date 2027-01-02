# Stayput, česky. Krátké věty.

## Approval
approval-needed = Je potřeba schválení.
wants-read = Stayput chce číst soubor mimo složku.
wants-search = Stayput chce hledat mimo složku.
wants-edit = Stayput chce upravit soubor.
wants-run = Stayput chce spustit příkaz.
wants-fetch = Stayput chce otevřít webovou adresu.
wants-send = Stayput chce odeslat data.
wants-unknown = Stayput chce použít neznámý nástroj.
wants-guest = Stayput chce spustit jiného agenta.
wants-mcp = Stayput chce spustit MCP server.
field-command = Příkaz
field-folder = Složka
field-file = Soubor
field-change = Změna
field-removes = Odstraní
field-adds = Přidá
field-content = Obsah
field-address = Adresa
field-to = Komu
field-tool = Nástroj
field-agent = Agent
field-server = Server
field-program = Program
field-settings = Složka nastavení
field-key = Klíč
field-means = Co to znamená
field-data = Údaje k odeslání
field-why = Důvod dotazu
field-outside = V úloze se četl cizí obsah
field-undo = Lze vrátit
change-lines = přidané řádky: { $added }, odstraněné: { $removed }
data-nothing = žádné
data-command = vše, co příkaz umí přečíst v této složce
data-address = požadavek na tuto adresu
data-bytes = { $bytes ->
    [one] { $bytes } bajt
    [few] { $bytes } bajty
    [many] { $bytes } bajtu
   *[other] { $bytes } bajtů
}
data-unknown = není známo
data-guest = to, co přečte, může odejít na tyto servery
data-mcp = žádné, dokud neschválíte volání
data-mcp-net = to, co schválíte ve voláních, může odejít dál na tyto servery
mcp-held = běží v izolaci, v prázdné složce, ne ve vašem projektu
mcp-asked = na každé volání se vás Stayput zeptá zvlášť
mcp-outside = jeho slova jsou cizí obsah, proto příkazy nemají síť
mcp-gets-key = { $variable }; server ho přečte a může ho použít, jak chce
guest-decides = jiný agent se v této složce rozhoduje sám
guest-access = může číst a měnit tuto složku a svá nastavení
guest-promise = slib Stayputu pro něj neplatí
host-port = { $host }, port 443
value-yes = ano
value-no = ne
value-undo = ano, příkazem stayput undo
spaces = [{ $n ->
    [one] { $n } mezera
    [few] { $n } mezery
    [many] { $n } mezery
   *[other] { $n } mezer
}]
hidden = { $n ->
    [one] [... { $n } znak není zobrazen ...]
    [few] [... { $n } znaky nejsou zobrazeny ...]
    [many] [... { $n } znaku není zobrazeno ...]
   *[other] [... { $n } znaků není zobrazeno ...]
}
cut-warning = Zobrazena je jen část. Celý text vypíše slovo více. Do té doby ho nelze schválit.
line-of = { $label }, řádek { $n } z { $total }: { $value }
word-yes = ano
word-yes-also = ano
word-run = spustit
word-start = spustit
word-send = odeslat
word-open = otevřít
word-allow = povolit
word-no = ne
word-more = více
prompt = Napište { $word }, { $no } nebo { $more }. Potom stiskněte Enter.
prompt-cut = Napište { $no } nebo { $more }. Potom stiskněte Enter.
not-confirmed = Nepotvrzeno.
read-first = Nepotvrzeno. Nejdřív napište slovo { $more }.
approved = Schváleno.
refused = Zamítnuto.
no-answer = Bez odpovědi. Zamítnuto.
nobody-can-answer = Tady nemá kdo odpovědět, proto se nic neudělalo.
continue-with = Rozhodněte v terminálu příkazem: stayput approve { $id }
not-saved = Tato úloha se neuložila, proto v ní nelze pokračovat. Spusťte ji znovu v terminálu.

## Reasons
reason-outside-workspace = soubor je mimo složku
reason-starts-by-itself = jiné programy spouštějí tento soubor bez zeptání
reason-not-reversible = nelze to vrátit
reason-network-access = potřebuje síť
reason-address-not-from-user = tuto adresu jste nenapsali vy
reason-sends-data = posílá data pryč z tohoto počítače
reason-starts-guest = spouští se jiný agent
reason-starts-mcp = spouští se MCP server

deny-secret-file = soubor může obsahovat tajemství
deny-control-file = řídicí soubory gitu a data Stayputu nelze měnit
deny-write-outside = soubory mimo složku nelze měnit
deny-hard-link = soubor má více než jeden pevný odkaz
deny-network-after-foreign = po přečtení cizího obsahu nesmí příkaz použít síť
deny-bad-host = jméno serveru není platné
deny-bad-address = webová adresa není platná
deny-bad-target = cesta není jednoznačná
deny-secret-in-context = dokud je v rozhovoru tajemství, nic se nesmí odeslat
deny-unknown-tool = takový nástroj neexistuje
deny-grade-too-low = tento model neukázal, že zvládne kroky, které nelze vrátit. Spusťte stayput models --exam
deny-refused-by-user = neschválili jste to

## Steps and progress
model = Model: { $model }
folder = Složka: { $folder }
answer = odpověď: { $text }
do-read = Čtení souboru { $path }
do-search = Hledání v { $path }
do-edit = Úprava souboru { $path }, přidané řádky: { $added }, odstraněné: { $removed }
do-run = Spuštění příkazu: { $command }
do-guest = Spuštění agenta { $agent }
do-mcp = Spuštění MCP serveru { $name }
do-fetch = Otevření adresy { $url }
do-send = Odeslání na adresu { $to }, počet bajtů: { $bytes }
do-unknown = Použití neznámého nástroje { $tool }
step-ok = Hotový krok: { $step }
step-failed = Nepodařilo se: { $step }
guest-step = Krok agenta { $agent }: { $step }
guest-step-failed = Neúspěšný krok agenta { $agent }: { $step }
step-not-isolated = Nepodařilo se: { $step }. Důvod: { $reason }. Spusťte: stayput doctor
step-denied = Zakázáno: { $step }. Důvod: { $reason }.
note = Poznámka: { $text }
error = Chyba: { $text }
still-working = Stále pracuji.
done = Hotovo.
done-refused = Konec. Jeden krok jste neschválili.
stopped = Zastaveno.
cloud-notice = Model je v cloudu. To, co Stayput v této úloze přečte, i obsah souborů, se posílá poskytovateli { $provider }.

## Commands
ask-task = Napište úlohu a stiskněte Enter. Prázdný řádek program ukončí. Úlohy na sebe nenavazují.
needs-terminal = K tomu je potřeba terminál. Úlohu přes rouru zadáte příkazem stayput se spojovníkem: stayput -
empty-task = Úloha je prázdná.
usage-task-and-command = Zadejte úlohu nebo příkaz, ne obojí.
usage-port-cloud = Volba --port platí jen pro model v tomto počítači.
usage-key = Klíč se nikdy nepíše do příkazového řádku. Použijte: stayput models --key anthropic
bad-provider = Podporovaný je jen poskytovatel anthropic.
no-model = V tomto počítači neběží žádný model. Spusťte llama-server a zkuste to znovu.
no-home = Domovská složka není známá. Nastavte HOME.
approve-needs-terminal = Ke schválení je potřeba terminál. Spusťte v terminálu: stayput approve { $id }
nothing-waiting = Žádná úloha nečeká na schválení.
task-incomplete = V deníku této úlohy chybí složka a model.
no-tasks = Nejsou žádné úlohy.
task-line = { $text }: { $state }. Začátek { $started } UTC. Úloha { $id }
state-running = běží
state-waiting = čeká na schválení
state-interrupted = přerušená
state-done = hotová
state-failed = skončila chybou
state-denied = jeden krok byl zamítnut
state-stopped = zastavená
tasks-stopped = Zastavené úlohy: { $n }
undo-restored = Obnoveno: { $path }
undo-removed = Odstraněno: { $path }
undo-not-restored = Neobnoveno, předtím se neuložilo: { $path }
undo-nothing-changed = Žádný soubor nebylo potřeba měnit.
undo-and-kept = { $done }. Kopie je uložená ve složce { $folder }
undo-force = Chcete-li tyto soubory uložit a přesto obnovit, spusťte: stayput undo --force
journal-ok = Deník je v pořádku. Kontrolní otisk: { $head }
local-model = Model v tomto počítači: { $model } ({ $provider })
context-size = Velikost kontextu v tokenech: { $n }
grade-none = Zkouška: model ji ještě neabsolvoval. Pracuje se známkou B.
grade = Známka ze zkoušky { $grade }. Úspěšné testy: { $passed } z { $total }.
exam-progress = Zkouška: hotový test { $n } z 24.
key-saved = Klíč pro anthropic je uložený.
key-none = Klíč pro anthropic není uložený.
key-prompt = Napište nebo vložte klíč pro anthropic. Nezobrazuje se. Potom stiskněte Enter.
key-stored = Klíč je uložený.
key-removed = Klíč je odstraněný.
key-empty = Nenapsali jste klíč. Nic se neuložilo.
doctor-sandbox-ok = Izolace: funguje. Příkazy běží odděleně.
doctor-sandbox-bad = Izolace: nefunguje, proto se každý příkaz odmítne. Důvod: { $reason }. Podívejte se do SECURITY.md, část Systems.
doctor-model = Model: { $text }
doctor-keys = Klíče: { $text }
doctor-key-cloud = Jsou potřeba jen pro model v cloudu.
doctor-journal = { $text }
journal-none = Deník: zatím žádný

## Errors
store-io = složku s daty Stayputu nelze použít
store-full = disk je plný. Uvolněte místo a zkuste to znovu
store-damaged = deník je poškozený u záznamu { $seq }
store-truncated = chybí konec deníku
store-no-task = taková úloha neexistuje
store-nothing-to-undo = není co vrátit
store-changed = tyto soubory se mezitím změnily, nic se nevrátilo: { $files }
vault-no-key = pro { $provider } není uložený klíč
vault-unavailable = systémové úložiště klíčů nelze použít: { $detail }
model-unreachable = model není dostupný
model-loading = model se ještě načítá. Zkuste to za chvíli.
model-unauthorized = klíč chybí nebo nebyl přijat. Uložte ho příkazem: stayput models --key anthropic
model-too-long = rozhovor je pro tento model příliš dlouhý
model-busy = příliš mnoho požadavků. Zkuste to později.
model-busy-wait = { $seconds ->
    [one] příliš mnoho požadavků. Zkuste to za { $seconds } sekundu.
    [few] příliš mnoho požadavků. Zkuste to za { $seconds } sekundy.
    [many] příliš mnoho požadavků. Zkuste to za { $seconds } sekundy.
   *[other] příliš mnoho požadavků. Zkuste to za { $seconds } sekund.
}
model-interrupted = odpověď se přerušila
model-stuck = model přestal odpovídat nebo se opakoval
model-protocol = odpověď modelového serveru nešlo přečíst
refusal-system = na tomto systému zatím nelze příkazy izolovat
refusal-helper = chybí program { $name }. Je potřeba k izolaci příkazů.
refusal-not-allowed = systém nedovoluje izolaci
refusal-setup = izolaci se nepodařilo připravit
run-doctor = Spusťte: stayput doctor
store-running = na této úloze pracuje jiné spuštění Stayputu
vault-bad-key = tento text není klíč, nic se neuložilo

## Limits, notes and failures
limit-steps = počet kroků
limit-time = čas
limit-output = délka odpovědí
notice-limit = Využito je 80 procent limitu: { $limit }.
notice-interrupted-edit = Stayput se předtím zastavil během úpravy. Teď se nic nezapsalo. Soubor: { $file }
notice-unknown-result = Stayput se předtím zastavil během běhu příkazu. Příkaz se znovu nespustil. Zkontrolujte soubory. Změny vrátíte příkazem: stayput undo --force
notice-reverted = Stayput vrátil změny v souborech, které jiné programy spouštějí samy: { $files }.
notice-kept = Změněné verze jsou uložené v { $folder }.
notice-cannot-undo = { $n ->
    [one] { $n } změnu nelze vrátit: { $files }
    [few] { $n } změny nelze vrátit, například: { $files }
   *[other] { $n } změn nelze vrátit, například: { $files }
}
notice-runs-later = { $n ->
    [one] { $n } změněný soubor spouští kód, když projekt sestavíte, nainstalujete nebo otevřete. Nejdřív si ho přečtěte: { $files }
    [few] { $n } změněné soubory spouštějí kód, když projekt sestavíte, nainstalujete nebo otevřete. Nejdřív si je přečtěte, například: { $files }
   *[other] { $n } změněných souborů spouští kód, když projekt sestavíte, nainstalujete nebo otevřete. Nejdřív si je přečtěte, například: { $files }
}
failure-folder-busy = v této složce pracuje jiná úloha; počkejte, až skončí, nebo ji zastavte příkazem: stayput stop
busy-waiting = v této složce pracuje relace { $name } a čeká na vás. Odpovědět: stayput attach { $handle }. Zastavit jen ji: stayput end { $handle }
busy-working = v této složce pracuje relace { $name }. Sledovat: stayput attach { $handle }. Zastavit jen ji: stayput end { $handle }
failure-limit = úloha dosáhla limitu: { $limit }
failure-repeating = model stále žádá totéž
failure-answer-too-long = odpověď je delší než limit
failure-model-refused = model úlohu odmítl
failure-no-answer = model skončil bez odpovědi
failure-cannot-summarize = rozhovor je příliš dlouhý a model ho nedokázal shrnout
failure-already-finished = tato úloha je už dokončená
failure-other-folder = tato úloha patří do složky { $folder }. Pokračujte v ní.
failure-nothing-to-continue = v této úloze není v čem pokračovat
model-status = modelový server odpověděl stavem { $status }
model-none-loaded = modelový server nemá načtený žádný model
package = balík
key-store-locked = je zamčené nebo byl přístup odmítnut. Odemkněte ho a zkuste to znovu.
key-store-damaged = uložený klíč je poškozený. Odstraňte ho a uložte znovu.
key-store-no-service = neběží služba pro tajemství. Spusťte GNOME Keyring nebo KWallet.
key-store-wrong-host = klíč se na tento server nesmí poslat
key-store-failed = neodpovědělo podle očekávání
failure-internal = Stayput nemohl práci dokončit. Důvod ukáže spuštění s volbou --verbose.
folder-unusable = tuto složku nelze použít
stdin-unreadable = úlohu se nepodařilo přečíst ze standardního vstupu
finished = Konec.
errors-redirected = Nepřesměrujte chybový výstup.
approve-shorter = Číslo můžete vynechat: stayput approve
do-search-here = Hledání v této složce
do-edit-file = Úprava souboru { $path }
empty-line = prázdný řádek
no-answer-given = Model nedal žádnou odpověď.
journal-whole = Deník je v pořádku.
journal-empty = Deník je prázdný.
notice-cannot-undo-all = { $n ->
    [one] { $n } změnu nelze vrátit: { $files }
    [few] { $n } změny nelze vrátit: { $files }
   *[other] { $n } změn nelze vrátit: { $files }
}
key-needs-terminal = K uložení klíče je potřeba terminál. Nic se neuložilo.

## Help and the command line
help-about = Stayput pracuje v aktuální složce. Než z ní něco odejde, zeptá se.
help-use = Použití:
help-use-task = stayput "shrň notes.md": provede jednu úlohu
help-use-prompt = stayput: ptá se na úlohy po jedné
help-use-stdin = stayput -: přečte úlohu ze standardního vstupu
help-commands = Příkazy:
help-approve = stayput approve [číslo]: rozhodnutí o úloze, která čeká na schválení
help-undo = stayput undo: vrátí nejnovější změnu
help-force = --force: i soubory, které se mezitím změnily; nejdřív se uloží
help-tasks = stayput tasks: seznam úloh
help-prompts = stayput prompts: šablony a dovednosti; spustíte je přes stayput "/NAZEV text"
help-stop = stayput stop: zastaví všechny běžící úlohy
help-models = stayput models: seznam modelů a uložených klíčů
help-exam = --exam: vyzkouší model a dá mu známku
help-key = --key anthropic: uloží klíč; vyžádá si ho a neukáže
help-forget = --forget anthropic: odstraní uložený klíč
help-doctor = stayput doctor: zkontroluje model, izolaci, klíče a deník
help-journal = stayput journal verify: zkontroluje záznam o tom, co se dělo
help-head = --head hodnota: dříve vypsaná hodnota; najde uříznutý konec
help-help = stayput help příkaz: nápověda k jednomu příkazu
help-options = Volby:
help-model = --model jméno: local, anthropic nebo anthropic:id
help-port = --port číslo: port modelového serveru v tomto počítači
help-json = --json: jeden objekt JSON na řádek
help-quiet = -q, --quiet: jen schvalování, chyby a výsledek
help-verbose = -v, --verbose: i hotové kroky, složka a podrobnosti chyb
help-plain = --plain: bez zvukového znamení
help-lang = --lang sk, cs nebo en: jazyk
help-help-option = -h, --help: tato nápověda
help-version = -V, --version: verze
usage-unknown = Neznámý argument: { $arg }
usage-quotes = Úloha z více slov patří do uvozovek: stayput "{ $task }"
usage-conflict = Toto nelze použít zároveň: { $arg } a { $other }
usage-missing-value = Chybí hodnota za { $arg }
usage-bad-value = { $arg } nepřijímá hodnotu: { $value }
usage-model = --model přijímá local, anthropic nebo anthropic:id
usage-bad-lang = --lang přijímá sk, cs nebo en
usage-other = Příkazový řádek není úplný nebo platný.
usage-more = Nápovědu zobrazí příkaz: stayput --help
usage-mistyped = { $word } není příkaz. Mysleli jste: stayput { $command }
usage-as-task = Chcete-li slovo poslat modelu jako úlohu, spusťte: stayput -- { $word }
notice-not-reverted = { $n ->
    [one] { $n } změna nebyla vrácena. Zkontrolujte ji, než projekt otevřete nebo sestavíte: { $files }
    [few] { $n } změny nebyly vráceny. Zkontrolujte je, než projekt otevřete nebo sestavíte, například: { $files }
   *[other] { $n } změn nebylo vráceno. Zkontrolujte je, než projekt otevřete nebo sestavíte, například: { $files }
}
notice-ignored-not-saved = Soubory, které git ignoruje, se neukládají, takže jejich změny nelze vrátit.
undo-left-alone = Ponecháno beze změny, protože po přerušení se na soubory gitu nesahá: { $path }
undo-kept = Odloženo stranou: { $path }. Najdete ho ve složce { $folder }
field-real = Skutečný soubor

## Sessions
session-started = Pracuje na pozadí: { $name }
session-how-to = Sledovat: stayput attach. Všechny relace: stayput sessions.
session-not-started = práci na pozadí se nepodařilo spustit
session-failed = relace neodpověděla podle očekávání: { $text }
session-goes-on = { $name } pokračuje na pozadí. Návrat: stayput attach
session-over = Relace skončila.
session-earlier = Zobrazeno od vaší poslední zprávy. Celá historie: stayput attach --all
session-waits = Práce čeká na vaše rozhodnutí. Spusťte v terminálu: stayput approve
answered-elsewhere = Na tuto otázku už někdo odpověděl jinde.
session-line = { $name }: { $state }
session-folder = Složka { $folder }
session-idle = čeká na zprávu
session-working = pracuje
session-blocked = potřebuje vaše rozhodnutí
session-done = hotová
session-error = skončila chybou
session-halted = zastavená
session-lost = přerušená
session-unknown = relace s názvem { $name } neexistuje. Všechny relace: stayput sessions
session-ended = Relace { $name } už skončila.
session-stopped = Zastaveno: { $name }
session-removed = Odstraněno i s historií: { $name }
session-kept = Složka { $folder } a větev { $branch } zůstávají.
no-sessions = Nejsou žádné relace. Novou spustíte takto: stayput start "co je potřeba udělat"
no-live-session = Neběží žádná relace. Všechny relace: stayput sessions
others-wait = { $n ->
    [one] Na vaše rozhodnutí čeká ještě jedna relace: stayput attach { $handle }
    [few] Na vaše rozhodnutí čekají ještě { $n } relace. Další: stayput attach { $handle }
    [many] Na vaše rozhodnutí čeká ještě { $n } relace. Další: stayput attach { $handle }
   *[other] Na vaše rozhodnutí čeká ještě { $n } relací. Další: stayput attach { $handle }
}
message-sent = Odesláno do: { $name }
message-woke = Relace { $name } znovu pokračuje s vaší zprávou.
kind-guest = agent { $agent }
kind-terminal = terminál
worktree-failed = kopii projektu na vlastní větvi se nepodařilo vytvořit: { $text }
worktree-needs-git = --worktree potřebuje repozitář Git.
you-said = Vy: { $text }
ask-next = Další zpráva? Prázdným řádkem odejdete, relace běží dál.
guest-asks = Jiný agent žádá o povolení. Stayput nedokáže ověřit, co tvrdí.
field-guest-step = Krok
field-guest-detail = Podrobnosti
reason-guest = agent se ptá sám
help-start = stayput start "úloha": udělá úlohu na pozadí
help-name = --name slovo: název relace
help-worktree = --worktree: na vlastní větvi Gitu, ve složce vedle projektu
help-sessions = stayput sessions: seznam relací
help-attach = stayput attach [název]: zobrazí relaci; bez názvu tu, která čeká
help-all = --all: celá historie
help-say = stayput say název "zpráva": pošle zprávu relaci
help-later = --later: až skončí současná práce
help-end = stayput end název: zastaví relaci
help-remove = --remove: odstraní i její historii
older-sessions = { $n ->
    [one] { $n } starší skončená relace není zobrazena.
    [few] { $n } starší skončené relace nejsou zobrazeny.
   *[other] { $n } starších skončených relací není zobrazeno.
} Všechny: stayput sessions --all
help-older = --all: i starší, které už skončily
terminal-needs-terminal = terminálovou relaci lze zobrazit jen v terminálu na macOS nebo Linuxu
terminal-how-to-leave = Odchod: Ctrl-B a potom D. Terminál pokračuje na pozadí.
help-terminal = stayput terminal: shell, který pokračuje i po zavření okna

## App and devices
app-opened = Aplikace je otevřená v prohlížeči. Adresa, platí jednou: { $link }
app-open-yourself = Otevřete tuto adresu v prohlížeči. Platí jednou a deset minut: { $link }
app-closed = Aplikace je zavřená. Relace pokračují.
app-failed = aplikaci se nepodařilo spustit nebo neodpověděla
app-missing = tento program byl sestaven bez aplikace. Ve složce Stayputu spusťte: bun install, bun run build a potom Stayput nainstalujte znovu
pair-link = Otevřete tuto adresu na zařízení. Platí jednou a deset minut: { $link }
pair-code = Kód pro zařízení. Platí jednou a deset minut: { $code }
pair-proxy = Stayput je dostupný jen z tohoto počítače, na portu { $port }. Pro telefon nechte na tento port vést vlastní soukromou síť se šifrováním, například Tailscale Serve. Potom spusťte: stayput pair telefon --host nazev.tohoto.pocitace
pair-may-approve = Toto zařízení smí odpovídat na otázky Strážce a používat terminály.
pair-may-not-approve = Toto zařízení nesmí odpovídat na otázky Strážce.
pair-bad-host = toto není název počítače: { $host }
no-devices = Není připojeno žádné zařízení.
device-line = { $name }: { $right }
device-unknown = zařízení s názvem { $name } neexistuje. Všechna: stayput devices
device-removed = Odstraněno a hned odpojeno: { $name }
right-read = smí se jen dívat
right-work = smí spouštět relace a psát jim
right-approve = smí všechno, i odpovídat Strážci
help-app = stayput app: otevře aplikaci v prohlížeči
help-no-browser = --no-browser: jen vypíše adresu
help-close = --close: ukončí aplikaci; relace pokračují
help-pair = stayput pair název: připojí telefon nebo jiný počítač
help-may = --may read, work nebo approve: co smí; bez volby work
help-host = --host název: pod ním vede váš HTTPS proxy na tento počítač
help-devices = stayput devices: seznam připojených zařízení
help-device-remove = --remove název: odpojí zařízení
guest-not-started = Agent se nespustil: { $why }
guest-missing = { $name } není nainstalovaný nebo není v PATH
guest-unknown = Stayput nezná agenta { $name }. Zná: { $known }
guest-unprotected = Tento agent běží bez izolace. Může všechno, co vy, a Stayput ho nedokáže zastavit.
help-guest = stayput guest jméno ["úloha"]: claude, codex, pi, opencode, gemini, izolovaně
help-guest-host = --host název: adresa, ke které se tento agent smí připojit; zapamatuje se
help-no-sandbox = --no-sandbox: agent smí všechno, co vy
guest-refused = Odmítli jste. Agent se nespustil.
prompt-unknown = Šablona ani dovednost s názvem { $name } neexistuje. Zpráva se odeslala tak, jak jste ji napsali. Všechny ukáže: stayput prompts
prompt-unreadable = Tuto šablonu nebo dovednost nelze použít: { $file }. Musí to být textový soubor do 64 KB. Zpráva se odeslala tak, jak jste ji napsali.
no-prompts = Zatím nemáte žádné šablony. Napište ji do souboru { $folder }/prompts/NAZEV.md a spusťte ji přes /NAZEV
prompt-own = vaše šablona
prompt-skill = vaše dovednost
prompt-project = dovednost tohoto projektu

## History and scripts
help-wait = --wait: počká na konec práce a vypíše odpověď
help-search = stayput search "text": najde řádky v historii všech relací
help-search-name = --name slovo: jen v této relaci
help-export = stayput export jméno: rozhovor jako Markdown
help-branch = stayput branch jméno: zkopíruje rozhovor do nové relace
help-back = --back číslo: bez vašich posledních zpráv a toho, co po nich bylo
search-hit = { $name }, { $who }: { $text }
search-none = Nic se nenašlo.
search-more = { $n ->
    [one] Našel se ještě { $n } řádek. Hledejte přesnější slova.
    [few] Našly se ještě { $n } řádky. Hledejte přesnější slova.
   *[other] Našlo se ještě { $n } řádků. Hledejte přesnější slova.
}
who-you = vy
who-stayput = Stayput
who-guest = host { $agent }
export-title = Rozhovor
export-you = Vy
export-answer = Odpověď
export-guest = Odpověď agenta { $agent } (jiný program)
export-steps = Kroky
export-guest-steps = Kroky agenta { $agent } (jiný program)
export-question = Otázka od Stayputu
export-guest-question = Otázka od agenta { $agent } (jiný program)
export-note = Poznámka od Stayputu
export-answered-yes = Odpovězeno: ano.
export-answered-no = Odpovězeno: ne.
export-unanswered = Bez odpovědi.
export-no-screen = Terminál si historii obrazovky neukládá.
branch-made = Nová relace: { $name }. Je to kopie relace { $from }.
branch-files = Soubory se nevracejí zpět: zůstávají tak, jak jsou teď.
branch-go-on = Pokračovat: stayput say { $handle } "zpráva"
branch-only-stayput = Zkopírovat jde jen relaci vlastního agenta Stayputu. Jiný agent si rozhovor nechává pro sebe.
branch-no-terminal = Terminál nemá rozhovor, který by šel zkopírovat.
branch-nothing = V relaci { $name } zatím není co kopírovat.
branch-too-far = { $n ->
    [one] Vaše zpráva je tu jen { $n }. Za --back dejte menší číslo.
    [few] Vaše zprávy jsou tu jen { $n }. Za --back dejte menší číslo.
   *[other] Vašich zpráv je tu jen { $n }. Za --back dejte menší číslo.
}
branch-unclear = Z historie není jasné, kde ta zpráva začíná, proto se nic nezkopírovalo.
wait-session = Relace: { $name }
wait-decision = Práce čeká na vaše rozhodnutí. Odpovědět: stayput attach { $handle }
wait-over = Relace skončila dřív, než byla práce hotová.
wait-no-terminal = --wait nefunguje s relací terminálu.
branch-copy-of = Toto je kopie relace { $from }.

## MCP servers
mcp-grade = MCP servery potřebují model se stupněm A, protože volání nejde vrátit zpět. Model vyzkoušíte takto: stayput models --exam
mcp-added = Přidáno: { $name }. Použijte takto: stayput --mcp { $name } "úloha"
mcp-save-key = Jeho klíč uložíte takto: stayput mcp key { $name }
mcp-removed = Odstraněno: { $name }
mcp-none = Nemáte žádné MCP servery. Přidáte ho: stayput mcp add jméno -- program
mcp-unknown = MCP server { $name } neexistuje. Všechny ukáže: stayput mcp list
mcp-exists = { $name } už existuje. Změníte ho takto: stayput mcp remove { $name }
mcp-bad-name = Ve jméně použijte písmena, číslice, - a _, nejvýše 32: { $name }
mcp-needs-program = Za -- napište program serveru.
mcp-bad-entry = Tento server nelze přidat: { $why }
mcp-damaged = Seznam MCP serverů je poškozený: { $file }. Opravte nebo smažte tento soubor.
mcp-hosts = Síť: { $list }
mcp-folders = Složky: { $list }
mcp-keys = Klíče: { $list }
mcp-key-prompt = Napište nebo vložte klíč pro { $variable }. Nezobrazí se. Pak stiskněte Enter.
mcp-needs-no-key = { $name } jste přidali bez --key, proto žádný klíč nedostane.
mcp-no-key = chybí klíč { $variable }. Uložíte ho takto: stayput mcp key { $name }
mcp-key-left = Tyto klíče jsou stále v úložišti klíčů systému: { $list }
mcp-not-started = MCP server { $name } se nespustil, úloha nezačala: { $why }
mcp-refused = odmítli jste
mcp-nobody = je potřeba vaše ano, spusťte to v terminálu
mcp-in-project = jeho program leží v tomto projektu, kde se dá změnit
mcp-sees-project = jeho složka nastavení by mu otevřela tento projekt
mcp-slow = neodpověděl včas
mcp-ended = hned skončil. Server může potřebovat --host nebo --settings
mcp-stopped = zastavili jste ho
mcp-version = používá verzi protokolu, kterou Stayput nezná
mcp-protocol = nerozumí protokolu
mcp-error = odpověděl chybou: { $why }
mcp-left-out = Nástroje serveru { $name }, které se nepoužijí: { $tools }
mcp-why-name = jméno nelze použít
mcp-why-clash = jméno je obsazené
mcp-why-many = příliš mnoho nástrojů
mcp-why-big = příliš velký
mcp-more = a dalších { $n }
failure-internal-short = ve Vatře něco selhalo
usage-mcp-place = --mcp patří k úloze nebo k stayput start.
help-mcp = stayput mcp: MCP servery, které může úloha použít
help-mcp-add = stayput mcp add jméno -- program: přidá server
help-mcp-host = --host název: adresa, ke které se server smí připojit
help-mcp-settings = --settings složka: složka ve vašem domově, čtení a zápis
help-mcp-key = --key PROMĚNNÁ: proměnná, ve které server dostane klíč
help-mcp-save-key = stayput mcp key jméno: zadáte klíče serveru; nezobrazí se
help-mcp-list = stayput mcp list: servery, které jste přidali
help-mcp-remove = stayput mcp remove jméno: zapomene server
help-start-mcp = --mcp jméno: použije tento MCP server
help-mcp-option = --mcp jméno: MCP server pro úlohu, může být i vícekrát
