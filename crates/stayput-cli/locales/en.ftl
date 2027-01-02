# Stayput, English. Short sentences. Keys are the same in all three files.

## Approval
approval-needed = Approval needed.
wants-read = Stayput wants to read a file outside the folder.
wants-search = Stayput wants to search outside the folder.
wants-edit = Stayput wants to edit a file.
wants-run = Stayput wants to run a command.
wants-fetch = Stayput wants to open a web address.
wants-send = Stayput wants to send data.
wants-unknown = Stayput wants to use an unknown tool.
wants-guest = Stayput wants to start another agent.
wants-mcp = Stayput wants to start an MCP server.
field-command = Command
field-folder = Folder
field-file = File
field-change = Change
field-removes = Removes
field-adds = Adds
field-content = Content
field-address = Address
field-to = To
field-tool = Tool
field-agent = Agent
field-server = Server
field-program = Program
field-settings = Settings folder
field-key = Key
field-means = What this means
field-data = Data sent
field-why = Why you are asked
field-outside = Outside content was read in this task
field-undo = Can be undone
change-lines = lines added: { $added }, removed: { $removed }
data-nothing = nothing
data-command = anything the command can read in this folder
data-address = a request to this address
data-bytes = { $bytes ->
    [one] { $bytes } byte
   *[other] { $bytes } bytes
}
data-unknown = unknown
data-guest = what it reads can go to these servers
data-mcp = nothing, until you approve a call
data-mcp-net = what you approve in calls can go on to these servers
mcp-held = it runs in the sandbox, in an empty folder, not in your project
mcp-asked = each call to it is asked about separately
mcp-outside = its words are outside content, so commands get no network
mcp-gets-key = { $variable }; the server reads it and can use it as it likes
guest-decides = the other agent decides by itself inside this folder
guest-access = it can read and change this folder and its own settings
guest-promise = Stayput's promise does not hold for it
host-port = { $host }, port 443
value-yes = yes
value-no = no
value-undo = yes, with stayput undo
spaces = [{ $n ->
    [one] { $n } space
   *[other] { $n } spaces
}]
hidden = { $n ->
    [one] [... { $n } character not shown ...]
   *[other] [... { $n } characters not shown ...]
}
cut-warning = Only a part is shown. The word more prints all of it. It cannot be approved before that.
line-of = { $label }, line { $n } of { $total }: { $value }
word-yes = yes
word-run = run
word-start = start
word-send = send
word-open = open
word-allow = allow
word-no = no
word-more = more
prompt = Type { $word }, { $no }, or { $more }. Then press Enter.
prompt-cut = Type { $no } or { $more }. Then press Enter.
not-confirmed = Not confirmed.
read-first = Not confirmed. Type { $more } first.
approved = Approved.
refused = Refused.
no-answer = No answer. Refused.
nobody-can-answer = Nobody can answer here, so nothing was done.
continue-with = To decide, run this in a terminal: stayput approve { $id }
not-saved = This task was not saved, so it cannot be continued. Run it again in a terminal.

## Reasons
reason-outside-workspace = the file is outside the folder
reason-starts-by-itself = other programs run this file without asking
reason-not-reversible = it cannot be undone
reason-network-access = it needs the network
reason-address-not-from-user = you did not type this address
reason-sends-data = it sends data away from this computer
reason-starts-guest = it starts another agent
reason-starts-mcp = it starts an MCP server

deny-secret-file = the file may contain secrets
deny-control-file = git control files and Stayput's own data cannot be changed
deny-write-outside = files outside the folder cannot be changed
deny-hard-link = the file has more than one hard link
deny-network-after-foreign = a command cannot use the network after outside content was read
deny-bad-host = the host name is not valid
deny-bad-address = the web address is not valid
deny-bad-target = the path is not clear
deny-secret-in-context = nothing may be sent while a secret is in the conversation
deny-unknown-tool = there is no such tool
deny-grade-too-low = this model has not shown that it can do actions without undo. Run stayput models --exam
deny-refused-by-user = you did not approve it

## Steps and progress
model = Model: { $model }
folder = Folder: { $folder }
answer = answer: { $text }
do-read = Read { $path }
do-search = Search { $path }
do-edit = Edit { $path }, lines added: { $added }, removed: { $removed }
do-run = Run { $command }
do-guest = Start the agent { $agent }
do-mcp = Start the MCP server { $name }
do-fetch = Open { $url }
do-send = Send to { $to }, bytes: { $bytes }
do-unknown = Use unknown tool { $tool }
step-ok = Finished: { $step }
step-failed = Failed: { $step }
guest-step = Step of the agent { $agent }: { $step }
guest-step-failed = Failed step of the agent { $agent }: { $step }
step-not-isolated = Failed: { $step }. Reason: { $reason }. Run: stayput doctor
step-denied = Denied: { $step }. Reason: { $reason }.
note = Note: { $text }
error = Error: { $text }
still-working = Still working.
done = Done.
done-refused = Finished. One action was not approved.
stopped = Stopped.
cloud-notice = The model is in the cloud. What Stayput reads in this task, file contents too, is sent to { $provider }.

## Commands
ask-task = Type a task and press Enter. An empty line ends. Each task starts fresh.
needs-terminal = This needs a terminal. To give a task through a pipe, use stayput followed by a hyphen: stayput -
empty-task = The task is empty.
usage-task-and-command = Give a task or a command, not both.
usage-port-cloud = The option --port is only for a model on this computer.
usage-key = The key is never given on the command line. Use: stayput models --key anthropic. Other providers: openai, google, opencode-go, opencode.
bad-provider = The providers are anthropic, openai, google, opencode-go and opencode.
no-model = No model is running on this computer. Start llama-server and try again.
no-home = The home folder is not known. Set HOME.
approve-needs-terminal = Approving needs a terminal. Run this in a terminal: stayput approve { $id }
nothing-waiting = No task is waiting for approval.
task-incomplete = The journal of this task does not say which folder and model it used.
no-tasks = There are no tasks.
task-line = { $text }: { $state }. Started { $started } UTC. Task { $id }
state-running = running
state-waiting = waiting for approval
state-interrupted = interrupted
state-done = done
state-failed = failed
state-denied = an action was refused
state-stopped = stopped
tasks-stopped = Stopped tasks: { $n }
undo-restored = Restored: { $path }
undo-removed = Removed: { $path }
undo-not-restored = Not restored, it was not saved before: { $path }
undo-nothing-changed = No file needed a change.
undo-and-kept = { $done }. A copy is kept in { $folder }
undo-force = To save these files and restore them anyway, run: stayput undo --force
journal-ok = The journal is whole. Its check value: { $head }
local-model = Model on this computer: { $model } ({ $provider })
context-size = Context size in tokens: { $n }
grade-none = Exam: not taken yet. The model works with grade B.
grade = Exam grade { $grade }. Passed { $passed } of { $total }.
exam-progress = Exam: test { $n } of 24 finished.
key-saved = saved for { $list }
key-none = none saved
model-default = New tasks use: { $model }.
model-offer-trains = { $id } (the provider trains on what it is sent)
model-offers-none = The provider lists no model that fits.
key-prompt = Type or paste the key for { $provider }. It is not shown. Then press Enter.
key-stored = The key is saved.
key-removed = The key is removed.
key-empty = No key was typed. Nothing was saved.
doctor-sandbox-ok = Sandbox: works. Commands run isolated.
doctor-sandbox-bad = Sandbox: does not work, so every command is refused. Reason: { $reason }. See SECURITY.md, Systems.
doctor-model = Model: { $text }
doctor-keys = Keys: { $text }
doctor-key-cloud = Only needed for a cloud model.
doctor-journal = { $text }
journal-none = Journal: none yet

## Errors
store-io = Stayput's data folder cannot be used
store-full = the disk is full. Free some space and try again
store-damaged = the journal is damaged at entry { $seq }
store-truncated = the end of the journal is missing
store-no-task = there is no such task
store-nothing-to-undo = there is nothing to undo
store-changed = these files changed since, nothing was undone: { $files }
vault-no-key = no key is saved for { $provider }
vault-unavailable = the key store of the system cannot be used: { $detail }
model-unreachable = the model is not reachable
model-loading = the model is still loading. Try again soon.
model-unauthorized = the key is missing or was not accepted. Save it with: stayput models --key, then the provider
model-too-long = the conversation is too long for this model
model-busy = too many requests. Try again later.
model-busy-wait = { $seconds ->
    [one] too many requests. Try again in { $seconds } second.
   *[other] too many requests. Try again in { $seconds } seconds.
}
model-interrupted = the answer was cut off
model-stuck = the model stopped responding or kept repeating itself
model-protocol = the answer of the model engine could not be read
refusal-system = commands cannot be isolated on this system yet
refusal-helper = the program { $name } is missing. It is needed to isolate commands.
refusal-not-allowed = the system does not allow isolation
refusal-setup = isolation could not be set up
run-doctor = Run: stayput doctor
store-running = another stayput is working on this task
vault-bad-key = this text is not a key, so nothing was saved

## Limits, notes and failures
limit-steps = the number of steps
limit-time = the time
limit-output = the length of the answers
notice-waiting = The provider has had too many requests for now. Stayput goes on by itself in { $n } minutes.
notice-waiting-seconds = The provider has had too many requests for now. Stayput goes on by itself in { $n } seconds.
notice-limit = 80 percent of a limit is used: { $limit }.
notice-interrupted-edit = Stayput stopped during an edit before. Nothing was written now. File: { $file }
notice-unknown-result = Stayput stopped while a command was running before. It was not run again. Check the files. To take the changes back, run: stayput undo --force
notice-reverted = Stayput took back changes to files that other programs run by themselves: { $files }.
notice-kept = The changed versions are kept in { $folder }.
notice-cannot-undo = { $n ->
    [one] { $n } change cannot be undone: { $files }
   *[other] { $n } changes cannot be undone, for example: { $files }
}
notice-runs-later = { $n ->
    [one] { $n } changed file runs code when you build, install or open the project. Read it first: { $files }
   *[other] { $n } changed files run code when you build, install or open the project. Read them first, for example: { $files }
}
failure-folder-busy = another task is working in this folder; wait until it ends or stop it with: stayput stop
busy-waiting = session { $name } is working in this folder and waits for you. To answer: stayput attach { $handle }. To stop only it: stayput end { $handle }
busy-working = session { $name } is working in this folder. To watch: stayput attach { $handle }. To stop only it: stayput end { $handle }
failure-limit = the task reached its limit: { $limit }
failure-repeating = the model keeps asking for the same thing
failure-answer-too-long = the answer is longer than the limit
failure-model-refused = the model refused the task
failure-no-answer = the model ended without an answer
failure-cannot-summarize = the conversation is too long and the model could not summarize it
failure-already-finished = this task is already finished
failure-other-folder = this task belongs to the folder { $folder }. Continue it there.
failure-nothing-to-continue = there is nothing to continue in this task
model-status = the model engine answered with status { $status }
model-none-loaded = the model engine has no model loaded
package = package
key-store-locked = it is locked or access was refused. Unlock it and try again.
key-store-damaged = the saved key is damaged. Remove it and save it again.
key-store-no-service = no secret service is running. Start GNOME Keyring or KWallet.
key-store-wrong-host = the key may not be sent to this host
key-store-failed = it did not answer as expected
failure-internal = Stayput could not finish. Run it again with --verbose to see why.
folder-unusable = this folder cannot be used
stdin-unreadable = the task could not be read from standard input
finished = Finished.
errors-redirected = Do not redirect errors.
approve-shorter = The number can be left out: stayput approve
do-search-here = Search this folder
do-edit-file = Edit file { $path }
empty-line = empty line
no-answer-given = The model gave no answer.
journal-whole = The journal is whole.
journal-empty = The journal is empty.
notice-cannot-undo-all = { $n ->
    [one] { $n } change cannot be undone: { $files }
   *[other] { $n } changes cannot be undone: { $files }
}
key-needs-terminal = Saving a key needs a terminal. Nothing was saved.

## Help and the command line
help-about = Stayput works in the current folder and asks before anything leaves it.
help-use = Use:
help-use-task = stayput "summarize notes.md": do one task
help-use-prompt = stayput: asks for tasks one by one
help-use-stdin = stayput -: reads the task from standard input
help-commands = Commands:
help-approve = stayput approve [number]: decide about a task that waits for approval
help-undo = stayput undo: take back the newest change
help-force = --force: also files that changed since; they are saved first
help-tasks = stayput tasks: list tasks
help-prompts = stayput prompts: list prompts and skills. Start one with stayput "/NAME text"
help-stop = stayput stop: stop all running tasks
help-models = stayput models: list models and saved keys
help-exam = --exam: test the model and give it a grade
help-list = --list provider: the models of a provider
help-use-model = --use name: the model of new tasks, as in --model; local is the first one
help-key = --key provider: save a key, which is asked for and not shown
help-forget = --forget provider: remove the saved key
help-providers = Providers: anthropic, openai, google, opencode-go (subscription), opencode
help-doctor = stayput doctor: check model, isolation, keys and journal
help-journal = stayput journal verify: check the record of what happened
help-head = --head value: a value printed earlier, to find a cut end
help-help = stayput help command: help about one command
help-options = Options:
help-model = --model name: local, a provider such as openai, or openai:id
help-port = --port number: the port of a model engine on this computer
help-json = --json: one JSON object per line
help-quiet = -q, --quiet: only approvals, errors and the result
help-verbose = -v, --verbose: also finished steps, the folder and error details
help-plain = --plain: no bell
help-help-option = -h, --help: this help
help-version = -V, --version: the version
usage-unknown = Unknown argument: { $arg }
usage-quotes = A task of several words goes in quotes: stayput "{ $task }"
usage-conflict = These cannot be used together: { $arg } and { $other }
usage-missing-value = A value is missing after { $arg }
usage-bad-value = { $arg } does not accept: { $value }
usage-model = A model is local, or openai, or openai:id, and the same for
    anthropic, google, opencode-go and opencode
usage-other = The command line is not complete or not valid.
usage-more = For help, run: stayput --help
usage-mistyped = { $word } is not a command. Did you mean: stayput { $command }
usage-as-task = To send the word to the model as a task, run: stayput -- { $word }
notice-not-reverted = { $n ->
    [one] { $n } change was not taken back. Check it before you open or build the project: { $files }
   *[other] { $n } changes were not taken back. Check them before you open or build the project, for example: { $files }
}
notice-ignored-not-saved = Files that git ignores are not saved, so changes to them cannot be undone.
undo-left-alone = Left as it is, because git files are not touched after an interruption: { $path }
undo-kept = Moved aside: { $path }. It is kept in { $folder }
field-real = Real file

## Sessions
session-started = Working in the background: { $name }
session-how-to = To watch: stayput attach. To see all: stayput sessions.
session-not-started = the background work could not be started
session-failed = the session did not answer as expected: { $text }
session-goes-on = { $name } goes on in the background. To come back: stayput attach
session-over = The session is over.
session-earlier = Shown from your last message. The whole history: stayput attach --all
session-waits = The work waits for your decision. Run at a terminal: stayput approve
answered-elsewhere = This question was already answered somewhere else.
session-line = { $name }: { $state }
session-folder = Folder { $folder }
session-idle = waits for a message
session-working = working
session-blocked = needs your decision
session-done = finished
session-error = ended with an error
session-halted = stopped
session-lost = interrupted
session-unknown = there is no session called { $name }. To see all: stayput sessions
session-ended = { $name } has already ended
session-stopped = Stopped: { $name }
session-removed = Removed with its history: { $name }
session-kept = The folder { $folder } and the branch { $branch } are kept.
no-sessions = There are no sessions. To start one: stayput start "what to do"
no-live-session = No session is running. To see all: stayput sessions
others-wait = { $n ->
    [one] One more session waits for your decision: stayput attach { $handle }
   *[other] { $n } more sessions wait for your decision. The next one: stayput attach { $handle }
}
message-sent = Sent to: { $name }
message-woke = { $name } goes on again with your message.
kind-guest = agent { $agent }
kind-terminal = terminal
worktree-failed = the copy of the project on its own branch could not be made: { $text }
worktree-needs-git = --worktree needs a Git repository.
you-said = You: { $text }
ask-next = Next message? An empty line leaves, the session goes on.
guest-asks = Another agent asks for permission. Stayput cannot check what it says.
field-guest-step = Step
field-guest-detail = Detail
reason-guest = the agent asks by itself
help-start = stayput start "task": do a task in the background
help-name = --name word: the name of the session
help-worktree = --worktree: on its own Git branch, in a folder next to the project
help-sessions = stayput sessions: list sessions
help-attach = stayput attach [name]: show a session; without a name the waiting one
help-all = --all: the whole history
help-say = stayput say name "message": send a message to a session
help-later = --later: only when the current work is done
help-end = stayput end name: stop a session
help-remove = --remove: also delete its history
older-sessions = { $n ->
    [one] { $n } older session is over and not shown.
   *[other] { $n } older sessions are over and not shown.
} All of them: stayput sessions --all
help-older = --all: also the older ones that are over
terminal-needs-terminal = a terminal session can be shown only in a terminal on macOS or Linux
terminal-how-to-leave = To leave: Ctrl-B, then D. The terminal goes on in the background.
help-terminal = stayput terminal: a shell that goes on when its window is closed

## App and devices
app-opened = The app is open in the browser. Address, valid once: { $link }
app-open-yourself = Open this address in a browser. It works once, for ten minutes: { $link }
app-closed = The app is closed. Sessions go on.
app-failed = the app could not be started or did not answer
app-missing = this program was built without the app. In the folder of Stayput run: bun install, bun run build, then install Stayput again
pair-link = Open this address on the device. It works once, for ten minutes: { $link }
pair-code = Code for the device. It works once, for ten minutes: { $code }
pair-proxy = Stayput is reachable only from this computer, on port { $port }. For a phone, let your own private network with encryption pass to this port, for example Tailscale Serve. Then run: stayput pair phone --host name.of.this.computer
pair-may-approve = This device may answer the questions of the Guard and use terminals.
pair-may-not-approve = This device may not answer the questions of the Guard.
pair-bad-host = this is not a name of a computer: { $host }
no-devices = No devices are connected.
device-line = { $name }: { $right }
device-unknown = there is no device called { $name }. To see all: stayput devices
device-removed = Removed. It is disconnected at once: { $name }
right-read = may only look
right-work = may start and write to sessions
right-approve = may do everything, also answer the Guard
help-app = stayput app: open the app in the browser
help-no-browser = --no-browser: only print the address
help-close = --close: end the app; sessions go on
help-pair = stayput pair name: connect a phone or another computer
help-may = --may read, work or approve: what it may do; without it, work
help-host = --host name: under which your own HTTPS proxy reaches this computer
help-devices = stayput devices: list connected devices
help-device-remove = --remove name: disconnect a device
guest-not-started = The agent was not started: { $why }
guest-missing = { $name } is not installed, or it is not in PATH
guest-unknown = Stayput does not know the agent { $name }. It knows: { $known }
guest-unprotected = This agent runs without the sandbox. It can do everything you can, and Stayput cannot stop it.
help-guest = stayput guest name ["task"]: claude, codex, pi, opencode or gemini, isolated
help-guest-host = --host name: a host this agent may reach; remembered for the next time
help-no-sandbox = --no-sandbox: let the agent do everything you can
guest-refused = You refused. The agent was not started.
prompt-unknown = There is no prompt or skill named { $name }. The message was sent as you wrote it. To see all: stayput prompts
prompt-unreadable = This prompt or skill cannot be used: { $file }. It has to be a text file of at most 64 KB. The message was sent as you wrote it.
no-prompts = There are no prompts yet. Write one into { $folder }/prompts/NAME.md and start it with /NAME
prompt-own = your prompt
prompt-skill = your skill
prompt-project = skill of this project

## History and scripts
help-wait = --wait: wait until it is done and print the answer
help-search = stayput search "text": find lines in the history of all sessions
help-search-name = --name word: only in this session
help-export = stayput export name: the conversation as Markdown
help-branch = stayput branch name: copy a conversation into a new session
help-back = --back number: without your last messages and what followed them
search-hit = { $name }, { $who }: { $text }
search-none = Nothing found.
search-more = { $n ->
    [one] { $n } more line was found. Search for more exact words.
   *[other] { $n } more lines were found. Search for more exact words.
}
who-you = you
who-stayput = Stayput
who-guest = guest { $agent }
export-title = Conversation
export-you = You
export-answer = Answer
export-guest = Answer of the agent { $agent } (another program)
export-steps = Steps
export-guest-steps = Steps of the agent { $agent } (another program)
export-question = Question from Stayput
export-guest-question = Question from the agent { $agent } (another program)
export-note = Note from Stayput
export-answered-yes = Answered: yes.
export-answered-no = Answered: no.
export-unanswered = Not answered.
export-no-screen = A terminal keeps no history of its screen.
branch-made = New session: { $name }. It is a copy of { $from }.
branch-files = Files are not taken back: they stay as they are now.
branch-go-on = To go on: stayput say { $handle } "message"
branch-only-stayput = Only a session of Stayput's own agent can be copied. Another agent keeps its conversation to itself.
branch-no-terminal = A terminal has no conversation to copy.
branch-nothing = There is nothing to copy yet in { $name }.
branch-too-far = { $n ->
    [one] There is only { $n } message of yours. Use a smaller number after --back.
   *[other] There are only { $n } messages of yours. Use a smaller number after --back.
}
branch-unclear = The history does not show where that message begins, so nothing was copied.
wait-session = Session: { $name }
wait-decision = The work waits for your decision. To answer: stayput attach { $handle }
wait-over = The session ended before the work was done.
wait-no-terminal = --wait does not work with a terminal session.
branch-copy-of = This is a copy of { $from }.

## MCP servers
mcp-grade = MCP servers need a model with grade A, because a call cannot be undone. Test the model: stayput models --exam
mcp-added = Added: { $name }. Use it with: stayput --mcp { $name } "task"
mcp-save-key = Save its key like this: stayput mcp key { $name }
mcp-removed = Removed: { $name }
mcp-none = There are no MCP servers. To add one: stayput mcp add name -- program
mcp-unknown = There is no MCP server called { $name }. To see all: stayput mcp list
mcp-exists = { $name } is already there. To change it: stayput mcp remove { $name }
mcp-bad-name = Use letters, digits, - and _ for a name, at most 32: { $name }
mcp-needs-program = After -- write the program of the server.
mcp-bad-entry = This server cannot be added: { $why }
mcp-damaged = The list of MCP servers is damaged: { $file }. Repair or delete this file.
mcp-hosts = Network: { $list }
mcp-folders = Folders: { $list }
mcp-keys = Keys: { $list }
mcp-key-prompt = Type or paste the key for { $variable }. It is not shown. Then press Enter.
mcp-needs-no-key = { $name } was added without --key, so it gets no key.
mcp-no-key = the key { $variable } is missing. Save it like this: stayput mcp key { $name }
mcp-key-left = These keys are still in the key store of the system: { $list }
mcp-not-started = The MCP server { $name } was not started, so the task did not begin: { $why }
mcp-refused = you refused
mcp-nobody = it needs your yes, run this in a terminal
mcp-in-project = its program lies in this project, where it could be changed
mcp-sees-project = its settings folder would open this project to it
mcp-slow = it did not answer in time
mcp-ended = it ended at once. A server may need --host or --settings
mcp-stopped = you stopped it
mcp-version = it speaks a version of the protocol that Stayput does not know
mcp-protocol = it does not speak the protocol
mcp-error = it answered with an error: { $why }
mcp-left-out = Tools of { $name } that are not used: { $tools }
mcp-why-name = name cannot be used
mcp-why-clash = the name is taken
mcp-why-many = too many tools
mcp-why-big = too large
mcp-more = and { $n } more
failure-internal-short = something failed inside Stayput
usage-mcp-place = --mcp goes with a task or with stayput start.
help-mcp = stayput mcp: MCP servers that a task can use
help-mcp-add = stayput mcp add name -- program: add a server
help-mcp-host = --host name: a host this server may reach
help-mcp-settings = --settings folder: a folder in your home it may read and write
help-mcp-key = --key VARIABLE: the variable in which the server gets a key
help-mcp-save-key = stayput mcp key name: type the keys of a server; they are not shown
help-mcp-list = stayput mcp list: the servers you added
help-mcp-remove = stayput mcp remove name: forget a server
help-start-mcp = --mcp name: use this MCP server
help-mcp-option = --mcp name: use an MCP server for the task, may be given more than once
