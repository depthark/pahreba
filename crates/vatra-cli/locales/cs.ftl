# Vatra, česky. Krátké věty.

## Approval
approval-needed = Je potřeba schválení.
wants-read = Vatra chce číst soubor mimo složku.
wants-search = Vatra chce hledat mimo složku.
wants-edit = Vatra chce upravit soubor.
wants-run = Vatra chce spustit příkaz.
wants-fetch = Vatra chce otevřít webovou adresu.
wants-send = Vatra chce odeslat data.
wants-unknown = Vatra chce použít neznámý nástroj.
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
field-data = Odejde
field-why = Proč se ptáme
field-outside = V úloze se četl cizí obsah
field-undo = Lze vrátit
change-lines = přidané řádky: { $added }, odstraněné: { $removed }
data-nothing = nic neopustí počítač
data-command = vše, co příkaz umí přečíst v této složce
data-address = požadavek na tuto adresu
data-bytes = { $bytes ->
    [one] { $bytes } bajt
    [few] { $bytes } bajty
    [many] { $bytes } bajtu
   *[other] { $bytes } bajtů
}
data-unknown = není známo
host-port = { $host }, port 443
value-yes = ano
value-no = ne
value-undo = ano, přes vatra undo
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
cut-warning = Není vidět všechno. Napište více a zobrazí se celé. Dříve to nelze schválit.
line-of = { $label }, řádek { $n } z { $total }: { $value }
word-yes = ano
word-yes-also = ano
word-run = spustit
word-send = odeslat
word-open = otevřít
word-allow = povolit
word-no = ne
word-more = více
prompt = Napište { $word }, { $no } nebo { $more }. Potom stiskněte Enter.
prompt-cut = Napište { $no } nebo { $more }. Potom stiskněte Enter.
not-confirmed = Nepotvrzeno.
read-first = Nepotvrzeno. Nejdřív napište { $more }.
approved = Schváleno.
refused = Zamítnuto.
no-answer = Bez odpovědi. Zamítnuto.
nobody-can-answer = Tady nemá kdo odpovědět, proto se nic neudělalo.
continue-with = Rozhodněte v terminálu příkazem: vatra approve { $id }
not-saved = Tato úloha se neuložila, proto v ní nelze pokračovat. Spusťte ji znovu v terminálu.

## Reasons
reason-outside-workspace = soubor je mimo složku
reason-starts-by-itself = jiné programy spouštějí tento soubor bez zeptání
reason-not-reversible = nelze to vrátit
reason-network-access = potřebuje síť
reason-address-not-from-user = tuto adresu jste nenapsali vy
reason-sends-data = posílá data pryč z tohoto počítače

deny-secret-file = soubor může obsahovat tajemství
deny-control-file = řídicí soubory gitu a data Vatry nelze měnit
deny-write-outside = soubory mimo složku nelze měnit
deny-hard-link = soubor má více než jeden pevný odkaz
deny-network-after-foreign = po přečtení cizího obsahu nesmí příkaz použít síť
deny-bad-host = jméno serveru není platné
deny-bad-address = webová adresa není platná
deny-bad-target = cesta není jednoznačná
deny-secret-in-context = dokud je v rozhovoru tajemství, nic se nesmí odeslat
deny-unknown-tool = takový nástroj neexistuje
deny-grade-too-low = tento model neukázal, že zvládne kroky, které nelze vrátit. Spusťte vatra models --exam
deny-refused-by-user = řekli jste ne

## Steps and progress
model = Model: { $model }
folder = Složka: { $folder }
answer = odpověď: { $text }
do-read = Čtení { $path }
do-search = Hledání v { $path }
do-edit = Úprava { $path }, přidané řádky: { $added }, odstraněné: { $removed }
do-run = Spuštění { $command }
do-fetch = Otevření { $url }
do-send = Odeslání pro { $to }, bajty: { $bytes }
do-unknown = Neznámý nástroj { $tool }
step-ok = Hotový krok: { $step }
step-failed = Nepodařilo se: { $step }
step-denied = Zakázáno: { $step }. Důvod: { $reason }.
note = Poznámka: { $text }
error = Chyba: { $text }
still-working = Stále pracuji.
done = Hotovo.
done-refused = Konec. Jeden krok jste zamítli.
stopped = Zastaveno.
cloud-notice = Model je v cloudu. To, co Vatra v této úloze přečte, i obsah souborů, se posílá poskytovateli { $provider }.

## Commands
ask-task = Napište úlohu a stiskněte Enter. Prázdný řádek ukončí program. Každá úloha začíná znovu.
needs-terminal = Toto potřebuje terminál. Úlohu přes rouru zadáte příkazem: vatra -
empty-task = Úloha je prázdná.
usage-task-and-command = Zadejte úlohu nebo příkaz, ne obojí.
usage-port-cloud = Volba --port platí jen pro model v tomto počítači.
usage-key = Klíč se nikdy nepíše do příkazového řádku. Použijte: vatra models --key anthropic
bad-provider = Podporovaný je jen poskytovatel anthropic.
no-model = V tomto počítači neběží žádný model. Spusťte llama-server a zkuste to znovu.
no-home = Domovská složka není známá. Nastavte HOME.
approve-needs-terminal = Ke schválení je potřeba terminál. Spusťte v terminálu: vatra approve { $id }
nothing-waiting = Žádná úloha nečeká na schválení.
task-incomplete = V deníku této úlohy chybí složka a model.
no-tasks = Nejsou žádné úlohy.
task-line = Úloha { $id }: { $state }. Začátek { $started } UTC. { $text }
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
undo-force = Chcete-li tyto soubory uložit a přesto obnovit, spusťte: vatra undo --force
journal-ok = Deník je celý. Hlava: { $head }
local-model = Model v tomto počítači: { $model } ({ $provider })
context-size = Velikost kontextu v tokenech: { $n }
grade-none = Zkouška: nedělal ji. Model pracuje se známkou B.
grade = Známka ze zkoušky { $grade }. Úspěšné testy: { $passed } z { $total }.
exam-progress = Hotové testy zkoušky: { $n }
key-saved = Klíč pro anthropic je uložený.
key-none = Klíč pro anthropic není uložený.
key-prompt = Napište nebo vložte klíč pro anthropic. Nezobrazuje se. Potom stiskněte Enter.
key-stored = Klíč je uložený.
key-removed = Klíč je odstraněný.
key-empty = Nenapsali jste klíč. Nic se neuložilo.
doctor-sandbox-ok = Izolace: funguje. Příkazy běží odděleně.
doctor-sandbox-bad = Izolace: nefunguje, proto se každý příkaz odmítne. Důvod: { $reason }
doctor-model = Model: { $text }
doctor-keys = Úložiště klíčů: { $text }
doctor-journal = Deník: { $text }
journal-none = zatím žádný

## Errors
store-io = složku s daty Vatry nelze použít: { $detail }
store-damaged = deník je poškozený u záznamu { $seq }
store-truncated = chybí konec deníku
store-no-task = taková úloha neexistuje
store-nothing-to-undo = není co vrátit
store-changed = tyto soubory se mezitím změnily, nic se nevrátilo: { $files }
vault-no-key = pro { $provider } není uložený klíč
vault-unavailable = systémové úložiště klíčů nelze použít: { $detail }
model-unreachable = model není dostupný: { $detail }
model-loading = model se ještě načítá. Zkuste to za chvíli.
model-unauthorized = klíč chybí nebo nebyl přijat. Uložte ho příkazem: vatra models --key anthropic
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
model-protocol = odpověď nešlo přečíst: { $detail }
refusal-system = na tomto systému zatím nelze příkazy izolovat
refusal-helper = chybí program { $name }. Je potřeba k izolaci příkazů.
refusal-not-allowed = systém nedovoluje izolaci: { $detail }
refusal-setup = izolaci se nepodařilo připravit: { $detail }
store-running = na této úloze pracuje jiná vatra
vault-bad-key = tento text není klíč, nic se neuložilo

## Limits, notes and failures
limit-steps = počet kroků
limit-time = čas
limit-output = délka odpovědí
notice-limit = Využito je 80 procent limitu: { $limit }.
notice-interrupted-edit = Vatra se předtím zastavila během úpravy. Teď se nic nezapsalo. Soubor: { $file }
notice-unknown-result = Vatra se předtím zastavila během běhu příkazu. Příkaz se znovu nespustil. Zkontrolujte soubory. Změny vrátíte příkazem: vatra undo --force
notice-reverted = Vatra vrátila změny v souborech, které jiné programy spouštějí samy: { $files }.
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
failure-folder-busy = v této složce pracuje jiná úloha; počkejte, až skončí, nebo ji zastavte příkazem: vatra stop
failure-limit = úloha dosáhla limitu: { $limit }
failure-repeating = model stále žádá totéž
failure-answer-too-long = odpověď je delší než limit
failure-model-refused = model úlohu odmítl
failure-no-answer = model skončil bez odpovědi
failure-cannot-summarize = rozhovor je příliš dlouhý a model ho nedokázal shrnout
failure-already-finished = tato úloha je už dokončená
failure-other-folder = tato úloha patří do složky { $folder }. Pokračujte v ní.
failure-nothing-to-continue = v této úloze není v čem pokračovat
notice-not-reverted = { $n ->
    [one] { $n } změna nebyla vrácena. Zkontrolujte ji, než projekt otevřete nebo sestavíte: { $files }
    [few] { $n } změny nebyly vráceny. Zkontrolujte je, než projekt otevřete nebo sestavíte, například: { $files }
   *[other] { $n } změn nebylo vráceno. Zkontrolujte je, než projekt otevřete nebo sestavíte, například: { $files }
}
notice-ignored-not-saved = Soubory, které git ignoruje, se neukládají, takže jejich změny nelze vrátit.
undo-left-alone = Ponecháno beze změny, protože po přerušení se na soubory gitu nesahá: { $path }
undo-kept = Odloženo stranou: { $path }. Najdete ho ve složce { $folder }
field-real = Skutečný soubor
