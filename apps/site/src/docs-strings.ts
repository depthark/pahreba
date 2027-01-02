import type { Lang } from "./sources.ts";

const en = {
  lead: "How to use Stayput as it is in the repository today. It is under construction.",
  commands: "Commands",
  commandsNote: "These lines are the help of the program itself.",
  oneTask: "Giving a task",
  allCommands: "All commands",
  everywhere: "Options of every command",
  background: "Background sessions",
  app: "App and phone",
  states: "States of a session",
  statesNote: "A state is always a word:",
  models: "Models",
  modelsBody: `<p>A model on your own computer is the default. Stayput looks for a llama.cpp server on ports 8080 and 9931 of this computer; <code>--port</code> names another one. The model has to be able to call tools.</p>
<p>A cloud model is chosen with <code>--model anthropic</code>. Save its key with <code>stayput models --key anthropic</code>: it is asked for and not shown. <strong>A cloud provider sees everything the agent reads.</strong> The cloud path has not yet been tried against the real service.</p>
<p><code>stayput models --exam</code> tests a model and gives it a grade. A model without an exam works with grade B: one tool at a time, and only actions that can be undone. The grade is about quality. Safety does not depend on it.</p>`,
  undo: "Undo",
  undoBody: `<p><code>stayput undo</code> takes back the newest change. A file that changed since is not overwritten; <code>stayput undo --force</code> saves it first and then restores.</p>
<p>What undo cannot do:</p>
<ul><li>Files that git ignores are not saved, so their changes cannot be taken back.</li>
<li>After <code>kill -9</code> or a power cut in the middle of a command, Stayput cannot tell its changes from yours.</li>
<li>The saved copies are in <code>~/.stayput</code>, readable only by you. They hold the contents of files, secret ones included, and nothing removes them yet.</li></ul>`,
  journal: "Journal",
  journalBody: `<p>Stayput records what happened in a chain of records on your computer. <code>stayput journal verify</code> checks the chain and prints its last value. Give that value back later with <code>--head</code> and a journal whose end was cut off is found.</p>
<p>The journal finds damage and naive edits. It does not find a full rewrite by another program that runs as you.</p>`,
  accessibility: "Accessibility",
  accessibilityBody: `<p>Stayput only adds lines. There is no full screen, spinner, redraw or box, because screen readers handle added lines and fail on redraws. The exception is a terminal session, which shows another program as it draws itself. Nothing depends on colour, and <code>--plain</code> also removes the bell.</p>
<p>It speaks English, Slovak and Czech: <code>--lang</code> chooses, otherwise your system settings do. An approval is a whole word, typed into a real terminal. A word typed before the question does not count.</p>`,
  wordsCaption: "Words that answer a question",
  word: "Type",
  when: "To",
  words: ["say yes", "run a command", "send data", "open an address", "allow", "say no", "see the whole text first"],
  accessibilityLimits: `<p><strong>Not tried yet:</strong> no person has used Stayput with a screen reader or a braille display. One known limit: when the output goes through <code>| tee</code>, text of the model can look like Stayput’s own lines.</p>`,
};

export type DocStrings = typeof en;

const sk: DocStrings = {
  lead: "Ako sa Stayput používa v podobe, v akej je dnes v repozitári. Je vo vývoji.",
  commands: "Príkazy",
  commandsNote: "Tieto riadky sú pomoc samotného programu.",
  oneTask: "Ako zadať úlohu",
  allCommands: "Všetky príkazy",
  everywhere: "Voľby všetkých príkazov",
  background: "Relácie na pozadí",
  app: "Aplikácia a telefón",
  states: "Stavy relácie",
  statesNote: "Stav je vždy slovo:",
  models: "Modely",
  modelsBody: `<p>Predvolený je model vo vašom počítači. Stayput hľadá server llama.cpp na portoch 8080 a 9931 tohto počítača; iný port zadáte voľbou <code>--port</code>. Model musí vedieť volať nástroje.</p>
<p>Model v cloude sa vyberá voľbou <code>--model anthropic</code>. Jeho kľúč uložíte príkazom <code>stayput models --key anthropic</code>: vypýta si ho a neukáže. <strong>Poskytovateľ v cloude vidí všetko, čo agent číta.</strong> Cesta do cloudu sa ešte neskúšala so skutočnou službou.</p>
<p><code>stayput models --exam</code> model vyskúša a dá mu známku. Model bez skúšky pracuje so známkou B: vždy jeden nástroj a len kroky, ktoré sa dajú vrátiť. Známka hovorí o kvalite. Bezpečnosť od nej nezávisí.</p>`,
  undo: "Vrátenie zmien",
  undoBody: `<p><code>stayput undo</code> vráti najnovšiu zmenu. Súbor, ktorý sa medzitým zmenil, neprepíše; <code>stayput undo --force</code> ho najprv uloží a potom obnoví.</p>
<p>Čo vrátenie nevie:</p>
<ul><li>Súbory, ktoré git ignoruje, sa neukladajú, takže ich zmeny sa nedajú vrátiť.</li>
<li>Po <code>kill -9</code> alebo výpadku prúdu uprostred príkazu Stayput nevie rozlíšiť svoje zmeny od vašich.</li>
<li>Uložené kópie sú v <code>~/.stayput</code> a čítať ich môžete len vy. Obsahujú obsah súborov vrátane tajných a zatiaľ ich nič neodstraňuje.</li></ul>`,
  journal: "Denník",
  journalBody: `<p>Stayput zapisuje, čo sa dialo, do reťaze záznamov vo vašom počítači. <code>stayput journal verify</code> reťaz skontroluje a vypíše jej poslednú hodnotu. Keď ju neskôr zadáte voľbou <code>--head</code>, nájde sa denník s odrezaným koncom.</p>
<p>Denník nájde poškodenie a naivné úpravy. Úplné prepísanie iným programom, ktorý beží ako vy, nenájde.</p>`,
  accessibility: "Prístupnosť",
  accessibilityBody: `<p>Stayput iba pridáva riadky. Nemá celú obrazovku, otáčajúce sa koliesko, prekresľovanie ani rámčeky, lebo čítačky obrazovky pridané riadky zvládnu a na prekresľovaní zlyhávajú. Výnimkou je relácia s terminálom, ktorá ukazuje iný program tak, ako sa sám kreslí. Nič nezávisí od farby a <code>--plain</code> vypne aj zvukové znamenie.</p>
<p>Hovorí po anglicky, slovensky a česky: jazyk určí <code>--lang</code>, inak nastavenie systému. Schválenie je celé slovo napísané do skutočného terminálu. Slovo napísané pred otázkou sa nepočíta.</p>`,
  wordsCaption: "Slová, ktorými sa odpovedá na otázku",
  word: "Napíšte",
  when: "Keď chcete",
  words: ["povedať áno", "spustiť príkaz", "odoslať údaje", "otvoriť adresu", "povoliť", "povedať nie", "najprv vidieť celý text"],
  accessibilityLimits: `<p><strong>Ešte nevyskúšané:</strong> s čítačkou obrazovky ani s braillovským riadkom Stayput ešte nikto nepoužil. Jedno známe obmedzenie: keď výstup ide cez <code>| tee</code>, text modelu môže vyzerať ako riadky samotného Stayputu.</p>`,
};

const cs: DocStrings = {
  lead: "Jak se Stayput používá v podobě, v jaké je dnes v repozitáři. Je ve vývoji.",
  commands: "Příkazy",
  commandsNote: "Tyto řádky jsou nápověda samotného programu.",
  oneTask: "Jak zadat úlohu",
  allCommands: "Všechny příkazy",
  everywhere: "Volby všech příkazů",
  background: "Relace na pozadí",
  app: "Aplikace a telefon",
  states: "Stavy relace",
  statesNote: "Stav je vždy slovo:",
  models: "Modely",
  modelsBody: `<p>Výchozí je model ve vašem počítači. Stayput hledá server llama.cpp na portech 8080 a 9931 tohoto počítače; jiný port zadáte volbou <code>--port</code>. Model musí umět volat nástroje.</p>
<p>Model v cloudu se vybírá volbou <code>--model anthropic</code>. Jeho klíč uložíte příkazem <code>stayput models --key anthropic</code>: vyžádá si ho a neukáže. <strong>Poskytovatel v cloudu vidí všechno, co agent čte.</strong> Cesta do cloudu se ještě nezkoušela se skutečnou službou.</p>
<p><code>stayput models --exam</code> model vyzkouší a dá mu známku. Model bez zkoušky pracuje se známkou B: vždy jeden nástroj a jen kroky, které se dají vrátit. Známka mluví o kvalitě. Bezpečnost na ní nezávisí.</p>`,
  undo: "Vrácení změn",
  undoBody: `<p><code>stayput undo</code> vrátí nejnovější změnu. Soubor, který se mezitím změnil, nepřepíše; <code>stayput undo --force</code> ho nejdřív uloží a potom obnoví.</p>
<p>Co vrácení neumí:</p>
<ul><li>Soubory, které git ignoruje, se neukládají, takže jejich změny nelze vrátit.</li>
<li>Po <code>kill -9</code> nebo výpadku proudu uprostřed příkazu Stayput nepozná své změny od vašich.</li>
<li>Uložené kopie jsou v <code>~/.stayput</code> a číst je smíte jen vy. Obsahují obsah souborů včetně tajných a zatím je nic neodstraňuje.</li></ul>`,
  journal: "Deník",
  journalBody: `<p>Stayput zapisuje, co se dělo, do řetězu záznamů ve vašem počítači. <code>stayput journal verify</code> řetěz zkontroluje a vypíše jeho poslední hodnotu. Když ji později zadáte volbou <code>--head</code>, najde se deník s uříznutým koncem.</p>
<p>Deník najde poškození a naivní úpravy. Úplné přepsání jiným programem, který běží jako vy, nenajde.</p>`,
  accessibility: "Přístupnost",
  accessibilityBody: `<p>Stayput jen přidává řádky. Nemá celou obrazovku, točící se kolečko, překreslování ani rámečky, protože čtečky obrazovky přidané řádky zvládnou a na překreslování selhávají. Výjimkou je relace s terminálem, která ukazuje jiný program tak, jak se sám kreslí. Nic nezávisí na barvě a <code>--plain</code> vypne i zvukové znamení.</p>
<p>Mluví anglicky, slovensky a česky: jazyk určí <code>--lang</code>, jinak nastavení systému. Schválení je celé slovo napsané do skutečného terminálu. Slovo napsané před otázkou se nepočítá.</p>`,
  wordsCaption: "Slova, kterými se odpovídá na otázku",
  word: "Napište",
  when: "Když chcete",
  words: ["říct ano", "spustit příkaz", "odeslat data", "otevřít adresu", "povolit", "říct ne", "nejdřív vidět celý text"],
  accessibilityLimits: `<p><strong>Ještě nevyzkoušeno:</strong> se čtečkou obrazovky ani s braillským řádkem Stayput ještě nikdo nepoužil. Jedno známé omezení: když výstup jde přes <code>| tee</code>, text modelu může vypadat jako řádky samotného Stayputu.</p>`,
};

export const docStrings: Record<Lang, DocStrings> = { en, sk, cs };
