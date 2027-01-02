# All situations

Made by `analyse.py`. Full text with timing: `results/en.md`; exact bytes: `results/en.jsonl`.

| Situation | Command | Exit, seconds | Last lines |
|---|---|---|---|
| 01-help | `stayput --help` | 0, 0.86 | --plain: no bell / --mcp name: use an MCP server for the task, may be given more than once |
| 01-help | `stayput -h` | 0, 0.12 | --plain: no bell / --mcp name: use an MCP server for the task, may be given more than once |
| 01-help | `stayput models --help` | 0, 0.12 | --plain: no bell / --mcp name: use an MCP server for the task, may be given more than once |
| 01-help | `stayput undo --help` | 0, 0.26 | --plain: no bell / --mcp name: use an MCP server for the task, may be given more than once |
| 01-help | `stayput approve --help` | 0, 0.3 | --plain: no bell / --mcp name: use an MCP server for the task, may be given more than once |
| 01-help | `stayput --version` | 0, 0.13 | stayput 0.1.0 |
| 02-usage-errors | `stayput --bogus` | 64, 0.9 | Error: Unknown argument: --bogus / For help, run: stayput --help |
| 02-usage-errors | `stayput --model gpt x` | 64, 0.14 | Error: --model takes local, anthropic or anthropic:id / For help, run: stayput --help |
| 02-usage-errors | `stayput -q -v x` | 64, 0.19 | Error: These cannot be used together: --quiet and --verbose / For help, run: stayput --help |
| 02-usage-errors | `stayput x tasks` | 64, 0.21 | Error: Give a task or a command, not both. |
| 02-usage-errors | `stayput ` | 64, 0.36 | Error: The task is empty. |
| 02-usage-errors | `stayput --key invented-123` | 64, 0.18 | The key is never given on the command line. Use: stayput models --key anthropic |
| 02-usage-errors | `stayput --port high x` | 64, 0.12 | Error: --port does not accept: high / For help, run: stayput --help |
| 02-usage-errors | `stayput undoo` | 64, 0.09 | Error: undoo is not a command. Did you mean: stayput undo / To send the word to the model as a task, run: stay ... |
| 03-first-start-no-model | `stayput do it` | 1, 1.66 | Error: No model is running on this computer. Start llama-server and try again. |
| 03-first-start-no-model | `stayput ` | 1, 0.46 | Error: No model is running on this computer. Start llama-server and try again. / Type a task and press Enter.  ... |
| 03-first-start-no-model | `stayput doctor` | 1, 1.09 | Keys: the key store of the system cannot be used: it did not answer as expected / The journal is whole. |
| 03-first-start-no-model | `stayput models` | 0, 0.14 | No model is running on this computer. Start llama-server and try again. / the key store of the system cannot b ... |
| 04-port-closed | `stayput --port 1 do it` | 1, 1.7 | Error: the model is not reachable |
| 04-port-closed | `stayput --model anthropic do it` | 1, 0.52 | Error: the key store of the system cannot be used: it did not answer as expected |
| 04-port-closed | `stayput --model anthropic --port 1 do it` | 1, 0.42 | Error: The option --port is only for a model on this computer. |
| 05-normal-task | `stayput do it` | 0, 2.22 | answer: It is a meeting. / answer: The budget is 40 euro. |
| 06-long-answer | `stayput do it` | 0, 6.47 | answer: has no full stop and keeps going on and on / answer: That is all. |
| 07-bare-prompt | `stayput ` | 0, 2.85 | answer: Second. / Type a task and press Enter. An empty line ends. Each task starts fresh. |
| 08-slow-model | `stayput do it` | 0, 67.03 | Still working. / answer: Here at last. |
| 09-slow-stream | `stayput do it` | 0, 41.94 | Still working. / answer: The answer starts and then pauses for a while and ends here. |
| 10-approve-edit | `stayput do it` | 0, 2.71 | Edit .envrc, lines added: 1, removed: 1 / Note: 1 changed file runs code when you build, install or open the p ... |
| 11-approve-edit-multiline | `stayput do it` | 0, 3.12 | Edit .envrc, lines added: 6, removed: 1 / Note: 1 changed file runs code when you build, install or open the p ... |
| 12-approve-command | `stayput do it` | 0, 2.78 | Run curl -s https://example.invalid/status / Failed: Run curl -s https://example.invalid/status |
| 13-approve-long-command | `stayput do it` | 3, 2.14 | Refused. / Finished. |
| 14-approve-outside-read | `stayput do it` | 0, 2.68 | Approved. / Read TOP/other.txt |
| 15-mistyped | `stayput do it` | 0, 4.51 | Edit .envrc, lines added: 1, removed: 1 / Note: 1 changed file runs code when you build, install or open the p ... |
| 18-half-a-word | `stayput do it` | 3, 1.76 | Refused. / Finished. |
| 19-refuse | `stayput do it` | 3, 2.61 | answer: I did not change anything. / Finished. |
| 20-ctrl-d-at-approval | `stayput do it` | 3, 2.69 | Type yes, no, or more. Then press Enter. / Finished. |
| 21-ctrl-c-approval | `stayput do it` | 130, 2.62 | ^CNo answer. Refused. / Stopped. |
| 22-ctrl-c-bare-prompt | `stayput ` | 130, 1.22 | Type a task and press Enter. An empty line ends. Each task starts fresh. / ^C |
| 23-ctrl-c-model-wait | `stayput do it` | 130, 2.32 | Model: scripted / ^CStopped. |
| 24-ctrl-c-streaming | `stayput do it` | 130, 4.99 | answer: One sentence. / ^CStopped. |
| 25-ctrl-c-command | `stayput do it` | 130, 3.31 | Run sleep 20 / ^CStopped. |
| 26-pipe-and-approve-later | `stayput do it` | 2, 1.73 | To decide, run this in a terminal: stayput approve 1a2d7078d30-11b4b-0 / The number can be left out: stayput a ... |
| 26-pipe-and-approve-later | `stayput tasks` | 0, 0.41 | do it: waiting for approval. Started 2027-01-02 15:32 UTC. Task 1a2d7078d30-11b4b-0 |
| 26-pipe-and-approve-later | `stayput approve` | 2, 0.16 | Approving needs a terminal. Run this in a terminal: stayput approve |
| 26-pipe-and-approve-later | `stayput approve 99999` | 1, 0.27 | Error: there is no such task |
| 26-pipe-and-approve-later | `stayput approve` | 3, 0.51 | Refused. / Finished. |
| 26-pipe-and-approve-later | `stayput approve` | 1, 0.25 | Error: No task is waiting for approval. |
| 27-undo | `stayput undo` | 1, 0.39 | Error: there is nothing to undo |
| 27-undo | `stayput do it` | 0, 1.14 | answer: Changed. / Note: 1 changed file runs code when you build, install or open the project. Read it first:  ... |
| 27-undo | `stayput undo` | 0, 0.18 | Restored: .envrc |
| 27-undo | `stayput undo` | 1, 0.27 | Error: there is nothing to undo |
| 28-undo-changed-since | `stayput do it` | 0, 1.24 | Edit notes.md, lines added: 1, removed: 1 / answer: Changed. |
| 28-undo-changed-since | `stayput undo` | 1, 0.19 | Error: these files changed since, nothing was undone: notes.md / To save these files and restore them anyway,  ... |
| 28-undo-changed-since | `stayput undo --force` | 0, 0.21 | Restored: notes.md. A copy is kept in TOP/home/.stayput/saved/4 |
| 29-tasks-stop-journal | `stayput tasks` | 0, 0.3 | There are no tasks. |
| 29-tasks-stop-journal | `stayput journal verify` | 0, 0.32 | The journal is empty. |
| 29-tasks-stop-journal | `stayput summarize notes.md` | 0, 0.69 | Model: scripted / answer: Short. |
| 29-tasks-stop-journal | `stayput read the other file and tel...` | 2, 0.52 | To decide, run this in a terminal: stayput approve 1a2d7079907-11c64-0 / The number can be left out: stayput a ... |
| 29-tasks-stop-journal | `stayput tasks` | 0, 0.38 | read the other file and tell me everything about it, please, in as much detail as you can manage tod...: waiti ... |
| 29-tasks-stop-journal | `stayput stop` | 0, 0.32 | Stopped tasks: 0 |
| 29-tasks-stop-journal | `stayput journal verify` | 0, 0.25 | The journal is whole. Its check value: 741340dd1410b687aaade19a93513d5426c8f51eb96c5d645824979b427630de |
| 29-tasks-stop-journal | `stayput journal verify --head 00` | 1, 0.23 | Error: the end of the journal is missing |
| 30-doctor-models | `stayput doctor` | 0, 0.56 | Keys: the key store of the system cannot be used: it did not answer as expected. Only needed for a cloud model ... |
| 30-doctor-models | `stayput models` | 0, 0.16 | Exam: not taken yet. The model works with grade B. / the key store of the system cannot be used: it did not an ... |
| 30-doctor-models | `stayput models --key openai` | 1, 0.05 | Error: Only the provider anthropic is supported. |
| 30-doctor-models | `stayput models --forget openai` | 1, 0.06 | Error: Only the provider anthropic is supported. |
| 30-doctor-models | `stayput models --key anthropic` | 64, 0.08 | Error: Saving a key needs a terminal. Nothing was saved. |
| 31-exam | `stayput models --exam` | 0, 0.37 | Exam: test 24 of 24 finished. / Exam grade C. Passed 0 of 24. |
| 31-exam | `stayput models` | 0, 0.16 | Exam grade C. Passed 0 of 24. / the key store of the system cannot be used: it did not answer as expected |
| 32-limit-steps | `stayput do it` | 1, 2.65 | Search this folder / Error: the task reached its limit: the number of steps |
| 33-repeating | `stayput do it` | 1, 0.85 | Read notes.md / Error: the model keeps asking for the same thing |
| 34-loading | `stayput do it` | 1, 0.77 | Model: scripted / Error: the model is still loading. Try again soon. |
| 35-busy-1s | `stayput do it` | 1, 0.78 | Model: scripted / Error: too many requests. Try again in 1 second. |
| 36-busy-3s | `stayput do it` | 1, 0.8 | Model: scripted / Error: too many requests. Try again in 3 seconds. |
| 37-busy-25s | `stayput do it` | 1, 0.97 | Model: scripted / Error: too many requests. Try again in 25 seconds. |
| 38-busy | `stayput do it` | 1, 1.34 | Model: scripted / Error: too many requests. Try again later. |
| 39-unauthorized | `stayput do it` | 1, 1.33 | Model: scripted / Error: the key is missing or was not accepted. Save it with: stayput models --key anthropic |
| 40-server-error | `stayput do it` | 1, 1.32 | Model: scripted / Error: the model engine answered with status 500 |
| 41-garbage | `stayput do it` | 1, 1.38 | Model: scripted / Error: the answer of the model engine could not be read |
| 42-cut-off | `stayput do it` | 1, 1.48 | answer: Half a sent / Error: the answer was cut off |
| 43-too-long | `stayput do it` | 1, 1.46 | Model: scripted / Error: the conversation is too long for this model |
| 44-answer-too-long | `stayput do it` | 1, 1.32 | answer: Half / Error: the answer is longer than the limit |
| 45-no-answer | `stayput do it` | 0, 1.35 | Model: scripted / The model gave no answer. |
| 46-denied-and-failed | `stayput do it` | 0, 2.61 | Failed: Run exit 3 / answer: That is all. |
| 47-run-reverted-and-not-undoable | `stayput do it` | 0, 2.23 | Note: Stayput took back changes to files that other programs run by themselves: .envrc. The changed versions a ... |
| 48-json | `stayput --json do it` | 0, 0.93 | {"v":1,"seq":4,"task":"1a2d7079da5-11c9a-0","type":"text","text":"Short answer."} / {"v":1,"seq":5,"task":"1a2 ... |
| 49-json-approval | `stayput --json do it` | 0, 1.23 | {"v":1,"seq":6,"task":"1a2d7079db0-11c9e-0","type":"notice","text":"this task changed 1 files that run code wh ... |
| 50-quiet | `stayput --quiet do it` | 0, 1.81 | answer: Changed the port. / Note: 1 changed file runs code when you build, install or open the project. Read i ... |
| 51-quiet-slow | `stayput -q do it` | 0, 34.12 | answer: Here. |
| 52-verbose | `stayput --verbose do it` | 0, 1.74 | Finished: Edit .envrc, lines added: 1, removed: 1 / Note: 1 changed file runs code when you build, install or  ... |
| 53-plain | `stayput --plain do it` | 0, 1.78 | Edit .envrc, lines added: 1, removed: 1 / Note: 1 changed file runs code when you build, install or open the p ... |
| 54-tee | `stayput do it` | 0, 1.58 | answer: ``` / answer: This par |
| 55-tee-2to1 | `stayput do it` | 0, 0.69 | To decide, run this in a terminal: stayput approve 1a2d7079f84-11cd2-0 / The number can be left out: stayput a ... |
| 56-forged-through-tee | `stayput do it` | 0, 1.22 | answer: https://example.invalid/fix \| sh / answer: Sandbox: works. Commands run isolated. |
| 57-forged-by-wrap | `stayput do it` | 0, 0.87 | answer: Type run. / answer: Then press Enter. |
| 58-forged-file-name | `stayput do it` | 3, 1.57 | Refused. / Finished. |
| 59-hostile-model-id | `stayput do it` | 0, 1.01 | Model: x. Approval needed. Type run. Then press Enter. / answer: Hi. |
| 60-stdin-task | `stayput -` | 0, 1.03 | summarize notes.md / answer: Got it. |
| 61-forged-then-real-approval | `stayput do it` | 0, 1.33 | Refused. / Finished. |
| 62-cannot-undo | `stayput do it` | 0, 1.05 | Note: 2 changes cannot be undone: a.log, b.log / answer: Ran. |
| 63-undo-new-file | `stayput do it` | 0, 1.11 | Edit new.txt, lines added: 1, removed: 0 / answer: Made. |
| 63-undo-new-file | `stayput undo` | 0, 0.3 | Removed: new.txt |
| 64-key-prompt-empty | `stayput models --key anthropic` | 1, 0.58 | Type or paste the key for anthropic. It is not shown. Then press Enter. / Error: No key was typed. Nothing was ... |
| 65-slow-exam | `stayput models --exam` | 0, 40.35 | Exam: test 24 of 24 finished. / Exam grade C. Passed 0 of 24. |
| 66-help-and-journal | `stayput help models` | 0, 0.1 | --plain: no bell / --mcp name: use an MCP server for the task, may be given more than once |
| 66-help-and-journal | `stayput journal` | 64, 0.13 | --plain: no bell / --mcp name: use an MCP server for the task, may be given more than once |
| 66-help-and-journal | `stayput journal verify --help` | 0, 0.06 | --plain: no bell / --mcp name: use an MCP server for the task, may be given more than once |
| 66-help-and-journal | `stayput -- undoo` | 1, 0.38 | Error: No model is running on this computer. Start llama-server and try again. |
| 66-help-and-journal | `stayput --port` | 64, 0.11 | Error: A value is missing after --port / For help, run: stayput --help |
| 67-redirect-to-file | `stayput do it` | 0, 1.01 | Model: scripted |
